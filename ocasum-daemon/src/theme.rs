use crate::conditions;
use crate::config::{
    AreaBehavior, Config, ScheduleMode, SwitchSource, ThemeMode, WallpaperMode, WallpaperPosition,
    WallpaperSlot, to_wide, update_status,
};
use crate::logger;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Devices::Sensors::LightSensor;
use windows::Win32::Foundation::{COLORREF, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DSD_FORWARD, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN,
    DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
};
use windows::core::{BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Graphics::Gdi::COLOR_DESKTOP;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, REG_SZ, RegCloseKey, RegCreateKeyW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_SETCURSORS, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE,
    SPIF_UPDATEINIFILE, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_RECORDED_SCRIPT_ERRORS: usize = 20;
const GEO_REFRESH_INTERVAL_SECS: u64 = 1800;
const NIGHT_LIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

const CLSID_THEME_MANAGER: GUID = GUID::from_u128(0xc04b329e_5823_4415_9c93_ba44688947b0);
const IID_ITHEME_MANAGER: GUID = GUID::from_u128(0x0646ebbe_c1b7_4045_8fd0_ffd65d3fc792);

const CURSOR_KEYS: [&str; 17] = [
    "Arrow",
    "Help",
    "AppStarting",
    "Wait",
    "Crosshair",
    "IBeam",
    "NWPen",
    "No",
    "SizeNS",
    "SizeWE",
    "SizeNWSE",
    "SizeNESW",
    "SizeAll",
    "UpArrow",
    "Hand",
    "Pin",
    "Person",
];

static CACHED_GEO_COORDS: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static LAST_GEO_FETCH_EPOCH: AtomicU64 = AtomicU64::new(0);
static GEO_FETCH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn apartment() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE,
        }
    }

    fn multithreaded() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

#[repr(C)]
struct IThemeManagerVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_current_theme: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    apply_theme: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
}

#[repr(C)]
struct IThemeManagerRaw {
    vtbl: *const IThemeManagerVtbl,
}

pub fn current_mode() -> ThemeMode {
    match query_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) {
        Some(1) => ThemeMode::Light,
        Some(_) => ThemeMode::Dark,
        None => ThemeMode::Dark,
    }
}

fn query_reg_dword(subkey: &str, name: &str) -> Option<u32> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return None;
    }
    let mut val: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut reg_type: u32 = 0;
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            &mut val as *mut u32 as *mut u8,
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q == 0 { Some(val) } else { None }
}

fn query_reg_binary(subkey: &str, name: &str) -> Option<Vec<u8>> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return None;
    }
    let mut size: u32 = 0;
    let mut reg_type: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut size,
        )
    };
    if q1 != 0 || size == 0 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q2 != 0 {
        return None;
    }
    buf.truncate(size as usize);
    Some(buf)
}

fn set_reg_dword(subkey: &str, name: &str, val: u32) {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey_w.as_ptr(), &mut hkey) } == 0 {
        unsafe {
            RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_DWORD,
                &val as *const u32 as *const u8,
                std::mem::size_of::<u32>() as u32,
            );
            RegCloseKey(hkey);
        }
    }
}

fn set_reg_sz(subkey: &str, name: Option<&str>, val: &str) {
    let subkey_w = to_wide(subkey);
    let name_w = name.map(to_wide);
    let data_w = to_wide(val);
    let mut hkey = null_mut();
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey_w.as_ptr(), &mut hkey) } == 0 {
        let name_ptr = match &name_w {
            Some(v) => v.as_ptr(),
            None => null(),
        };
        unsafe {
            RegSetValueExW(
                hkey,
                name_ptr,
                0,
                REG_SZ,
                data_w.as_ptr() as *const u8,
                (data_w.len() * 2) as u32,
            );
            RegCloseKey(hkey);
        }
    }
}

fn query_reg_sz(subkey: &str, name: &str) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return None;
    }
    let mut size: u32 = 0;
    let mut reg_type: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut size,
        )
    };
    if q1 != 0 || size == 0 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q2 != 0 {
        return None;
    }
    while buf.last() == Some(&0) {
        buf.pop();
    }
    Some(String::from_utf16_lossy(&buf))
}

fn broadcast_setting_change(section: &str) {
    let param = to_wide(section);
    let mut result: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            2000,
            &mut result,
        );
    }
}

