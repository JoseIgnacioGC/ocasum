use crate::config::{crashes_dir, logs_dir};
use crate::telemetry::{now_iso_and_epoch, sample_current_process};
use backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Once, OnceLock};
use std::time::{Duration, Instant};
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const LEVEL_OFF: u8 = 0;
const LEVEL_ERROR: u8 = 1;
const LEVEL_WARN: u8 = 2;
const LEVEL_INFO: u8 = 3;
const LEVEL_DEBUG: u8 = 4;
const LEVEL_TRACE: u8 = 5;

static MAX_LEVEL: AtomicU8 = AtomicU8::new(LEVEL_OFF);
static STDOUT_MIRROR: AtomicBool = AtomicBool::new(false);
static JSON_FORMAT: AtomicBool = AtomicBool::new(false);
static APPENDER: OnceLock<(NonBlocking, WorkerGuard)> = OnceLock::new();
static INIT: Once = Once::new();

#[derive(Debug, Clone, Copy)]
pub struct LogSettings {
    pub enabled: bool,
    pub level: LevelFilter,
    pub json: bool,
    pub stdout: bool,
    pub file_stem: &'static str,
}

fn level_to_u8(level: LevelFilter) -> u8 {
    match level {
        LevelFilter::OFF => LEVEL_OFF,
        LevelFilter::ERROR => LEVEL_ERROR,
        LevelFilter::WARN => LEVEL_WARN,
        LevelFilter::INFO => LEVEL_INFO,
        LevelFilter::DEBUG => LEVEL_DEBUG,
        LevelFilter::TRACE => LEVEL_TRACE,
    }
}

fn metadata_level_u8(level: &tracing::Level) -> u8 {
    match *level {
        tracing::Level::ERROR => LEVEL_ERROR,
        tracing::Level::WARN => LEVEL_WARN,
        tracing::Level::INFO => LEVEL_INFO,
        tracing::Level::DEBUG => LEVEL_DEBUG,
        tracing::Level::TRACE => LEVEL_TRACE,
    }
}

enum EitherWriter {
    FileOnly(NonBlocking),
    FileAndStdout(NonBlocking),
    StdoutOnly,
    Sink(io::Sink),
}

impl Write for EitherWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            EitherWriter::FileOnly(w) => w.write(buf),
            EitherWriter::FileAndStdout(w) => {
                let _ = io::stderr().write_all(buf);
                w.write(buf)
            }
            EitherWriter::StdoutOnly => io::stderr().write(buf),
            EitherWriter::Sink(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            EitherWriter::FileOnly(w) => w.flush(),
            EitherWriter::FileAndStdout(w) => {
                let _ = io::stderr().flush();
                w.flush()
            }
            EitherWriter::StdoutOnly => io::stderr().flush(),
            EitherWriter::Sink(s) => s.flush(),
        }
    }
}

#[derive(Clone, Copy)]
struct DynamicMakeWriter;

impl<'a> MakeWriter<'a> for DynamicMakeWriter {
    type Writer = EitherWriter;

    fn make_writer(&'a self) -> Self::Writer {
        let lvl = MAX_LEVEL.load(Ordering::Relaxed);
        let mirror = STDOUT_MIRROR.load(Ordering::Relaxed);
        if lvl == LEVEL_OFF {
            return if mirror {
                EitherWriter::StdoutOnly
            } else {
                EitherWriter::Sink(io::sink())
            };
        }
        if let Some((nb, _)) = APPENDER.get() {
            if mirror {
                EitherWriter::FileAndStdout(nb.clone())
            } else {
                EitherWriter::FileOnly(nb.clone())
            }
        } else if mirror {
            EitherWriter::StdoutOnly
        } else {
            EitherWriter::Sink(io::sink())
        }
    }
}

