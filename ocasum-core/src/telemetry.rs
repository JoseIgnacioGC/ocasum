use crate::config::logs_dir;
use crate::error::{CoreResult, OcasumError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_STATS_FILE_BYTES: u64 = 5 * 1024 * 1024;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const GR_GDIOBJECTS: u32 = 0;
const GR_USEROBJECTS: u32 = 1;

#[repr(C)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut ProcessMemoryCountersEx,
        cb: u32,
    ) -> i32;
    fn GetProcessHandleCount(process: *mut c_void, handle_count: *mut u32) -> i32;
    fn GetGuiResources(process: *mut c_void, flags: u32) -> u32;
    fn GetProcessTimes(
        process: *mut c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessMetricsSnapshot {
    pub ts_epoch: u64,
    pub ts_iso: String,
    pub process: String,
    pub version: String,
    pub pid: u32,
    pub uptime_secs: u64,
    pub working_set_kb: u64,
    pub peak_working_set_kb: u64,
    pub private_bytes_kb: u64,
    pub pagefile_kb: u64,
    pub handles: u32,
    pub gdi_objects: u32,
    pub user_objects: u32,
    pub cpu_user_ms: u64,
    pub cpu_kernel_ms: u64,
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessStatsBucket {
    pub process: String,
    pub sample_count: usize,
    pub first_ts: String,
    pub last_ts: String,
    pub span_hours: f64,
    pub working_set_min_mb: f64,
    pub working_set_p50_mb: f64,
    pub working_set_avg_mb: f64,
    pub working_set_p95_mb: f64,
    pub working_set_max_mb: f64,
    pub private_min_mb: f64,
    pub private_p50_mb: f64,
    pub private_avg_mb: f64,
    pub private_p95_mb: f64,
    pub private_max_mb: f64,
    pub max_handles: u32,
    pub max_gdi_objects: u32,
    pub max_user_objects: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatsReport {
    pub stats_file: String,
    pub filter_days: Option<u32>,
    pub buckets: Vec<ProcessStatsBucket>,
    pub live_daemon: Option<ProcessMetricsSnapshot>,
    pub live_ui: Option<ProcessMetricsSnapshot>,
}

fn filetime_to_ms(ft: FileTime) -> u64 {
    let ticks = ((ft.high as u64) << 32) | (ft.low as u64);
    ticks / 10_000
}

pub fn now_iso_and_epoch() -> (u64, String) {
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let iso = jiff::Timestamp::now().to_string();
    (epoch, iso)
}

fn query_handle_metrics(
    proc_handle: *mut c_void,
    pid: u32,
    process_name: &str,
    version: &str,
    state: &str,
    uptime_secs: u64,
) -> Option<ProcessMetricsSnapshot> {
    let mut mem: ProcessMemoryCountersEx = unsafe { std::mem::zeroed() };
    mem.cb = std::mem::size_of::<ProcessMemoryCountersEx>() as u32;
    if unsafe { K32GetProcessMemoryInfo(proc_handle, &mut mem, mem.cb) } == 0 {
        return None;
    }
    let mut handles: u32 = 0;
    unsafe {
        GetProcessHandleCount(proc_handle, &mut handles);
    }
    let gdi_objects = unsafe { GetGuiResources(proc_handle, GR_GDIOBJECTS) };
    let user_objects = unsafe { GetGuiResources(proc_handle, GR_USEROBJECTS) };
    let mut ft_create = FileTime::default();
    let mut ft_exit = FileTime::default();
    let mut ft_kernel = FileTime::default();
    let mut ft_user = FileTime::default();
    let (cpu_kernel_ms, cpu_user_ms) = if unsafe {
        GetProcessTimes(
            proc_handle,
            &mut ft_create,
            &mut ft_exit,
            &mut ft_kernel,
            &mut ft_user,
        )
    } != 0
    {
        (filetime_to_ms(ft_kernel), filetime_to_ms(ft_user))
    } else {
        (0, 0)
    };
    let (ts_epoch, ts_iso) = now_iso_and_epoch();
    let private_bytes = if mem.private_usage > 0 {
        mem.private_usage
    } else {
        mem.pagefile_usage
    };
    Some(ProcessMetricsSnapshot {
        ts_epoch,
        ts_iso,
        process: process_name.to_string(),
        version: version.to_string(),
        pid,
        uptime_secs,
        working_set_kb: (mem.working_set_size / 1024) as u64,
        peak_working_set_kb: (mem.peak_working_set_size / 1024) as u64,
        private_bytes_kb: (private_bytes / 1024) as u64,
        pagefile_kb: (mem.pagefile_usage / 1024) as u64,
        handles,
        gdi_objects,
        user_objects,
        cpu_user_ms,
        cpu_kernel_ms,
        state: state.to_string(),
    })
}

pub fn sample_current_process(
    process_name: &str,
    version: &str,
    state: &str,
    started_at: Instant,
) -> Option<ProcessMetricsSnapshot> {
    let handle = unsafe { GetCurrentProcess() };
    let pid = unsafe { GetCurrentProcessId() };
    query_handle_metrics(
        handle,
        pid,
        process_name,
        version,
        state,
        started_at.elapsed().as_secs(),
    )
}

pub fn sample_pid(
    pid: u32,
    process_name: &str,
    version: &str,
    state: &str,
) -> Option<ProcessMetricsSnapshot> {
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let snap = query_handle_metrics(handle, pid, process_name, version, state, 0);
    unsafe {
        CloseHandle(handle);
    }
    snap
}

pub fn memory_stats_path() -> PathBuf {
    logs_dir().join("memory-stats.jsonl")
}

fn rotate_if_needed(path: &PathBuf) {
    if let Ok(meta) = fs::metadata(path)
        && meta.len() >= MAX_STATS_FILE_BYTES {
            let prev = path.with_file_name("memory-stats.prev.jsonl");
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(path, prev);
        }
}

pub fn append_memory_sample(snapshot: &ProcessMetricsSnapshot) -> CoreResult<()> {
    let path = memory_stats_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| OcasumError::Telemetry(e.to_string()))?;
    }
    rotate_if_needed(&path);
    let line = serde_json::to_string(snapshot).map_err(|e| OcasumError::Telemetry(e.to_string()))?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| OcasumError::Telemetry(e.to_string()))?;
    writeln!(file, "{line}").map_err(|e| OcasumError::Telemetry(e.to_string()))
}