fn broadcast_theme_change() {
    broadcast_setting_change("ImmersiveColorSet");
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

fn create_desktop_wallpaper() -> Option<IDesktopWallpaper> {
    unsafe {
        CoCreateInstance(&DesktopWallpaper, None, CLSCTX_LOCAL_SERVER)
            .or_else(|_| CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL))
            .ok()
    }
}

fn get_monitor_ids_from(dw: &IDesktopWallpaper) -> Vec<(String, String)> {
    let Ok(count) = (unsafe { dw.GetMonitorDevicePathCount() }) else {
        return Vec::new();
    };
    let mut result = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(pw) = unsafe { dw.GetMonitorDevicePathAt(idx) } {
            if !pw.is_null() {
                let id = unsafe { pw.to_string().unwrap_or_default() };
                unsafe {
                    CoTaskMemFree(Some(pw.as_ptr() as *const c_void));
                }
                if !id.is_empty() {
                    result.push((id, format!("Monitor {}", idx + 1)));
                }
            }
        }
    }
    result
}

pub fn enumerate_monitors() -> Vec<(String, String)> {
    let _com = ComGuard::apartment();
    let Some(dw) = create_desktop_wallpaper() else {
        return Vec::new();
    };
    get_monitor_ids_from(&dw)
}

fn wallpaper_position_dw(pos: WallpaperPosition) -> DESKTOP_WALLPAPER_POSITION {
    match pos {
        WallpaperPosition::Fill => DWPOS_FILL,
        WallpaperPosition::Fit => DWPOS_FIT,
        WallpaperPosition::Stretch => DWPOS_STRETCH,
        WallpaperPosition::Tile => DWPOS_TILE,
        WallpaperPosition::Center => DWPOS_CENTER,
        WallpaperPosition::Span => DWPOS_SPAN,
    }
}

fn apply_wallpaper_position(pos: WallpaperPosition) {
    let (style, tile) = match pos {
        WallpaperPosition::Fill => ("10", "0"),
        WallpaperPosition::Fit => ("6", "0"),
        WallpaperPosition::Stretch => ("2", "0"),
        WallpaperPosition::Tile => ("0", "1"),
        WallpaperPosition::Center => ("0", "0"),
        WallpaperPosition::Span => ("22", "0"),
    };
    set_reg_sz(r"Control Panel\Desktop", Some("WallpaperStyle"), style);
    set_reg_sz(r"Control Panel\Desktop", Some("TileWallpaper"), tile);
}

fn apply_spotlight(dw: Option<&IDesktopWallpaper>) {
    set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
        "BackgroundType",
        3,
    );
    set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings",
        "EnabledState",
        1,
    );
    if let Some(wallpaper) = dw {
        unsafe {
            let _ = wallpaper.AdvanceSlideshow(PCWSTR::null(), DSD_FORWARD);
        }
    }
    broadcast_setting_change("Desktop");
}

fn apply_solid_color(hex: &str, dw: Option<&IDesktopWallpaper>, monitor_id: Option<&str>) {
    set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
        "BackgroundType",
        1,
    );
    let empty_w = to_wide("");
    if let Some(wallpaper) = dw {
        let mon_w = monitor_id.map(to_wide);
        let mon_ptr = mon_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        unsafe {
            let _ = wallpaper.SetWallpaper(mon_ptr, PCWSTR(empty_w.as_ptr()));
        }
    } else {
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                empty_w.as_ptr() as *mut _,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            );
        }
    }
    if let Some((r, g, b)) = parse_hex_rgb(hex) {
        set_reg_sz(
            r"Control Panel\Colors",
            Some("Background"),
            &format!("{} {} {}", r, g, b),
        );
        let colorref: u32 = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
        if let Some(wallpaper) = dw {
            unsafe {
                let _ = wallpaper.SetBackgroundColor(COLORREF(colorref));
            }
        }
        let idx = COLOR_DESKTOP as i32;
        unsafe {
            windows_sys::Win32::Graphics::Gdi::SetSysColors(1, &idx, &colorref);
        }
    }
}

