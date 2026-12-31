use anyhow::{Context, Result};
use ocasum_core::config::{
    config_path, crashes_dir, load_config, load_daemon_status, save_config,
};
use ocasum_core::control::{ControlOp, daemon_pipe_name, send_request, ui_pipe_name};
use ocasum_core::win32::{
    broadcast_setting_change, list_cursor_schemes, query_reg_binary, query_reg_dword,
    query_reg_sz, set_reg_binary, set_reg_dword, set_reg_sz, to_wide,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETDESKWALLPAPER, SPI_SETCURSORS, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE,
    SPIF_UPDATEINIFILE, SystemParametersInfoW,
};

const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const DWM_KEY: &str = r"Software\Microsoft\Windows\DWM";
const EXPLORER_ACCENT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const EXPLORER_WALLPAPERS_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";
const DESKTOP_KEY: &str = r"Control Panel\Desktop";
const COLORS_KEY: &str = r"Control Panel\Colors";
const TABLETTIP_KEY: &str = r"Software\Microsoft\TabletTip\1.7";
const COLOR_FILTER_KEY: &str = r"Software\Microsoft\ColorFiltering";
const CURSORS_KEY: &str = r"Control Panel\Cursors";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsThemeSnapshot {
    pub apps_use_light_theme: Option<u32>,
    pub system_uses_light_theme: Option<u32>,
    pub color_prevalence_personalize: Option<u32>,
    pub dwm_color_prevalence: Option<u32>,
    pub dwm_accent_color: Option<u32>,
    pub dwm_colorization_color: Option<u32>,
    #[serde(default)]
    pub dwm_colorization_afterglow: Option<u32>,
    pub dwm_auto_colorization: Option<u32>,
    pub accent_color_menu: Option<u32>,
    #[serde(default)]
    pub start_color_menu: Option<u32>,
    #[serde(default)]
    pub accent_palette: Option<Vec<u8>>,
    pub lockscreen_use_light: Option<u32>,
    #[serde(default)]
    pub lockscreen_image: Option<String>,
    #[serde(default)]
    pub touch_keyboard_theme: Option<u32>,
    #[serde(default)]
    pub color_filter_active: Option<u32>,
    #[serde(default)]
    pub color_filter_type: Option<u32>,
    #[serde(default)]
    pub background_type: Option<u32>,
    #[serde(default)]
    pub wallpaper_style: Option<String>,
    #[serde(default)]
    pub tile_wallpaper: Option<String>,
    #[serde(default)]
    pub desktop_background_rgb: Option<String>,
    pub wallpaper_path: String,
    pub cursor_scheme: Option<String>,
    #[serde(default)]
    pub cursor_scheme_source: Option<u32>,
    #[serde(default)]
    pub cursor_entries: Vec<(String, Option<String>)>,
    pub autostart_run_entry: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullBackup {
    pub config_toml: Option<String>,
    pub os_state: OsThemeSnapshot,
}

fn read_desktop_wallpaper() -> String {
    let mut buf = [0u16; 512];
    // SAFETY: buf is valid writable memory of 512 UTF-16 code units.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            0,
        )
    };
    if ok == 0 {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn set_desktop_wallpaper(path: &str) {
    let wide = to_wide(path);
    // SAFETY: wide is NUL-terminated UTF-16 string alive for the duration of the call.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            wide.as_ptr() as *mut std::ffi::c_void,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        );
    }
}

