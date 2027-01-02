use ocasum_core::config::Config;
use ocasum_core::win32::to_wide;
use std::collections::HashMap;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::PCWSTR;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};

const GPU_COUNTER_PATH: &str = r"\GPU Engine(*engtype_3D)\Utilization Percentage";

static GPU_ENABLED: AtomicBool = AtomicBool::new(false);
static GPU_SAMPLE_SECS: AtomicU32 = AtomicU32::new(5);
static GPU_UTIL_PERCENT: AtomicU32 = AtomicU32::new(0);
static GPU_SAMPLER_STARTED: AtomicBool = AtomicBool::new(false);

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn is_postponed(cfg: &Config) -> bool {
    cfg.postponed_until_epoch > now_unix_secs()
}

pub fn is_remote_session() -> bool {
    #[cfg(feature = "dev-control")]
    if let Some(v) = simulated_rdp() {
        return v;
    }
    // SAFETY: GetSystemMetrics has no preconditions.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

pub fn is_fullscreen_or_game() -> bool {
    #[cfg(feature = "dev-control")]
    if let Some(v) = simulated_fullscreen() {
        return v;
    }
    let mut state: i32 = 0;
    // SAFETY: state is a valid mutable stack integer for the output parameter.
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr == 0 && (state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

pub fn gpu_utilization_percent() -> u32 {
    #[cfg(feature = "dev-control")]
    if let Some(v) = simulated_gpu_percent() {
        return v;
    }
    GPU_UTIL_PERCENT.load(Ordering::Relaxed)
}

fn extract_luid_key(name: &str) -> &str {
    if let Some(start) = name.find("luid_") {
        let rest = &name[start..];
        let mut underscores = 0usize;
        for (idx, ch) in rest.char_indices() {
            if ch == '_' {
                underscores += 1;
                if underscores == 3 {
                    return &rest[..idx];
                }
            }
        }
        rest
    } else {
        "default"
    }
}

fn sample_gpu_3d_once(sample_secs: u32) -> Option<u32> {
    let mut query = PDH_HQUERY(std::ptr::null_mut());
    if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
        return None;
    }
    struct QueryGuard(PDH_HQUERY);
    impl Drop for QueryGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = PdhCloseQuery(self.0);
            }
        }
    }
    let _guard = QueryGuard(query);

    let path_w = to_wide(GPU_COUNTER_PATH);
    let mut counter = PDH_HCOUNTER(std::ptr::null_mut());
    if unsafe { PdhAddEnglishCounterW(query, PCWSTR(path_w.as_ptr()), 0, &mut counter) } != 0 {
        return None;
    }
    if unsafe { PdhCollectQueryData(query) } != 0 {
        return None;
    }
    let secs = sample_secs.max(1);
    for _ in 0..secs {
        if !GPU_ENABLED.load(Ordering::Relaxed) {
            return None;
        }
        thread::sleep(Duration::from_secs(1));
    }
    if unsafe { PdhCollectQueryData(query) } != 0 {
        return None;
    }
    let mut buf_size: u32 = 0;
    let mut item_count: u32 = 0;
    let status1 = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut buf_size, &mut item_count, None)
    };
    if status1 != PDH_MORE_DATA || buf_size == 0 {
        return Some(0);
    }
    let item_size = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let cap = (buf_size as usize).div_ceil(item_size);
    let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); cap];
    let mut actual_size = (cap * item_size) as u32;
    let status2 = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut actual_size,
            &mut item_count,
            Some(buffer.as_mut_ptr()),
        )
    };
    if status2 != 0 {
        return None;
    }
    let mut per_gpu: HashMap<String, f64> = HashMap::new();
    let len = (item_count as usize).min(buffer.len());
    for item in &buffer[..len] {
        let cstatus = item.FmtValue.CStatus;
        if cstatus != PDH_CSTATUS_VALID_DATA && cstatus != PDH_CSTATUS_NEW_DATA {
            continue;
        }
        let val = unsafe { item.FmtValue.Anonymous.doubleValue };
        if !val.is_finite() || val <= 0.0 {
            continue;
        }
        let name = if !item.szName.is_null() {
            unsafe { item.szName.to_string().unwrap_or_default() }
        } else {
            String::new()
        };
        let key = extract_luid_key(&name).to_owned();
        *per_gpu.entry(key).or_insert(0.0) += val;
    }
    let max_pct = per_gpu
        .values()
        .copied()
        .fold(0.0_f64, f64::max)
        .clamp(0.0, 100.0);
    Some(max_pct.round() as u32)
}

