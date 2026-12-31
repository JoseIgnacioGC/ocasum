use crate::config::logs_dir;
use crate::telemetry::sample_current_process;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

static BOOT: OnceLock<Instant> = OnceLock::new();
static PROCESS_NAME: OnceLock<String> = OnceLock::new();
static PERF_WRITER: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfSpanRecord {
    pub ts_epoch: u64,
    pub process: String,
    pub span_id: u64,
    pub parent_id: Option<u64>,
    pub name: String,
    pub target: String,
    pub thread_id: String,
    pub thread_name: String,
    pub start_us: u64,
    pub dur_us: u64,
    pub busy_us: u64,
    pub wait_us: u64,
    pub enter_count: u32,
    pub ws_delta_kb: i64,
    pub priv_delta_kb: i64,
    pub handles_delta: i64,
    pub gdi_delta: i64,
    pub user_delta: i64,
    pub status: String,
    pub fields: HashMap<String, Value>,
}

struct SpanTiming {
    start_instant: Instant,
    start_us: u64,
    entered_at: Option<Instant>,
    busy_us: u64,
    enter_count: u32,
    start_ws_kb: i64,
    start_priv_kb: i64,
    start_handles: i64,
    start_gdi: i64,
    start_user: i64,
    has_error: bool,
    fields: Map<String, Value>,
}

struct JsonVisitor<'a>(&'a mut Map<String, Value>);

impl Visit for JsonVisitor<'_> {
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0
            .insert(field.name().to_string(), Value::Number(value.into()));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0
            .insert(field.name().to_string(), Value::Number(value.into()));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().to_string(), Value::Bool(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0
            .insert(field.name().to_string(), Value::String(value.to_string()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0.insert(
            field.name().to_string(),
            Value::String(format!("{value:?}")),
        );
    }
}

pub fn perf_log_path() -> PathBuf {
    logs_dir().join("dev-perf.jsonl")
}

pub fn init_perf_log(process_label: &str) {
    let _ = BOOT.get_or_init(Instant::now);
    let _ = PROCESS_NAME.set(process_label.to_string());
    let path = perf_log_path();
    let file = path.parent().and_then(|parent| {
        fs::create_dir_all(parent).ok()?;
        OpenOptions::new().create(true).append(true).open(&path).ok()
    });
    let slot = PERF_WRITER.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = file;
    }
}

pub fn flush_perf_log() {
    if let Some(slot) = PERF_WRITER.get()
        && let Ok(mut guard) = slot.lock()
        && let Some(file) = guard.as_mut()
    {
        let _ = file.flush();
    }
}

pub fn reset_perf_log() -> std::io::Result<()> {
    flush_perf_log();
    let path = perf_log_path();
    if path.exists() {
        fs::remove_file(&path)?;
    }
    if let Some(slot) = PERF_WRITER.get()
        && let Ok(mut guard) = slot.lock()
    {
        *guard = OpenOptions::new().create(true).append(true).open(&path).ok();
    }
    Ok(())
}

fn write_record(rec: &PerfSpanRecord) {
    let Ok(line) = serde_json::to_string(rec) else {
        return;
    };
    let Some(slot) = PERF_WRITER.get() else {
        return;
    };
    if let Ok(mut guard) = slot.lock()
        && let Some(file) = guard.as_mut()
    {
        let _ = writeln!(file, "{line}");
    }
}

fn boot_instant() -> Instant {
    *BOOT.get_or_init(Instant::now)
}

fn current_resources() -> (i64, i64, i64, i64, i64) {
    let proc_name = PROCESS_NAME.get().map(String::as_str).unwrap_or("unknown");
    match sample_current_process(proc_name, env!("CARGO_PKG_VERSION"), "perf", boot_instant()) {
        Some(s) => (
            s.working_set_kb as i64,
            s.private_bytes_kb as i64,
            s.handles as i64,
            s.gdi_objects as i64,
            s.user_objects as i64,
        ),
        None => (0, 0, 0, 0, 0),
    }
}

pub struct TimingLayer;

impl<S> Layer<S> for TimingLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if !attrs.metadata().target().starts_with("ocasum") {
            return;
        }
        let now = Instant::now();
        let start_us = now.saturating_duration_since(boot_instant()).as_micros() as u64;
        let (ws, priv_kb, handles, gdi, user) = current_resources();
        let mut fields = Map::new();
        attrs.record(&mut JsonVisitor(&mut fields));
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanTiming {
                start_instant: now,
                start_us,
                entered_at: None,
                busy_us: 0,
                enter_count: 0,
                start_ws_kb: ws,
                start_priv_kb: priv_kb,
                start_handles: handles,
                start_gdi: gdi,
                start_user: user,
                has_error: false,
                fields,
            });
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(timing) = span.extensions_mut().get_mut::<SpanTiming>()
        {
            values.record(&mut JsonVisitor(&mut timing.fields));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if *event.metadata().level() <= tracing::Level::ERROR
            && let Some(span) = ctx.lookup_current()
            && let Some(timing) = span.extensions_mut().get_mut::<SpanTiming>()
        {
            timing.has_error = true;
        }
    }

    fn on_enter(&self, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(timing) = span.extensions_mut().get_mut::<SpanTiming>()
        {
            timing.entered_at = Some(Instant::now());
            timing.enter_count = timing.enter_count.saturating_add(1);
        }
    }

    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(timing) = span.extensions_mut().get_mut::<SpanTiming>()
            && let Some(entered) = timing.entered_at.take()
        {
            timing.busy_us = timing
                .busy_us
                .saturating_add(entered.elapsed().as_micros() as u64);
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else {
            return;
        };
        let parent_id = span.parent().map(|p| p.id().into_u64());
        let name = span.name().to_string();
        let target = span.metadata().target().to_string();
        let Some(mut timing) = span.extensions_mut().remove::<SpanTiming>() else {
            return;
        };
        if let Some(entered) = timing.entered_at.take() {
            timing.busy_us = timing
                .busy_us
                .saturating_add(entered.elapsed().as_micros() as u64);
        }
        let dur_us = timing.start_instant.elapsed().as_micros() as u64;
        let wait_us = dur_us.saturating_sub(timing.busy_us);
        let (ws, priv_kb, handles, gdi, user) = current_resources();
        let thread = std::thread::current();
        let thread_id = format!("{:?}", thread.id());
        let thread_name = thread.name().unwrap_or("unnamed").to_string();
        let ts_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let process = PROCESS_NAME
            .get()
            .map(String::as_str)
            .unwrap_or("unknown")
            .to_string();
        let fields: HashMap<String, Value> = timing.fields.into_iter().collect();
        let rec = PerfSpanRecord {
            ts_epoch,
            process,
            span_id: id.into_u64(),
            parent_id,
            name,
            target,
            thread_id,
            thread_name,
            start_us: timing.start_us,
            dur_us,
            busy_us: timing.busy_us,
            wait_us,
            enter_count: timing.enter_count,
            ws_delta_kb: ws - timing.start_ws_kb,
            priv_delta_kb: priv_kb - timing.start_priv_kb,
            handles_delta: handles - timing.start_handles,
            gdi_delta: gdi - timing.start_gdi,
            user_delta: user - timing.start_user,
            status: if timing.has_error {
                String::from("err")
            } else {
                String::from("ok")
            },
            fields,
        };
        write_record(&rec);
    }
}
