use ocasum_core::config::{Config, ThemeMode, resolve_display_target, update_daemon_status};
use ocasum_core::solar;
use ocasum_core::telemetry;
use ocasum_core::win32::to_wide;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::Instant;
use win_nightlight_lib::{ColorTemperature, Nightlight, Schedule, ScheduleMode};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 0x0000_0001;
const FILE_SHARE_WRITE: u32 = 0x0000_0002;
const OPEN_EXISTING: u32 = 3;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        lp_file_name: *const u16,
        dw_desired_access: u32,
        dw_share_mode: u32,
        lp_security_attributes: *const c_void,
        dw_creation_disposition: u32,
        dw_flags_and_attributes: u32,
        h_template_file: HANDLE,
    ) -> HANDLE;
    fn DeviceIoControl(
        h_device: HANDLE,
        dw_io_control_code: u32,
        lp_in_buffer: *const c_void,
        n_in_buffer_size: u32,
        lp_out_buffer: *mut c_void,
        n_out_buffer_size: u32,
        lp_bytes_returned: *mut u32,
        lp_overlapped: *mut c_void,
    ) -> i32;
}

const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;
const DISPLAYPOLICY_BOTH: u8 = 3;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct DisplayBrightness {
    uc_display_policy: u8,
    uc_ac_brightness: u8,
    uc_dc_brightness: u8,
}

#[repr(C)]
struct PhysicalMonitor {
    h_physical_monitor: HANDLE,
    sz_physical_monitor_description: [u16; 128],
}

#[link(name = "dxva2")]
unsafe extern "system" {
    fn GetNumberOfPhysicalMonitorsFromHMONITOR(
        h_monitor: HMONITOR,
        pdw_number_of_physical_monitors: *mut u32,
    ) -> i32;
    fn GetPhysicalMonitorsFromHMONITOR(
        h_monitor: HMONITOR,
        dw_physical_monitor_array_size: u32,
        p_physical_monitor_array: *mut PhysicalMonitor,
    ) -> i32;
    fn GetMonitorBrightness(
        h_monitor: HANDLE,
        pdw_minimum_brightness: *mut u32,
        pdw_current_brightness: *mut u32,
        pdw_maximum_brightness: *mut u32,
    ) -> i32;
    fn SetMonitorBrightness(h_monitor: HANDLE, dw_new_brightness: u32) -> i32;
    fn DestroyPhysicalMonitors(
        dw_physical_monitor_array_size: u32,
        p_physical_monitor_array: *const PhysicalMonitor,
    ) -> i32;
}

fn nightlight() -> &'static Nightlight {
    static HANDLE: OnceLock<Nightlight> = OnceLock::new();
    HANDLE.get_or_init(|| Nightlight::new().with_startup_margin())
}

fn open_lcd_device() -> Option<HANDLE> {
    let path = to_wide(r"\\.\LCD");
    // SAFETY: path is NUL-terminated UTF-16 and arguments request read/write access to the display device.
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        None
    } else {
        Some(h)
    }
}

fn get_internal_brightness() -> Option<u8> {
    let h = open_lcd_device()?;
    let mut info = DisplayBrightness::default();
    let mut returned: u32 = 0;
    // SAFETY: info is valid writable memory matching DisplayBrightness size; h is a valid handle.
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            null(),
            0,
            &mut info as *mut DisplayBrightness as *mut c_void,
            size_of::<DisplayBrightness>() as u32,
            &mut returned,
            null_mut(),
        )
    };
    // SAFETY: h was returned by CreateFileW.
    unsafe {
        CloseHandle(h);
    }
    if ok != 0 {
        Some(info.uc_ac_brightness.min(100))
    } else {
        None
    }
}

fn set_internal_brightness(percent: u8) -> bool {
    let Some(h) = open_lcd_device() else {
        return false;
    };
    let p = percent.min(100);
    let info = DisplayBrightness {
        uc_display_policy: DISPLAYPOLICY_BOTH,
        uc_ac_brightness: p,
        uc_dc_brightness: p,
    };
    let mut returned: u32 = 0;
    // SAFETY: info is valid readable memory matching DisplayBrightness size; h is a valid handle.
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            &info as *const DisplayBrightness as *const c_void,
            size_of::<DisplayBrightness>() as u32,
            null_mut(),
            0,
            &mut returned,
            null_mut(),
        )
    };
    // SAFETY: h was returned by CreateFileW.
    unsafe {
        CloseHandle(h);
    }
    ok != 0
}