pub fn read_os_state() -> OsThemeSnapshot {
    let cursor_entries = CURSOR_KEYS
        .iter()
        .map(|k| (String::from(*k), query_reg_sz(CURSORS_KEY, k)))
        .collect();
    OsThemeSnapshot {
        apps_use_light_theme: query_reg_dword(PERSONALIZE_KEY, "AppsUseLightTheme"),
        system_uses_light_theme: query_reg_dword(PERSONALIZE_KEY, "SystemUsesLightTheme"),
        color_prevalence_personalize: query_reg_dword(PERSONALIZE_KEY, "ColorPrevalence"),
        dwm_color_prevalence: query_reg_dword(DWM_KEY, "ColorPrevalence"),
        dwm_accent_color: query_reg_dword(DWM_KEY, "AccentColor"),
        dwm_colorization_color: query_reg_dword(DWM_KEY, "ColorizationColor"),
        dwm_colorization_afterglow: query_reg_dword(DWM_KEY, "ColorizationAfterglow"),
        dwm_auto_colorization: query_reg_dword(DWM_KEY, "AutoColorization"),
        accent_color_menu: query_reg_dword(EXPLORER_ACCENT_KEY, "AccentColorMenu"),
        start_color_menu: query_reg_dword(EXPLORER_ACCENT_KEY, "StartColorMenu"),
        accent_palette: query_reg_binary(EXPLORER_ACCENT_KEY, "AccentPalette"),
        lockscreen_use_light: query_reg_dword(PERSONALIZE_KEY, "LockScreenUseLightTheme"),
        lockscreen_image: query_reg_sz(PERSONALIZE_KEY, "LockScreenImage"),
        touch_keyboard_theme: query_reg_dword(TABLETTIP_KEY, "Theme"),
        color_filter_active: query_reg_dword(COLOR_FILTER_KEY, "Active"),
        color_filter_type: query_reg_dword(COLOR_FILTER_KEY, "FilterType"),
        background_type: query_reg_dword(EXPLORER_WALLPAPERS_KEY, "BackgroundType"),
        wallpaper_style: query_reg_sz(DESKTOP_KEY, "WallpaperStyle"),
        tile_wallpaper: query_reg_sz(DESKTOP_KEY, "TileWallpaper"),
        desktop_background_rgb: query_reg_sz(COLORS_KEY, "Background"),
        wallpaper_path: read_desktop_wallpaper(),
        cursor_scheme: query_reg_sz(CURSORS_KEY, ""),
        cursor_scheme_source: query_reg_dword(CURSORS_KEY, "Scheme Source"),
        cursor_entries,
        autostart_run_entry: query_reg_sz(RUN_KEY, "OcasumDaemon"),
    }
}

pub fn backup_to_file(path: &Path) -> Result<Value> {
    let cfg_path = config_path();
    let config_toml = if cfg_path.exists() {
        Some(fs::read_to_string(&cfg_path).context("failed to read config.toml")?)
    } else {
        None
    };
    let backup = FullBackup {
        config_toml,
        os_state: read_os_state(),
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(&backup)?)?;
    Ok(json!({ "backup_path": path, "has_config": backup.config_toml.is_some() }))
}