pub fn reset_memory_stats() -> CoreResult<()> {
    let path = memory_stats_path();
    let prev = path.with_file_name("memory-stats.prev.jsonl");
    if path.exists() {
        fs::remove_file(&path).map_err(|e| OcasumError::Telemetry(e.to_string()))?;
    }
    if prev.exists() {
        fs::remove_file(&prev).map_err(|e| OcasumError::Telemetry(e.to_string()))?;
    }
    Ok(())
}

fn load_samples_from_file(path: &PathBuf, min_epoch: u64, out: &mut Vec<ProcessMetricsSnapshot>) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let reader = BufReader::new(file);
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(sample) = serde_json::from_str::<ProcessMetricsSnapshot>(trimmed)
            && sample.ts_epoch >= min_epoch {
                out.push(sample);
            }
    }
}

fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn summarize_bucket(process: String, mut items: Vec<ProcessMetricsSnapshot>) -> ProcessStatsBucket {
    items.sort_by_key(|s| s.ts_epoch);
    let count = items.len();
    let first = items.first().map(|s| s.ts_iso.clone()).unwrap_or_default();
    let last = items.last().map(|s| s.ts_iso.clone()).unwrap_or_default();
    let first_ep = items.first().map(|s| s.ts_epoch).unwrap_or(0);
    let last_ep = items.last().map(|s| s.ts_epoch).unwrap_or(0);
    let span_hours = last_ep.saturating_sub(first_ep) as f64 / 3600.0;

    let mut ws: Vec<f64> = items
        .iter()
        .map(|s| s.working_set_kb as f64 / 1024.0)
        .collect();
    ws.sort_by(f64::total_cmp);
    let ws_sum: f64 = ws.iter().sum();

    let mut priv_mb: Vec<f64> = items
        .iter()
        .map(|s| s.private_bytes_kb as f64 / 1024.0)
        .collect();
    priv_mb.sort_by(f64::total_cmp);
    let priv_sum: f64 = priv_mb.iter().sum();

    ProcessStatsBucket {
        process,
        sample_count: count,
        first_ts: first,
        last_ts: last,
        span_hours,
        working_set_min_mb: ws.first().copied().unwrap_or(0.0),
        working_set_p50_mb: percentile_sorted(&ws, 0.50),
        working_set_avg_mb: if count > 0 { ws_sum / count as f64 } else { 0.0 },
        working_set_p95_mb: percentile_sorted(&ws, 0.95),
        working_set_max_mb: ws.last().copied().unwrap_or(0.0),
        private_min_mb: priv_mb.first().copied().unwrap_or(0.0),
        private_p50_mb: percentile_sorted(&priv_mb, 0.50),
        private_avg_mb: if count > 0 {
            priv_sum / count as f64
        } else {
            0.0
        },
        private_p95_mb: percentile_sorted(&priv_mb, 0.95),
        private_max_mb: priv_mb.last().copied().unwrap_or(0.0),
        max_handles: items.iter().map(|s| s.handles).max().unwrap_or(0),
        max_gdi_objects: items.iter().map(|s| s.gdi_objects).max().unwrap_or(0),
        max_user_objects: items.iter().map(|s| s.user_objects).max().unwrap_or(0),
    }
}