unsafe extern "system" fn collect_hmonitors(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> i32 {
    // SAFETY: lparam is a valid mutable pointer to Vec<HMONITOR> for the duration of EnumDisplayMonitors.
    let list = unsafe { &mut *(lparam as *mut Vec<HMONITOR>) };
    list.push(hmon);
    1
}

fn enum_hmonitors() -> Vec<HMONITOR> {
    let mut list: Vec<HMONITOR> = Vec::new();
    // SAFETY: callback writes only into the stack Vec<HMONITOR> valid during this synchronous call.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_hmonitors),
            &mut list as *mut Vec<HMONITOR> as LPARAM,
        );
    }
    list
}

fn get_ddcci_brightness() -> Option<u8> {
    for hmon in enum_hmonitors() {
        let mut count: u32 = 0;
        // SAFETY: count is a valid stack output parameter.
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) } == 0 || count == 0 {
            continue;
        }
        let mut mons: Vec<PhysicalMonitor> = (0..count)
            .map(|_| PhysicalMonitor {
                h_physical_monitor: null_mut(),
                sz_physical_monitor_description: [0u16; 128],
            })
            .collect();
        // SAFETY: mons has space for count PhysicalMonitor entries.
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, count, mons.as_mut_ptr()) } == 0 {
            continue;
        }
        let mut found = None;
        for m in &mons {
            let mut min_b: u32 = 0;
            let mut cur_b: u32 = 0;
            let mut max_b: u32 = 0;
            // SAFETY: m.h_physical_monitor is owned by mons until DestroyPhysicalMonitors below.
            if unsafe { GetMonitorBrightness(m.h_physical_monitor, &mut min_b, &mut cur_b, &mut max_b) } != 0
                && max_b > min_b
            {
                let pct = (((cur_b.saturating_sub(min_b)) as f32 / (max_b - min_b) as f32) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u8;
                found = Some(pct);
                break;
            }
        }
        // SAFETY: balances GetPhysicalMonitorsFromHMONITOR above.
        unsafe {
            DestroyPhysicalMonitors(count, mons.as_ptr());
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

fn set_ddcci_brightness(percent: u8) -> bool {
    let mut updated = false;
    let p = percent.min(100);
    for hmon in enum_hmonitors() {
        let mut count: u32 = 0;
        // SAFETY: count is a valid stack output parameter.
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) } == 0 || count == 0 {
            continue;
        }
        let mut mons: Vec<PhysicalMonitor> = (0..count)
            .map(|_| PhysicalMonitor {
                h_physical_monitor: null_mut(),
                sz_physical_monitor_description: [0u16; 128],
            })
            .collect();
        // SAFETY: mons has space for count PhysicalMonitor entries.
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, count, mons.as_mut_ptr()) } == 0 {
            continue;
        }
        for m in &mons {
            let mut min_b: u32 = 0;
            let mut cur_b: u32 = 0;
            let mut max_b: u32 = 0;
            // SAFETY: m.h_physical_monitor is owned by mons until DestroyPhysicalMonitors below.
            if unsafe { GetMonitorBrightness(m.h_physical_monitor, &mut min_b, &mut cur_b, &mut max_b) } != 0
                && max_b > min_b
            {
                let target = min_b + (((max_b - min_b) as f32 * (p as f32 / 100.0)).round() as u32);
                // SAFETY: target is clamped within [min_b, max_b].
                if unsafe { SetMonitorBrightness(m.h_physical_monitor, target.clamp(min_b, max_b)) } != 0 {
                    updated = true;
                }
            }
        }
        // SAFETY: balances GetPhysicalMonitorsFromHMONITOR above.
        unsafe {
            DestroyPhysicalMonitors(count, mons.as_ptr());
        }
    }
    updated
}

