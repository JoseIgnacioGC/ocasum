use crate::config::{
    to_wide, AreaBehavior, Config, ScheduleMode, ThemeMode, WallpaperMode, WallpaperPosition,
    WallpaperSlot,
};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Graphics::Gdi::COLOR_DESKTOP;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_SZ, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETCURSORS,
    SPI_SETDESKWALLPAPER, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

pub fn current_mode() -> ThemeMode {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide("AppsUseLightTheme");
    let mut hkey = null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status != 0 {
        return ThemeMode::Dark;
    }
    let mut val: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut reg_type: u32 = 0;
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            null_mut(),
            &mut reg_type,
            &mut val as *mut u32 as *mut u8,
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q == 0 && val == 1 {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

fn set_reg_dword(subkey: &str, name: &str, val: u32) {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    } == 0
    {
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
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    } == 0
    {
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

fn broadcast_theme_change() {
    let param = to_wide("ImmersiveColorSet");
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

fn apply_wallpaper_slot(slot: &WallpaperSlot) {
    match slot.mode {
        WallpaperMode::Picture => {
            if slot.path.is_empty() || !Path::new(&slot.path).exists() {
                return;
            }
            apply_wallpaper_position(slot.position);
            let path_w = to_wide(&slot.path);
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
            let empty_w = to_wide("");
            unsafe {
                SystemParametersInfoW(
                    SPI_SETDESKWALLPAPER,
                    0,
                    empty_w.as_ptr() as *mut _,
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                );
            }
            if let Some((r, g, b)) = parse_hex_rgb(&slot.solid_color) {
                set_reg_sz(
                    r"Control Panel\Colors",
                    Some("Background"),
                    &format!("{} {} {}", r, g, b),
                );
                let colorref: u32 = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
                let idx = COLOR_DESKTOP as i32;
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::SetSysColors(1, &idx, &colorref);
                }
            }
        }
        WallpaperMode::Spotlight => {}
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

fn run_custom_scripts(mode: ThemeMode, cfg: &Config) {
    if !cfg.scripts_enabled {
        return;
    }
    for s in &cfg.scripts {
        if !s.enabled || s.command.trim().is_empty() {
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
        let _ = cmd.spawn();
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

pub fn apply_mode(mode: ThemeMode, cfg: &Config) {
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let mut changed_theme = false;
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
        set_reg_dword(r"Software\Microsoft\Windows\DWM", "ColorPrevalence", if on { 1 } else { 0 });
        changed_theme = true;
    }
    if cfg.accent_taskbar {
        let on = if cfg.accent_taskbar_dark_only {
            mode == ThemeMode::Dark
        } else {
            mode == ThemeMode::Light
        };
        set_reg_dword(personalize, "ColorPrevalence", if on { 1 } else { 0 });
        changed_theme = true;
    }
    if cfg.switch_accent_color {
        let hex = match mode {
            ThemeMode::Light => &cfg.light_accent_hex,
            ThemeMode::Dark => &cfg.dark_accent_hex,
        };
        apply_accent_color(hex);
        changed_theme = true;
    }
    if cfg.dark_color_filter {
        set_reg_dword(
            r"Software\Microsoft\ColorFiltering",
            "Active",
            if mode == ThemeMode::Dark { 1 } else { 0 },
        );
    }
    if changed_theme {
        broadcast_theme_change();
    }
    if cfg.switch_wallpaper {
        let slot = match mode {
            ThemeMode::Light => &cfg.light_wallpaper_slot,
            ThemeMode::Dark => &cfg.dark_wallpaper_slot,
        };
        apply_wallpaper_slot(slot);
    }
    if cfg.switch_cursors {
        let scheme = match mode {
            ThemeMode::Light => &cfg.light_cursor_scheme,
            ThemeMode::Dark => &cfg.dark_cursor_scheme,
        };
        apply_cursor_scheme(scheme);
    }
    run_custom_scripts(mode, cfg);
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
    let decl = (-23.44_f64).to_radians() * ((2.0 * std::f64::consts::PI / 365.0) * (day_of_year + 10.0)).cos();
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
            let (rise, set) = solar_times_seconds(cfg.latitude, cfg.longitude);
            let light_s = (rise as i64 + cfg.sunrise_offset_min as i64 * 60).rem_euclid(86_400) as u32;
            let dark_s = (set as i64 + cfg.sunset_offset_min as i64 * 60).rem_euclid(86_400) as u32;
            (light_s, dark_s)
        }
        _ => (
            (cfg.light_hour as u32) * 3600 + (cfg.light_minute as u32) * 60,
            (cfg.dark_hour as u32) * 3600 + (cfg.dark_minute as u32) * 60,
        ),
    }
}

pub fn scheduled_mode(cfg: &Config) -> ThemeMode {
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