pub fn ensure_gpu_sampler(enabled: bool, sample_secs: u32) {
    let clamped_secs = sample_secs.max(1);
    GPU_SAMPLE_SECS.store(clamped_secs, Ordering::Relaxed);
    GPU_ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        GPU_UTIL_PERCENT.store(0, Ordering::Relaxed);
        return;
    }
    if GPU_SAMPLER_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        thread::spawn(|| {
            let mut logged_err = false;
            loop {
                if !GPU_ENABLED.load(Ordering::Relaxed) {
                    GPU_UTIL_PERCENT.store(0, Ordering::Relaxed);
                    thread::sleep(Duration::from_secs(1));
                    continue;
                }
                let secs = GPU_SAMPLE_SECS.load(Ordering::Relaxed).max(1);
                match sample_gpu_3d_once(secs) {
                    Some(pct) => {
                        GPU_UTIL_PERCENT.store(pct, Ordering::Relaxed);
                        logged_err = false;
                    }
                    None => {
                        if GPU_ENABLED.load(Ordering::Relaxed) && !logged_err {
                            tracing::warn!("pdh gpu utilization query unavailable");
                            logged_err = true;
                        }
                        GPU_UTIL_PERCENT.store(0, Ordering::Relaxed);
                        thread::sleep(Duration::from_secs(secs as u64));
                    }
                }
            }
        });
    }
}

pub fn is_blocked_process_running(list: &[String]) -> bool {
    if list.is_empty() {
        return false;
    }
    let lowered: Vec<String> = list
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if lowered.is_empty() {
        return false;
    }
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return false;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut found = false;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            let stem = name.trim_end_matches(".exe");
            if lowered.iter().any(|b| {
                let b_stem = b.trim_end_matches(".exe");
                b == &name || b_stem == stem
            }) {
                found = true;
                break;
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    found
}

pub fn idle_minutes() -> u32 {
    #[cfg(feature = "dev-control")]
    if let Some(v) = simulated_idle_minutes() {
        return v;
    }
    let mut lii = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: cbSize is initialized to the exact size of LASTINPUTINFO.
    if unsafe { GetLastInputInfo(&mut lii) } == 0 {
        return 0;
    }
    // SAFETY: GetTickCount has no preconditions.
    let now = unsafe { GetTickCount() };
    now.wrapping_sub(lii.dwTime) / 60_000
}

pub fn has_battery() -> bool {
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: status is a valid stack buffer of type SYSTEM_POWER_STATUS.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return false;
    }
    status.BatteryFlag != 255 && (status.BatteryFlag & 128) == 0
}

pub fn is_on_ac_power() -> bool {
    #[cfg(feature = "dev-control")]
    if let Some(v) = simulated_on_ac() {
        return v;
    }
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: status is a valid stack buffer of type SYSTEM_POWER_STATUS.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return true;
    }
    status.ACLineStatus != 0
}

pub fn power_forces_dark(cfg: &Config) -> bool {
    #[cfg(feature = "dev-control")]
    {
        if cfg.dark_on_energy_saver && simulated_energy_saver() == Some(true) {
            return true;
        }
        if cfg.dark_on_battery && simulated_on_ac() == Some(false) {
            return true;
        }
        if simulated_energy_saver().is_some() && simulated_on_ac().is_some() {
            return false;
        }
    }
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: status is a valid stack buffer of type SYSTEM_POWER_STATUS.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return false;
    }
    if cfg.dark_on_energy_saver
        && {
            #[cfg(feature = "dev-control")]
            {
                simulated_energy_saver().unwrap_or(status.SystemStatusFlag == 1)
            }
            #[cfg(not(feature = "dev-control"))]
            {
                status.SystemStatusFlag == 1
            }
        }
    {
        return true;
    }
    if cfg.dark_on_battery
        && {
            #[cfg(feature = "dev-control")]
            {
                !simulated_on_ac().unwrap_or(status.ACLineStatus != 0)
            }
            #[cfg(not(feature = "dev-control"))]
            {
                status.ACLineStatus == 0
            }
        }
    {
        return true;
    }
    false
}