pub fn build_stats_report(
    days: Option<u32>,
    live_daemon: Option<ProcessMetricsSnapshot>,
    live_ui: Option<ProcessMetricsSnapshot>,
) -> StatsReport {
    let now_epoch = now_iso_and_epoch().0;
    let min_epoch = days
        .map(|d| now_epoch.saturating_sub((d as u64).saturating_mul(86_400)))
        .unwrap_or(0);
    let path = memory_stats_path();
    let prev = path.with_file_name("memory-stats.prev.jsonl");
    let mut samples = Vec::new();
    load_samples_from_file(&prev, min_epoch, &mut samples);
    load_samples_from_file(&path, min_epoch, &mut samples);

    let mut grouped: BTreeMap<String, Vec<ProcessMetricsSnapshot>> = BTreeMap::new();
    for s in samples {
        grouped.entry(s.process.clone()).or_default().push(s);
    }
    let buckets = grouped
        .into_iter()
        .map(|(proc_name, list)| summarize_bucket(proc_name, list))
        .collect();

    StatsReport {
        stats_file: path.to_string_lossy().to_string(),
        filter_days: days,
        buckets,
        live_daemon,
        live_ui,
    }
}

pub fn format_stats_report(report: &StatsReport, as_json: bool) -> String {
    if as_json {
        return serde_json::to_string_pretty(report).unwrap_or_else(|_| String::from("{}"));
    }
    let mut out = String::new();
    out.push_str(&format!("Stats file: {}\n", report.stats_file));
    if let Some(days) = report.filter_days {
        out.push_str(&format!("Window: last {days} day(s)\n"));
    } else {
        out.push_str("Window: all recorded history\n");
    }
    if let Some(ref d) = report.live_daemon {
        out.push_str(&format!(
            "Live daemon (pid {}): WorkingSet={:.2} MB, Private={:.2} MB, Peak={:.2} MB, Handles={}, GDI={}, USER={}\n",
            d.pid,
            d.working_set_kb as f64 / 1024.0,
            d.private_bytes_kb as f64 / 1024.0,
            d.peak_working_set_kb as f64 / 1024.0,
            d.handles,
            d.gdi_objects,
            d.user_objects
        ));
    } else {
        out.push_str("Live daemon: not running\n");
    }
    if let Some(ref u) = report.live_ui {
        out.push_str(&format!(
            "Live UI (pid {}): WorkingSet={:.2} MB, Private={:.2} MB, Peak={:.2} MB, Handles={}, GDI={}, USER={}\n",
            u.pid,
            u.working_set_kb as f64 / 1024.0,
            u.private_bytes_kb as f64 / 1024.0,
            u.peak_working_set_kb as f64 / 1024.0,
            u.handles,
            u.gdi_objects,
            u.user_objects
        ));
    } else {
        out.push_str("Live UI: not running\n");
    }
    if report.buckets.is_empty() {
        out.push_str("Historical samples: none recorded yet\n");
        return out;
    }
    for b in &report.buckets {
        out.push_str(&format!(
            "\n[{}] {} samples ({:.2}h: {} -> {})\n",
            b.process, b.sample_count, b.span_hours, b.first_ts, b.last_ts
        ));
        out.push_str(&format!(
            "  WorkingSet MB : min={:.2}  p50={:.2}  avg={:.2}  p95={:.2}  max={:.2}\n",
            b.working_set_min_mb,
            b.working_set_p50_mb,
            b.working_set_avg_mb,
            b.working_set_p95_mb,
            b.working_set_max_mb
        ));
        out.push_str(&format!(
            "  Private MB    : min={:.2}  p50={:.2}  avg={:.2}  p95={:.2}  max={:.2}\n",
            b.private_min_mb,
            b.private_p50_mb,
            b.private_avg_mb,
            b.private_p95_mb,
            b.private_max_mb
        ));
        out.push_str(&format!(
            "  Peak OS objs  : handles={}  gdi={}  user={}\n",
            b.max_handles, b.max_gdi_objects, b.max_user_objects
        ));
    }
    out
}