pub fn restore_from_file(path: &Path) -> Result<Value> {
    let raw = fs::read_to_string(path).context("failed to read backup file")?;
    let backup: FullBackup = serde_json::from_str(&raw).context("failed to parse backup JSON")?;
    if let Some(text) = backup.config_toml {
        let cfg_p = config_path();
        if let Some(parent) = cfg_p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&cfg_p, text)?;
    }
    let os = backup.os_state;
    if let Some(v) = os.apps_use_light_theme {
        let _ = set_reg_dword(PERSONALIZE_KEY, "AppsUseLightTheme", v);
    }
    if let Some(v) = os.system_uses_light_theme {
        let _ = set_reg_dword(PERSONALIZE_KEY, "SystemUsesLightTheme", v);
    }
    if let Some(v) = os.color_prevalence_personalize {
        let _ = set_reg_dword(PERSONALIZE_KEY, "ColorPrevalence", v);
    }
    if let Some(v) = os.dwm_color_prevalence {
        let _ = set_reg_dword(DWM_KEY, "ColorPrevalence", v);
    }
    if let Some(v) = os.dwm_accent_color {
        let _ = set_reg_dword(DWM_KEY, "AccentColor", v);
    }
    if let Some(v) = os.dwm_colorization_color {
        let _ = set_reg_dword(DWM_KEY, "ColorizationColor", v);
    }
    if let Some(v) = os.dwm_colorization_afterglow {
        let _ = set_reg_dword(DWM_KEY, "ColorizationAfterglow", v);
    }
    if let Some(v) = os.dwm_auto_colorization {
        let _ = set_reg_dword(DWM_KEY, "AutoColorization", v);
    }
    if let Some(v) = os.accent_color_menu {
        let _ = set_reg_dword(EXPLORER_ACCENT_KEY, "AccentColorMenu", v);
    }
    if let Some(v) = os.start_color_menu {
        let _ = set_reg_dword(EXPLORER_ACCENT_KEY, "StartColorMenu", v);
    }
    if let Some(pal) = os.accent_palette.as_deref() {
        let _ = set_reg_binary(EXPLORER_ACCENT_KEY, "AccentPalette", pal);
    }
    if let Some(v) = os.lockscreen_use_light {
        let _ = set_reg_dword(PERSONALIZE_KEY, "LockScreenUseLightTheme", v);
    }
    if let Some(img) = os.lockscreen_image.as_deref() {
        let _ = set_reg_sz(PERSONALIZE_KEY, Some("LockScreenImage"), img);
    }
    if let Some(v) = os.touch_keyboard_theme {
        let _ = set_reg_dword(TABLETTIP_KEY, "Theme", v);
    }
    if let Some(v) = os.color_filter_type {
        let _ = set_reg_dword(COLOR_FILTER_KEY, "FilterType", v);
    }
    if let Some(v) = os.color_filter_active {
        let _ = set_reg_dword(COLOR_FILTER_KEY, "Active", v);
        broadcast_setting_change("ColorFiltering");
    } else {
        let _ = set_reg_dword(COLOR_FILTER_KEY, "Active", 0);
        broadcast_setting_change("ColorFiltering");
    }
    if let Some(v) = os.background_type {
        let _ = set_reg_dword(EXPLORER_WALLPAPERS_KEY, "BackgroundType", v);
    }
    if let Some(style) = os.wallpaper_style.as_deref() {
        let _ = set_reg_sz(DESKTOP_KEY, Some("WallpaperStyle"), style);
    }
    if let Some(tile) = os.tile_wallpaper.as_deref() {
        let _ = set_reg_sz(DESKTOP_KEY, Some("TileWallpaper"), tile);
    }
    if let Some(bg) = os.desktop_background_rgb.as_deref() {
        let _ = set_reg_sz(COLORS_KEY, Some("Background"), bg);
    }
    if !os.wallpaper_path.is_empty() {
        set_desktop_wallpaper(&os.wallpaper_path);
    }
    if let Some(scheme) = os.cursor_scheme.as_deref()
        && !scheme.is_empty()
        && list_cursor_schemes().iter().any(|s| s == scheme)
    {
        let _ = set_reg_sz(CURSORS_KEY, Some(""), scheme);
    }
    if let Some(src) = os.cursor_scheme_source {
        let _ = set_reg_dword(CURSORS_KEY, "Scheme Source", src);
    }
    for (k, val) in &os.cursor_entries {
        if let Some(v) = val.as_deref() {
            let _ = set_reg_sz(CURSORS_KEY, Some(k), v);
        }
    }
    // SAFETY: SPI_SETCURSORS with null pvParam reloads cursor scheme from HKCU\Control Panel\Cursors.
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, std::ptr::null_mut(), SPIF_SENDCHANGE);
    }
    if let Some(run_val) = os.autostart_run_entry.as_deref() {
        let _ = set_reg_sz(RUN_KEY, Some("OcasumDaemon"), run_val);
    }
    broadcast_setting_change("ImmersiveColorSet");
    let _ = send_request(
        &daemon_pipe_name(),
        ControlOp::Action {
            name: String::from("reload"),
            minutes: None,
        },
    );
    let _ = send_request(
        &ui_pipe_name(),
        ControlOp::Action {
            name: String::from("reload"),
            minutes: None,
        },
    );
    let _ = save_config(&load_config());
    Ok(json!({ "restored": true, "from": path }))
}

