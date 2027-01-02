use ocasum_core::config::{
    Config, HdrMonitorStatus, ThemeMode, resolve_display_target, resolve_hdr_targets,
    snap_sdr_nits, update_daemon_status,
};
use ocasum_core::solar;
use ocasum_core::telemetry;
use ocasum_core::win32::to_wide;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::Instant;
use win_nightlight_lib::{ColorTemperature, Nightlight, Schedule, ScheduleMode};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_TYPE,
    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_TARGET_DEVICE_NAME, DestroyPhysicalMonitors,
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    PHYSICAL_MONITOR, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig, SetMonitorBrightness,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HANDLE};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::PCWSTR;
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR as SYS_HMONITOR};

const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;
const DISPLAYPOLICY_BOTH: u8 = 3;
const GENERIC_READ_WRITE: u32 = 0xC000_0000;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct DisplayBrightness {
    uc_display_policy: u8,
    uc_ac_brightness: u8,
    uc_dc_brightness: u8,
}

fn nightlight() -> &'static Nightlight {
    static HANDLE: OnceLock<Nightlight> = OnceLock::new();
    HANDLE.get_or_init(|| Nightlight::new().with_startup_margin())
}

fn open_lcd_device() -> Option<HANDLE> {
    let path = to_wide(r"\\.\LCD");
    // SAFETY: path is NUL-terminated UTF-16 and requests read/write access to the display device.
    let res = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_READ_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    res.ok().filter(|h| !h.is_invalid())
}

fn get_internal_brightness() -> Option<u8> {
    let h = open_lcd_device()?;
    let mut info = DisplayBrightness::default();
    let mut returned: u32 = 0;
    // SAFETY: info is valid writable memory matching DisplayBrightness size; h is a valid handle.
    let res = unsafe {
        DeviceIoControl(
            h,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some(&mut info as *mut DisplayBrightness as *mut c_void),
            size_of::<DisplayBrightness>() as u32,
            Some(&mut returned),
            None,
        )
    };
    // SAFETY: h was opened by CreateFileW above.
    unsafe {
        let _ = CloseHandle(h);
    }
    if res.is_ok() {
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
    let res = unsafe {
        DeviceIoControl(
            h,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some(&info as *const DisplayBrightness as *const c_void),
            size_of::<DisplayBrightness>() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
    };
    // SAFETY: h was opened by CreateFileW above.
    unsafe {
        let _ = CloseHandle(h);
    }
    res.is_ok()
}

unsafe extern "system" fn collect_hmonitors(
    hmon: SYS_HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> i32 {
    // SAFETY: lparam is a valid mutable pointer to Vec<HMONITOR> for the duration of EnumDisplayMonitors.
    let list = unsafe { &mut *(lparam as *mut Vec<HMONITOR>) };
    list.push(HMONITOR(hmon));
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
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) }.is_err()
            || count == 0
        {
            continue;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        // SAFETY: mons has space for count PHYSICAL_MONITOR entries.
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons) }.is_err() {
            continue;
        }
        let mut found = None;
        for m in &mons {
            let mut min_b: u32 = 0;
            let mut cur_b: u32 = 0;
            let mut max_b: u32 = 0;
            // SAFETY: m.hPhysicalMonitor is owned by mons until DestroyPhysicalMonitors below.
            if unsafe {
                GetMonitorBrightness(m.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b)
            } != 0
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
            let _ = DestroyPhysicalMonitors(&mons);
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
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) }.is_err()
            || count == 0
        {
            continue;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        // SAFETY: mons has space for count PHYSICAL_MONITOR entries.
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons) }.is_err() {
            continue;
        }
        for m in &mons {
            let mut min_b: u32 = 0;
            let mut cur_b: u32 = 0;
            let mut max_b: u32 = 0;
            // SAFETY: m.hPhysicalMonitor is owned by mons until DestroyPhysicalMonitors below.
            if unsafe {
                GetMonitorBrightness(m.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b)
            } != 0
                && max_b > min_b
            {
                let target =
                    min_b + (((max_b - min_b) as f32 * (p as f32 / 100.0)).round() as u32);
                // SAFETY: target is clamped within [min_b, max_b].
                if unsafe { SetMonitorBrightness(m.hPhysicalMonitor, target.clamp(min_b, max_b)) }
                    != 0
                {
                    updated = true;
                }
            }
        }
        // SAFETY: balances GetPhysicalMonitorsFromHMONITOR above.
        unsafe {
            let _ = DestroyPhysicalMonitors(&mons);
        }
    }
    updated
}