fn apply_single_wallpaper(slot: &WallpaperSlot, dw: Option<&IDesktopWallpaper>) {
    match slot.mode {
        WallpaperMode::Picture => {
            if slot.path.is_empty() || !Path::new(&slot.path).exists() {
                return;
            }
            set_reg_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
                "BackgroundType",
                0,
            );
            apply_wallpaper_position(slot.position);
            let path_w = to_wide(&slot.path);
            if let Some(wallpaper) = dw {
                unsafe {
                    let _ = wallpaper.SetPosition(wallpaper_position_dw(slot.position));
                    if wallpaper
                        .SetWallpaper(PCWSTR::null(), PCWSTR(path_w.as_ptr()))
                        .is_ok()
                    {
                        return;
                    }
                }
            }
            unsafe {
                SystemParametersInfoW(
                    SPI_SETDESKWALLPAPER,
                    0,
                    path_w.as_ptr() as *mut _,
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                );
            }
        }
        WallpaperMode::SolidColor => {
            apply_solid_color(&slot.solid_color, dw, None);
        }
        WallpaperMode::Spotlight => {
            apply_spotlight(dw);
        }
    }
}

fn apply_wallpaper_for_mode(mode: ThemeMode, cfg: &Config, slot: &WallpaperSlot) {
    let _com = ComGuard::apartment();
    let dw = create_desktop_wallpaper();
    if !cfg.per_monitor_wallpapers {
        apply_single_wallpaper(slot, dw.as_ref());
        return;
    }
    let Some(wallpaper) = dw else {
        apply_single_wallpaper(slot, None);
        return;
    };
    let monitors = get_monitor_ids_from(&wallpaper);
    if monitors.is_empty() {
        apply_single_wallpaper(slot, Some(&wallpaper));
        return;
    }
    unsafe {
        let _ = wallpaper.SetPosition(wallpaper_position_dw(slot.position));
    }
    apply_wallpaper_position(slot.position);
    let mut applied_any = false;
    for (mon_id, _) in &monitors {
        let entry = cfg
            .monitor_wallpapers
            .iter()
            .find(|m| m.monitor_id == *mon_id);
        let override_path = entry.map(|m| match mode {
            ThemeMode::Light => m.light_path.as_str(),
            ThemeMode::Dark => m.dark_path.as_str(),
        });
        if let Some(p) = override_path {
            if !p.is_empty() && Path::new(p).exists() {
                set_reg_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
                    "BackgroundType",
                    0,
                );
                let id_w = to_wide(mon_id);
                let path_w = to_wide(p);
                unsafe {
                    if wallpaper
                        .SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr()))
                        .is_ok()
                    {
                        applied_any = true;
                        continue;
                    }
                }
            }
        }
        match slot.mode {
            WallpaperMode::Picture => {
                if !slot.path.is_empty() && Path::new(&slot.path).exists() {
                    let id_w = to_wide(mon_id);
                    let path_w = to_wide(&slot.path);
                    unsafe {
                        let _ = wallpaper
                            .SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr()));
                    }
                    applied_any = true;
                }
            }
            WallpaperMode::SolidColor => {
                apply_solid_color(&slot.solid_color, Some(&wallpaper), Some(mon_id));
                applied_any = true;
            }
            WallpaperMode::Spotlight => {
                apply_spotlight(Some(&wallpaper));
                applied_any = true;
            }
        }
    }
    if !applied_any {
        apply_single_wallpaper(slot, Some(&wallpaper));
    }
}

fn apply_theme_file_com(path: &str) -> bool {
    let _com = ComGuard::apartment();
    let unk: IUnknown = match unsafe { CoCreateInstance(&CLSID_THEME_MANAGER, None, CLSCTX_ALL) } {
        Ok(u) => u,
        Err(_) => return false,
    };
    let mut raw_ptr: *mut c_void = null_mut();
    let qi = unsafe { unk.query(&IID_ITHEME_MANAGER, &mut raw_ptr) };
    if qi.is_err() || raw_ptr.is_null() {
        return false;
    }
    let mgr = raw_ptr as *mut IThemeManagerRaw;
    let bstr = BSTR::from(path);
    let hr = unsafe { ((*(*mgr).vtbl).apply_theme)(raw_ptr, bstr.as_ptr()) };
    unsafe {
        ((*(*mgr).vtbl).release)(raw_ptr);
    }
    hr.is_ok()
}