fn json_diffs(left: &Value, right: &Value, prefix: &str, out: &mut Vec<Value>) {
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, lv) in a {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                match b.get(k) {
                    Some(rv) => json_diffs(lv, rv, &path, out),
                    None => out.push(json!({ "field": path, "left": lv, "right": Value::Null })),
                }
            }
            for (k, rv) in b {
                if !a.contains_key(k) {
                    let path = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    out.push(json!({ "field": path, "left": Value::Null, "right": rv }));
                }
            }
        }
        _ if left != right => {
            out.push(json!({ "field": prefix, "left": left, "right": right }));
        }
        _ => {}
    }
}

pub fn build_four_way_diff() -> Value {
    let disk_cfg = serde_json::to_value(load_config()).unwrap_or(Value::Null);
    let daemon_snap = send_request(&daemon_pipe_name(), ControlOp::DevSnapshot).ok();
    let ui_snap = send_request(&ui_pipe_name(), ControlOp::DevSnapshot).ok();
    let os_state = read_os_state();

    let daemon_cfg = daemon_snap
        .as_ref()
        .and_then(|r| r.data.as_ref())
        .and_then(|d| d.get("cfg"))
        .cloned();
    let ui_cfg = ui_snap
        .as_ref()
        .and_then(|r| r.data.as_ref())
        .and_then(|d| d.get("cfg"))
        .cloned();

    let mut diff_daemon_disk = Vec::new();
    if let Some(dc) = daemon_cfg.as_ref() {
        json_diffs(dc, &disk_cfg, "", &mut diff_daemon_disk);
    }
    let mut diff_ui_disk = Vec::new();
    if let Some(uc) = ui_cfg.as_ref() {
        json_diffs(uc, &disk_cfg, "", &mut diff_ui_disk);
    }
    let mut diff_ui_daemon = Vec::new();
    if let (Some(uc), Some(dc)) = (ui_cfg.as_ref(), daemon_cfg.as_ref()) {
        json_diffs(uc, dc, "", &mut diff_ui_daemon);
    }

    let os_is_light = os_state.apps_use_light_theme == Some(1);
    let ui_mode = ui_snap
        .as_ref()
        .and_then(|r| r.data.as_ref())
        .and_then(|d| d.get("mode"))
        .and_then(Value::as_str);
    let daemon_mode = daemon_snap
        .as_ref()
        .and_then(|r| r.data.as_ref())
        .and_then(|d| d.get("current_mode"))
        .and_then(Value::as_str);
    let expected_os_mode = if os_is_light { "light" } else { "dark" };
    let mode_synced = ui_mode.is_none_or(|m| m == expected_os_mode)
        && daemon_mode.is_none_or(|m| m == expected_os_mode);

    let crash_files: Vec<String> = fs::read_dir(crashes_dir())
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    let st = load_daemon_status(env!("CARGO_PKG_VERSION"));
    json!({
        "daemon_reachable": daemon_snap.is_some(),
        "ui_reachable": ui_snap.is_some(),
        "daemon_pid": daemon_snap.as_ref().and_then(|r| r.data.as_ref()).and_then(|d| d.get("pid")).cloned(),
        "ui_pid": ui_snap.as_ref().and_then(|r| r.data.as_ref()).and_then(|d| d.get("pid")).cloned(),
        "os_mode": expected_os_mode,
        "daemon_mode": daemon_mode,
        "ui_mode": ui_mode,
        "mode_synced": mode_synced,
        "diff_daemon_vs_disk": diff_daemon_disk,
        "diff_ui_vs_disk": diff_ui_disk,
        "diff_ui_vs_daemon": diff_ui_daemon,
        "os_state": os_state,
        "daemon_status": st,
        "crash_files": crash_files
    })
}