const DISPLAYCONFIG_DEVICE_INFO_SET_SDR_WHITE_LEVEL: i32 = 0xFFFF_FFEEu32 as i32;
const DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO_2: i32 = 15;
const ADVANCED_COLOR_MODE_HDR: u32 = 2;

#[repr(C)]
#[derive(Default)]
struct DisplayConfigSetSdrWhiteLevel {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    sdr_white_level: u32,
    final_value: u8,
}

#[repr(C)]
#[derive(Default)]
struct DisplayConfigGetAdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    color_encoding: u32,
    bits_per_color_channel: u32,
    active_color_mode: u32,
}

fn wide_slice_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn short_monitor_path(raw: &str) -> String {
    raw.split("#{").next().unwrap_or(raw).to_string()
}

fn query_active_display_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    let mut path_count: u32 = 0;
    let mut mode_count: u32 = 0;
    loop {
        // SAFETY: stack outputs are valid for GetDisplayConfigBufferSizes.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) }
            != ERROR_SUCCESS
        {
            return Vec::new();
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        // SAFETY: buffers match the queried counts.
        let err = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if err == ERROR_SUCCESS {
            paths.truncate(path_count as usize);
            return paths;
        }
        if err != ERROR_INSUFFICIENT_BUFFER {
            return Vec::new();
        }
    }
}

fn set_sdr_white_level_for_path(path: &DISPLAYCONFIG_PATH_INFO, nits: u16) -> bool {
    let snapped = snap_sdr_nits(nits) as u32;
    let packet = DisplayConfigSetSdrWhiteLevel {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_SET_SDR_WHITE_LEVEL),
            size: size_of::<DisplayConfigSetSdrWhiteLevel>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        sdr_white_level: snapped * 1000 / 80,
        final_value: 1,
    };
    // SAFETY: header.size matches DisplayConfigSetSdrWhiteLevel and header is the first field.
    let res = unsafe { DisplayConfigSetDeviceInfo(&packet.header) };
    res == ERROR_SUCCESS.0 as i32
}