fn apply_theme_file(path: &str) {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return;
    }
    if apply_theme_file_com(trimmed) {
        logger::log(&format!("applied theme file via COM: {}", trimmed));
        return;
    }
    let res = Command::new("rundll32.exe")
        .args(["themecpl.dll,OpenThemeAction", trimmed])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    match res {
        Ok(_) => logger::log(&format!("applied theme file via fallback: {}", trimmed)),
        Err(e) => logger::log(&format!("failed to apply theme file {}: {}", trimmed, e)),
    }
}

fn apply_cursor_scheme(scheme_name: &str) {
    if scheme_name.is_empty() {
        return;
    }
    let Some(raw) = query_reg_sz(r"Control Panel\Cursors\Schemes", scheme_name) else {
        return;
    };
    let paths: Vec<&str> = raw.split(',').collect();
    let cursors_key = r"Control Panel\Cursors";
    set_reg_sz(cursors_key, None, scheme_name);
    set_reg_dword(cursors_key, "Scheme Source", 2);
    for (idx, key_name) in CURSOR_KEYS.iter().enumerate() {
        if let Some(cursor_path) = paths.get(idx) {
            set_reg_sz(cursors_key, Some(key_name), cursor_path.trim());
        }
    }
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), SPIF_SENDCHANGE);
    }
}

fn apply_accent_color(hex: &str) {
    let Some((r, g, b)) = parse_hex_rgb(hex) else {
        return;
    };
    let abgr: u32 = 0xFF00_0000 | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
    set_reg_dword(r"Software\Microsoft\Windows\DWM", "AccentColor", abgr);
    set_reg_dword(r"Software\Microsoft\Windows\DWM", "ColorizationColor", abgr);
    set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentColorMenu",
        abgr,
    );
}

fn any_modifier_down() -> bool {
    let keys = [VK_LWIN, VK_RWIN, VK_CONTROL, VK_SHIFT, VK_MENU];
    keys.iter()
        .any(|&vk| unsafe { (GetAsyncKeyState(vk as i32) as u16) & 0x8000 } != 0)
}

fn key_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn apply_grayscale_filter(active: bool) {
    let key = r"Software\Microsoft\ColorFiltering";
    let desired: u32 = if active { 1 } else { 0 };
    let prev = query_reg_dword(key, "Active").unwrap_or(0);
    let hotkey_enabled = query_reg_dword(key, "HotkeyEnabled").unwrap_or(0) == 1;
    set_reg_dword(key, "FilterType", 0);
    if prev != desired && hotkey_enabled && !conditions::is_remote_session() && !any_modifier_down()
    {
        let inputs = [
            key_input(VK_LWIN, false),
            key_input(VK_CONTROL, false),
            key_input(b'C' as u16, false),
            key_input(b'C' as u16, true),
            key_input(VK_CONTROL, true),
            key_input(VK_LWIN, true),
        ];
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    } else {
        set_reg_dword(key, "Active", desired);
    }
    broadcast_setting_change("ColorFiltering");
}

fn record_script_error(msg: String) {
    logger::log(&format!("script error: {}", msg));
    update_status(|st| {
        st.last_script_errors.push(msg);
        if st.last_script_errors.len() > MAX_RECORDED_SCRIPT_ERRORS {
            let overflow = st.last_script_errors.len() - MAX_RECORDED_SCRIPT_ERRORS;
            st.last_script_errors.drain(0..overflow);
        }
    });
}