#[cfg(feature = "dev-control")]
#[derive(Default, Clone, serde::Serialize)]
pub struct SimulatedState {
    pub on_ac: Option<bool>,
    pub energy_saver: Option<bool>,
    pub rdp: Option<bool>,
    pub fullscreen: Option<bool>,
    pub gpu_percent: Option<u32>,
    pub idle_minutes: Option<u32>,
    pub als_lux: Option<f32>,
}

#[cfg(feature = "dev-control")]
static SIM_STATE: std::sync::Mutex<SimulatedState> = std::sync::Mutex::new(SimulatedState {
    on_ac: None,
    energy_saver: None,
    rdp: None,
    fullscreen: None,
    gpu_percent: None,
    idle_minutes: None,
    als_lux: None,
});

#[cfg(feature = "dev-control")]
fn sim_lock() -> std::sync::MutexGuard<'static, SimulatedState> {
    match SIM_STATE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

#[cfg(feature = "dev-control")]
pub fn set_simulated_on_ac(v: Option<bool>) {
    sim_lock().on_ac = v;
}
#[cfg(feature = "dev-control")]
pub fn set_simulated_energy_saver(v: Option<bool>) {
    sim_lock().energy_saver = v;
}
#[cfg(feature = "dev-control")]
pub fn set_simulated_rdp(v: Option<bool>) {
    sim_lock().rdp = v;
}
#[cfg(feature = "dev-control")]
pub fn set_simulated_fullscreen(v: Option<bool>) {
    sim_lock().fullscreen = v;
}
#[cfg(feature = "dev-control")]
pub fn set_simulated_gpu_percent(v: Option<u32>) {
    sim_lock().gpu_percent = v;
}
#[cfg(feature = "dev-control")]
pub fn set_simulated_idle_minutes(v: Option<u32>) {
    sim_lock().idle_minutes = v;
}
#[cfg(feature = "dev-control")]
pub fn set_simulated_als_lux(v: Option<f32>) {
    sim_lock().als_lux = v;
}
#[cfg(feature = "dev-control")]
pub fn clear_simulated() {
    *sim_lock() = SimulatedState::default();
}
#[cfg(feature = "dev-control")]
pub fn simulated_on_ac() -> Option<bool> {
    sim_lock().on_ac
}
#[cfg(feature = "dev-control")]
pub fn simulated_energy_saver() -> Option<bool> {
    sim_lock().energy_saver
}
#[cfg(feature = "dev-control")]
pub fn simulated_rdp() -> Option<bool> {
    sim_lock().rdp
}
#[cfg(feature = "dev-control")]
pub fn simulated_fullscreen() -> Option<bool> {
    sim_lock().fullscreen
}
#[cfg(feature = "dev-control")]
pub fn simulated_gpu_percent() -> Option<u32> {
    sim_lock().gpu_percent
}
#[cfg(feature = "dev-control")]
pub fn simulated_idle_minutes() -> Option<u32> {
    sim_lock().idle_minutes
}
#[cfg(feature = "dev-control")]
pub fn simulated_als_lux() -> Option<f32> {
    sim_lock().als_lux
}
#[cfg(feature = "dev-control")]
pub fn simulated_snapshot() -> SimulatedState {
    sim_lock().clone()
}

pub fn should_block_for_runtime_conditions(cfg: &Config) -> bool {
    if cfg.pause_on_rdp && is_remote_session() {
        return true;
    }
    if cfg.skip_on_games {
        if is_fullscreen_or_game() {
            return true;
        }
        if cfg.gpu_gaming_enabled && gpu_utilization_percent() >= cfg.gpu_threshold_percent {
            return true;
        }
    }
    if cfg.skip_on_processes && is_blocked_process_running(&cfg.process_block_list) {
        return true;
    }
    if cfg.require_idle && idle_minutes() < cfg.idle_threshold_min {
        return true;
    }
    false
}