pub fn enumerate_hdr_monitors() -> Vec<HdrMonitorStatus> {
    let mut out = Vec::new();
    for path in query_active_display_paths() {
        let mut name_pkt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        name_pkt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        name_pkt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
        name_pkt.header.adapterId = path.targetInfo.adapterId;
        name_pkt.header.id = path.targetInfo.id;
        // SAFETY: header matches DISPLAYCONFIG_TARGET_DEVICE_NAME.
        if unsafe { DisplayConfigGetDeviceInfo(&mut name_pkt.header) } != ERROR_SUCCESS.0 as i32 {
            continue;
        }
        let mut sdr_pkt = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
        sdr_pkt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
        sdr_pkt.header.size = size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32;
        sdr_pkt.header.adapterId = path.targetInfo.adapterId;
        sdr_pkt.header.id = path.targetInfo.id;
        // SAFETY: header matches DISPLAYCONFIG_SDR_WHITE_LEVEL.
        if unsafe { DisplayConfigGetDeviceInfo(&mut sdr_pkt.header) } != ERROR_SUCCESS.0 as i32 {
            continue;
        }
        let raw_nits = (sdr_pkt.SDRWhiteLevel as u64 * 80 / 1000) as u16;
        let current_nits = snap_sdr_nits(raw_nits);

        let mut info2 = DisplayConfigGetAdvancedColorInfo2::default();
        info2.header.r#type =
            DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO_2);
        info2.header.size = size_of::<DisplayConfigGetAdvancedColorInfo2>() as u32;
        info2.header.adapterId = path.targetInfo.adapterId;
        info2.header.id = path.targetInfo.id;
        // SAFETY: header matches DisplayConfigGetAdvancedColorInfo2.
        let hdr_active = if unsafe { DisplayConfigGetDeviceInfo(&mut info2.header) }
            == ERROR_SUCCESS.0 as i32
        {
            info2.active_color_mode == ADVANCED_COLOR_MODE_HDR
        } else {
            let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            info.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
            info.header.size = size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32;
            info.header.adapterId = path.targetInfo.adapterId;
            info.header.id = path.targetInfo.id;
            // SAFETY: header matches DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO.
            if unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } != ERROR_SUCCESS.0 as i32 {
                continue;
            }
            let ac_enabled = (unsafe { info.Anonymous.value } & 0b10) != 0;
            ac_enabled && set_sdr_white_level_for_path(&path, current_nits)
        };

        if !hdr_active {
            continue;
        }
        let dev_path = short_monitor_path(&wide_slice_to_string(&name_pkt.monitorDevicePath));
        let friendly = wide_slice_to_string(&name_pkt.monitorFriendlyDeviceName);
        let name = if friendly.trim().is_empty() {
            format!("HDR Monitor {}", out.len() + 1)
        } else {
            friendly
        };
        out.push(HdrMonitorStatus {
            path: dev_path,
            name,
            hdr_active,
            current_nits,
        });
    }
    out
}

pub fn apply_hdr_targets(targets: &[(String, u16)]) -> bool {
    if targets.is_empty() {
        return false;
    }
    let mut changed = false;
    for path in query_active_display_paths() {
        let mut name_pkt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        name_pkt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        name_pkt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
        name_pkt.header.adapterId = path.targetInfo.adapterId;
        name_pkt.header.id = path.targetInfo.id;
        // SAFETY: header matches DISPLAYCONFIG_TARGET_DEVICE_NAME.
        if unsafe { DisplayConfigGetDeviceInfo(&mut name_pkt.header) } != ERROR_SUCCESS.0 as i32 {
            continue;
        }
        let dev_path = short_monitor_path(&wide_slice_to_string(&name_pkt.monitorDevicePath));
        if let Some((_, nits)) = targets.iter().find(|(p, _)| *p == dev_path)
            && set_sdr_white_level_for_path(&path, *nits)
        {
            changed = true;
        }
    }
    changed
}

pub fn refresh_hardware_status() -> (bool, Option<u8>, Option<bool>, Option<u16>) {
    let internal = get_internal_brightness();
    let cur_b = internal.or_else(get_ddcci_brightness);
    let supported = cur_b.is_some();
    let als_supported = crate::sensors::has_ambient_light_sensor();
    let has_battery = crate::conditions::has_battery();
    let hdr_monitors = enumerate_hdr_monitors();
    let nl_state = nightlight().read_state().ok().map(|s| s.is_active());
    let nl_k = nightlight()
        .read_settings()
        .ok()
        .and_then(|s| s.color_temperature())
        .map(|k| k.clamp(1200, 6500) as u16);
    let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.brightness_supported = supported;
        st.als_supported = als_supported;
        st.has_battery = has_battery;
        st.hdr_monitors = hdr_monitors;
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
    let (nl_on, kelvin, br_on, brightness, next_ms) = resolve_display_target(cfg, mode, now_s);
    let nl_changed = apply_night_light(nl_on, kelvin, force);
    let br_changed = if br_on {
        apply_brightness_all(brightness, force)
    } else {
        false
    };
    let hdr_targets = resolve_hdr_targets(cfg, mode, now_s);
    let hdr_changed = apply_hdr_targets(&hdr_targets);
    let _ = hdr_changed;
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