fn run_custom_scripts(mode: ThemeMode, cfg: &Config, source: SwitchSource) {
    if !cfg.scripts_enabled {
        return;
    }
    for s in &cfg.scripts {
        if !s.enabled || s.command.trim().is_empty() {
            continue;
        }
        if !s.allowed_sources.is_empty() && !s.allowed_sources.contains(&source) {
            continue;
        }
        let args = match mode {
            ThemeMode::Light => &s.args_light,
            ThemeMode::Dark => &s.args_dark,
        };
        let mut cmd = Command::new(&s.command);
        cmd.args(args).creation_flags(CREATE_NO_WINDOW);
        if !s.working_directory.trim().is_empty() {
            cmd.current_dir(&s.working_directory);
        }
        let name = if s.name.trim().is_empty() {
            s.command.clone()
        } else {
            s.name.clone()
        };
        let timeout_secs = if s.timeout_secs == 0 {
            30
        } else {
            s.timeout_secs
        };
        match cmd.spawn() {
            Ok(mut child) => {
                thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(timeout_secs as u64);
                    loop {
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                if !status.success() {
                                    let code = status
                                        .code()
                                        .map(|c| c.to_string())
                                        .unwrap_or_else(|| String::from("unknown"));
                                    record_script_error(format!(
                                        "{}: exited with code {}",
                                        name, code
                                    ));
                                }
                                break;
                            }
                            Ok(None) => {
                                if Instant::now() >= deadline {
                                    let _ = child.kill();
                                    let _ = child.wait();
                                    record_script_error(format!(
                                        "{}: timed out after {}s",
                                        name, timeout_secs
                                    ));
                                    break;
                                }
                                thread::sleep(Duration::from_millis(100));
                            }
                            Err(e) => {
                                record_script_error(format!("{}: wait error: {}", name, e));
                                break;
                            }
                        }
                    }
                });
            }
            Err(e) => {
                record_script_error(format!("{}: spawn failed: {}", name, e));
            }
        }
    }
}

fn resolve_area_val(behavior: AreaBehavior, mode: ThemeMode) -> Option<u32> {
    match behavior {
        AreaBehavior::Adapt => Some(if mode == ThemeMode::Light { 1 } else { 0 }),
        AreaBehavior::AlwaysLight => Some(1),
        AreaBehavior::AlwaysDark => Some(0),
        AreaBehavior::Disabled => None,
    }
}

pub fn apply_taskbar_accent(mode: ThemeMode, cfg: &Config) {
    if !cfg.accent_taskbar {
        return;
    }
    let on = if cfg.accent_taskbar_dark_only {
        mode == ThemeMode::Dark
    } else {
        mode == ThemeMode::Light
    };
    set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "ColorPrevalence",
        if on { 1 } else { 0 },
    );
    broadcast_theme_change();
}

pub fn apply_mode(mode: ThemeMode, cfg: &Config, source: SwitchSource) -> bool {
    if cfg.use_theme_files {
        let theme_path = match mode {
            ThemeMode::Light => &cfg.light_theme_path,
            ThemeMode::Dark => &cfg.dark_theme_path,
        };
        apply_theme_file(theme_path);
    }
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let mut changed_theme = false;
    let mut defer_taskbar = false;
    if let Some(v) = resolve_area_val(cfg.apps_mode, mode) {
        set_reg_dword(personalize, "AppsUseLightTheme", v);
        changed_theme = true;
    }
    if let Some(v) = resolve_area_val(cfg.windows_mode, mode) {
        set_reg_dword(personalize, "SystemUsesLightTheme", v);
        changed_theme = true;
    }
    if cfg.accent_titlebar {
        let on = if cfg.accent_titlebar_dark_only {
            mode == ThemeMode::Dark
        } else {
            mode == ThemeMode::Light
        };
        set_reg_dword(
            r"Software\Microsoft\Windows\DWM",
            "ColorPrevalence",
            if on { 1 } else { 0 },
        );
        changed_theme = true;
    }
    if cfg.accent_taskbar {
        if cfg.taskbar_switch_delay_ms > 0 {
            defer_taskbar = true;
        } else {
            let on = if cfg.accent_taskbar_dark_only {
                mode == ThemeMode::Dark
            } else {
                mode == ThemeMode::Light
            };
            set_reg_dword(personalize, "ColorPrevalence", if on { 1 } else { 0 });
            changed_theme = true;
        }
    }
    if cfg.switch_touch_keyboard {
        set_reg_dword(
            r"Software\Microsoft\TabletTip\1.7",
            "Theme",
            if mode == ThemeMode::Light { 1 } else { 0 },
        );
        changed_theme = true;
    }
    let auto_accent = match mode {
        ThemeMode::Light => cfg.light_auto_accent,
        ThemeMode::Dark => cfg.dark_auto_accent,
    };
    if cfg.switch_accent_color {
        set_reg_dword(
            r"Software\Microsoft\Windows\DWM",
            "AutoColorization",
            if auto_accent { 1 } else { 0 },
        );
        if !auto_accent {
            let hex = match mode {
                ThemeMode::Light => &cfg.light_accent_hex,
                ThemeMode::Dark => &cfg.dark_accent_hex,
            };
            apply_accent_color(hex);
        }
        changed_theme = true;
    } else if auto_accent {
        set_reg_dword(r"Software\Microsoft\Windows\DWM", "AutoColorization", 1);
        changed_theme = true;
    }
    if cfg.switch_lockscreen {
        set_reg_dword(
            personalize,
            "LockScreenUseLightTheme",
            if mode == ThemeMode::Light { 1 } else { 0 },
        );
        let slot = match mode {
            ThemeMode::Light => &cfg.light_wallpaper_slot,
            ThemeMode::Dark => &cfg.dark_wallpaper_slot,
        };
        if slot.mode == WallpaperMode::Picture
            && !slot.path.is_empty()
            && Path::new(&slot.path).exists()
        {
            set_reg_sz(personalize, Some("LockScreenImage"), &slot.path);
        }
        changed_theme = true;
    }
    if cfg.dark_color_filter {
        apply_grayscale_filter(mode == ThemeMode::Dark);
    }
    if changed_theme {
        broadcast_theme_change();
    }
    if cfg.switch_wallpaper {
        let slot = match mode {
            ThemeMode::Light => &cfg.light_wallpaper_slot,
            ThemeMode::Dark => &cfg.dark_wallpaper_slot,
        };
        apply_wallpaper_for_mode(mode, cfg, slot);
    }
    if cfg.switch_cursors {
        let scheme = match mode {
            ThemeMode::Light => &cfg.light_cursor_scheme,
            ThemeMode::Dark => &cfg.dark_cursor_scheme,
        };
        apply_cursor_scheme(scheme);
    }
    let now = conditions::now_unix_secs();
    update_status(|st| {
        st.last_switch_epoch = now;
        st.last_switch_source = String::from(source.as_str());
    });
    logger::log(&format!(
        "applied {} mode (source: {})",
        mode.as_str(),
        source.as_str()
    ));
    run_custom_scripts(mode, cfg, source);
    defer_taskbar
}