pub fn refresh_hardware_status() -> (bool, Option<u8>, Option<bool>, Option<u16>) {
    let internal = get_internal_brightness();
    let cur_b = internal.or_else(get_ddcci_brightness);
    let supported = cur_b.is_some();
    let nl_state = nightlight().read_state().ok().map(|s| s.is_active());
    let nl_k = nightlight()
        .read_settings()
        .ok()
        .and_then(|s| s.color_temperature())
        .map(|k| k.clamp(1200, 6500) as u16);
    let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.brightness_supported = supported;
        st.current_brightness = cur_b;
        st.current_night_light_on = nl_state;
        st.current_night_light_kelvin = nl_k;
    });
    (supported, cur_b, nl_state, nl_k)
}

pub fn apply_night_light(on: bool, kelvin: u16, force: bool) -> bool {
    let nl = nightlight();
    let mut changed = false;
    if let Err(err) = nl.update_settings(|s| {
        if s.mode() != ScheduleMode::Off {
            s.set_schedule(Schedule::Off);
        }
    }) {
        tracing::warn!(%err, "failed to disable native Night Light schedule");
    }

    let clamped = kelvin.clamp(1200, 6500);
    let cur_active = nl.read_state().ok().map(|s| s.is_active());
    let cur_k = nl
        .read_settings()
        .ok()
        .and_then(|s| s.color_temperature())
        .map(|k| k.clamp(1200, 6500) as u16);

    if force || cur_active != Some(on) {
        let _span = tracing::info_span!(target: "ocasum::daemon::display", "apply_night_light", on, kelvin = clamped).entered();
        if let Err(err) = nl.set_active(on) {
            tracing::warn!(%err, on, "failed to toggle Night Light state");
        } else {
            changed = true;
        }
    }
    if on && (force || cur_k != Some(clamped)) {
        let _span = tracing::info_span!(target: "ocasum::daemon::display", "apply_night_light_temp", kelvin = clamped).entered();
        if let Ok(temp) = ColorTemperature::new(clamped) {
            if let Err(err) = nl.apply_color_temperature(temp) {
                tracing::warn!(%err, kelvin = clamped, "failed to apply Night Light temperature");
            } else {
                changed = true;
            }
        }
    }
    if changed {
        let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
            st.current_night_light_on = Some(on);
            st.current_night_light_kelvin = Some(clamped);
        });
    }
    changed
}

pub fn apply_brightness_all(percent: u8, force: bool) -> bool {
    let target = percent.min(100);
    let cur = get_internal_brightness().or_else(get_ddcci_brightness);
    if !force && cur == Some(target) {
        return false;
    }
    let _span = tracing::info_span!(target: "ocasum::daemon::display", "apply_brightness", percent = target).entered();
    let i_ok = set_internal_brightness(target);
    let e_ok = set_ddcci_brightness(target);
    let changed = i_ok || e_ok;
    if changed {
        let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
            st.brightness_supported = true;
            st.current_brightness = Some(target);
        });
    }
    changed
}

pub fn apply_display_for_state(
    mode: ThemeMode,
    cfg: &Config,
    force: bool,
    started_at: Instant,
) -> Option<u32> {
    if !cfg.switch_display {
        return None;
    }
    let t0 = Instant::now();
    let now_s = solar::now_seconds_of_day();
    let (nl_on, kelvin, brightness, next_ms) = resolve_display_target(cfg, mode, now_s);
    let nl_changed = apply_night_light(nl_on, kelvin, force);
    let br_changed = if cfg.switch_brightness {
        apply_brightness_all(brightness, force)
    } else {
        false
    };
    if cfg.display_advanced_enabled && cfg.display_smooth_transition {
        let elapsed_ms = t0.elapsed().as_millis() as u64;
        if let Some(snap) = telemetry::sample_current_process(
            "daemon",
            env!("OCASUM_VERSION"),
            "display_smooth",
            started_at,
        ) {
            tracing::info!(
                mode = "smooth",
                nl_on,
                kelvin,
                brightness,
                nl_changed,
                br_changed,
                elapsed_ms,
                working_set_kb = snap.working_set_kb,
                private_bytes_kb = snap.private_bytes_kb,
                handles = snap.handles,
                cpu_user_ms = snap.cpu_user_ms,
                cpu_kernel_ms = snap.cpu_kernel_ms,
                "display smooth transition step"
            );
            let _ = telemetry::append_memory_sample(&snap);
        }
    }
    next_ms
}