fn ensure_initialized(file_stem: &str, json: bool) {
    let dir = logs_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let file_prefix = if json {
        format!("{file_stem}.jsonl")
    } else {
        format!("{file_stem}.log")
    };
    let _ = APPENDER.get_or_init(|| {
        let file_appender = tracing_appender::rolling::daily(&dir, file_prefix);
        tracing_appender::non_blocking(file_appender)
    });
    INIT.call_once(|| {
        let dyn_filter = tracing_subscriber::filter::filter_fn(|meta| {
            let max_lvl = MAX_LEVEL.load(Ordering::Relaxed);
            max_lvl > LEVEL_OFF && metadata_level_u8(meta.level()) <= max_lvl
        });
        #[cfg(feature = "dev-control")]
        let perf_layer = {
            crate::perf_log::init_perf_log(file_stem);
            crate::perf_log::TimingLayer
        };
        if json {
            let layer = tracing_subscriber::fmt::layer()
                .json()
                .flatten_event(true)
                .with_ansi(false)
                .with_target(true)
                .with_writer(DynamicMakeWriter)
                .with_filter(dyn_filter);
            let reg = tracing_subscriber::registry().with(layer);
            #[cfg(feature = "dev-control")]
            let _ = reg.with(perf_layer).try_init();
            #[cfg(not(feature = "dev-control"))]
            let _ = reg.try_init();
        } else {
            let layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_target(false)
                .with_writer(DynamicMakeWriter)
                .with_filter(dyn_filter);
            let reg = tracing_subscriber::registry().with(layer);
            #[cfg(feature = "dev-control")]
            let _ = reg.with(perf_layer).try_init();
            #[cfg(not(feature = "dev-control"))]
            let _ = reg.try_init();
        }
    });
}

pub fn init(settings: LogSettings) {
    JSON_FORMAT.store(settings.json, Ordering::Relaxed);
    STDOUT_MIRROR.store(settings.stdout, Ordering::Relaxed);
    let eff = level_to_u8(settings.level);
    #[cfg(feature = "dev-control")]
    {
        ensure_initialized(settings.file_stem, settings.json);
        MAX_LEVEL.store(eff, Ordering::Relaxed);
    }
    #[cfg(not(feature = "dev-control"))]
    if (settings.enabled || settings.stdout) && eff > LEVEL_OFF {
        ensure_initialized(settings.file_stem, settings.json);
        MAX_LEVEL.store(eff, Ordering::Relaxed);
    } else {
        MAX_LEVEL.store(LEVEL_OFF, Ordering::Relaxed);
    }
}

pub fn set_enabled(file_stem: &str, enabled: bool) {
    let cur = MAX_LEVEL.load(Ordering::Relaxed);
    if enabled {
        ensure_initialized(file_stem, JSON_FORMAT.load(Ordering::Relaxed));
        if cur == LEVEL_OFF {
            MAX_LEVEL.store(LEVEL_INFO, Ordering::Relaxed);
        }
    } else if !STDOUT_MIRROR.load(Ordering::Relaxed) {
        MAX_LEVEL.store(LEVEL_OFF, Ordering::Relaxed);
    }
}

pub fn log(message: &str) {
    if MAX_LEVEL.load(Ordering::Relaxed) == LEVEL_OFF {
        return;
    }
    tracing::info!("{message}");
}

pub fn install_crash_hook(
    process_label: &'static str,
    version: &'static str,
    started_at: Instant,
) {
    std::panic::set_hook(Box::new(move |info| {
        let bt = Backtrace::new();
        let (epoch, iso) = now_iso_and_epoch();
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let snap = sample_current_process(process_label, version, "panic", started_at);
        let mem_line = snap
            .as_ref()
            .map(|s| {
                format!(
                    "working_set_kb={} private_bytes_kb={} handles={} gdi={} user={} uptime_secs={}",
                    s.working_set_kb,
                    s.private_bytes_kb,
                    s.handles,
                    s.gdi_objects,
                    s.user_objects,
                    s.uptime_secs
                )
            })
            .unwrap_or_else(|| String::from("unavailable"));
        let report = format!(
            "timestamp={iso}\nprocess={process_label}\nversion={version}\nthread={thread_name}\nmetrics={mem_line}\npanic={info}\n\nbacktrace:\n{bt:?}\n"
        );
        let dir = crashes_dir();
        if fs::create_dir_all(&dir).is_ok() {
            let path = dir.join(format!("crash-{process_label}-{epoch}.txt"));
            if let Ok(mut f) = OpenOptions::new().create(true).write(true).truncate(true).open(path) {
                let _ = f.write_all(report.as_bytes());
                let _ = f.flush();
            }
        }
        if MAX_LEVEL.load(Ordering::Relaxed) > LEVEL_OFF {
            tracing::error!(
                panic = %info,
                thread = %thread_name,
                metrics = %mem_line,
                "fatal process panic"
            );
            std::thread::sleep(Duration::from_millis(150));
        }
    }));
}