pub fn refresh_geolocation_if_needed(cfg: &Config) {
    if !cfg.schedule_enabled || cfg.schedule_mode != ScheduleMode::LocationService {
        return;
    }
    let now = conditions::now_unix_secs();
    let last = LAST_GEO_FETCH_EPOCH.load(Ordering::Relaxed);
    if last > 0 && now.saturating_sub(last) < GEO_REFRESH_INTERVAL_SECS {
        return;
    }
    if GEO_FETCH_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    thread::spawn(move || {
        struct FlightGuard;
        impl Drop for FlightGuard {
            fn drop(&mut self) {
                GEO_FETCH_IN_FLIGHT.store(false, Ordering::SeqCst);
            }
        }
        let _flight = FlightGuard;
        let _com = ComGuard::multithreaded();
        let fetched = (|| -> Option<(f64, f64)> {
            let access = Geolocator::RequestAccessAsync().ok()?.join().ok()?;
            if access != GeolocationAccessStatus::Allowed {
                logger::log("geolocation permission denied; using fallback coordinates");
                return None;
            }
            let geolocator = Geolocator::new().ok()?;
            let max_age = windows::Foundation::TimeSpan {
                duration: 10 * 60 * 10_000_000,
            };
            let timeout = windows::Foundation::TimeSpan {
                duration: 15 * 10_000_000,
            };
            let pos = geolocator
                .GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout)
                .ok()?
                .join()
                .ok()?;
            let coord = pos.Coordinate().ok()?.Point().ok()?.Position().ok()?;
            Some((coord.Latitude, coord.Longitude))
        })();
        LAST_GEO_FETCH_EPOCH.store(conditions::now_unix_secs(), Ordering::Relaxed);
        if let Some((lat, lon)) = fetched {
            if let Ok(mut guard) = CACHED_GEO_COORDS.lock() {
                *guard = Some((lat, lon));
            }
            logger::log(&format!(
                "geolocation updated: lat={:.4} lon={:.4}",
                lat, lon
            ));
        }
    });
}

fn cached_or_configured_coords(cfg: &Config) -> (f64, f64) {
    if cfg.schedule_mode == ScheduleMode::LocationService {
        if let Ok(guard) = CACHED_GEO_COORDS.lock() {
            if let Some(coords) = *guard {
                return coords;
            }
        }
    }
    (cfg.latitude, cfg.longitude)
}

pub fn read_als_lux() -> Option<f32> {
    let _com = ComGuard::apartment();
    let sensor = LightSensor::GetDefault().ok()?;
    let reading = sensor.GetCurrentReading().ok()?;
    reading.IlluminanceInLux().ok()
}

pub fn read_als_mode(cfg: &Config) -> Option<ThemeMode> {
    let lux = read_als_lux()?;
    if lux < cfg.als_lux_threshold as f32 {
        Some(ThemeMode::Dark)
    } else {
        Some(ThemeMode::Light)
    }
}

pub fn read_night_light_mode() -> Option<ThemeMode> {
    let data = query_reg_binary(NIGHT_LIGHT_KEY, "Data")?;
    if data.len() > 18 {
        match data[18] {
            0x15 => Some(ThemeMode::Dark),
            0x13 => Some(ThemeMode::Light),
            _ => None,
        }
    } else {
        None
    }
}

fn local_time_struct() -> SYSTEMTIME {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    st
}

fn now_seconds_of_day() -> u32 {
    let st = local_time_struct();
    (st.wHour as u32) * 3600 + (st.wMinute as u32) * 60 + (st.wSecond as u32)
}

fn solar_times_seconds(lat: f64, lon: f64) -> (u32, u32) {
    let st = local_time_struct();
    let day_of_year = ((st.wMonth as f64 - 1.0) * 30.44 + st.wDay as f64).clamp(1.0, 365.0);
    let decl = (-23.44_f64).to_radians()
        * ((2.0 * std::f64::consts::PI / 365.0) * (day_of_year + 10.0)).cos();
    let lat_r = lat.to_radians();
    let cos_ha = ((-0.833_f64).to_radians().sin() - lat_r.sin() * decl.sin())
        / (lat_r.cos() * decl.cos());
    let ha_hours = cos_ha.clamp(-1.0, 1.0).acos().to_degrees() / 15.0;
    let tz_offset_hours = (lon / 15.0).round();
    let solar_noon = 12.0 + (tz_offset_hours * 15.0 - lon) / 15.0;
    let rise_h = (solar_noon - ha_hours).clamp(0.0, 23.98);
    let set_h = (solar_noon + ha_hours).clamp(0.0, 23.98);
    ((rise_h * 3600.0) as u32, (set_h * 3600.0) as u32)
}

fn active_schedule_seconds(cfg: &Config) -> (u32, u32) {
    match cfg.schedule_mode {
        ScheduleMode::Coordinates | ScheduleMode::LocationService => {
            let (lat, lon) = cached_or_configured_coords(cfg);
            let (rise, set) = solar_times_seconds(lat, lon);
            let light_s =
                (rise as i64 + cfg.sunrise_offset_min as i64 * 60).rem_euclid(86_400) as u32;
            let dark_s =
                (set as i64 + cfg.sunset_offset_min as i64 * 60).rem_euclid(86_400) as u32;
            (light_s, dark_s)
        }
        _ => (
            (cfg.light_hour as u32) * 3600 + (cfg.light_minute as u32) * 60,
            (cfg.dark_hour as u32) * 3600 + (cfg.dark_minute as u32) * 60,
        ),
    }
}

pub fn scheduled_mode(cfg: &Config) -> ThemeMode {
    if cfg.schedule_mode == ScheduleMode::NightLight {
        if let Some(m) = read_night_light_mode() {
            return m;
        }
    }
    if cfg.schedule_mode == ScheduleMode::AmbientSensor {
        if let Some(m) = read_als_mode(cfg) {
            return m;
        }
    }
    let now = now_seconds_of_day();
    let (light_s, dark_s) = active_schedule_seconds(cfg);
    if light_s <= dark_s {
        if now >= light_s && now < dark_s {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    } else if now >= dark_s && now < light_s {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

pub fn ms_until_next_transition(cfg: &Config) -> u32 {
    let now = now_seconds_of_day();
    let (light_s, dark_s) = active_schedule_seconds(cfg);
    let day = 86_400u32;
    let d_light = if light_s > now {
        light_s - now
    } else {
        day - now + light_s
    };
    let d_dark = if dark_s > now {
        dark_s - now
    } else {
        day - now + dark_s
    };
    let secs = d_light.min(d_dark).max(1);
    secs.saturating_mul(1000).saturating_add(500)
}
