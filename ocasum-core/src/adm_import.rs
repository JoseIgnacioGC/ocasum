use crate::config::{
    AreaBehavior, Config, CustomScript, HotkeyBinding, MonitorWallpaper, ScheduleMode,
    SwitchSource, WallpaperMode, WallpaperPosition, parse_hex_rgb,
};
use crate::error::{CoreResult, OcasumError};
use crate::win32::{delete_reg_value, extract_exe_icon_bmp, has_hkcu_run_entry};
use serde_yaml_ng::Value;
use std::env;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct AdmDetection {
    pub config_dir: Option<PathBuf>,
    pub config_file: Option<PathBuf>,
    pub scripts_file: Option<PathBuf>,
    pub location_file: Option<PathBuf>,
    pub app_exe: Option<PathBuf>,
    pub icon_preview_bmp: Option<PathBuf>,
    pub adm_task_active: bool,
    pub adm_autostart_active: bool,
}

impl AdmDetection {
    pub fn is_detected(&self) -> bool {
        self.config_file.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct AdmImportSelection {
    pub schedule_and_location: bool,
    pub system_areas: bool,
    pub wallpapers_and_cursors: bool,
    pub accent_colors: bool,
    pub conditions: bool,
    pub hotkeys: bool,
    pub scripts: bool,
    pub disable_adm_autostart: bool,
}

impl Default for AdmImportSelection {
    fn default() -> Self {
        Self {
            schedule_and_location: true,
            system_areas: true,
            wallpapers_and_cursors: true,
            accent_colors: true,
            conditions: true,
            hotkeys: true,
            scripts: true,
            disable_adm_autostart: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AdmImportSummary {
    pub has_schedule: bool,
    pub has_system_areas: bool,
    pub has_wallpapers_or_cursors: bool,
    pub has_accent_colors: bool,
    pub has_conditions: bool,
    pub hotkey_count: usize,
    pub script_count: usize,
    pub warnings: Vec<String>,
}

fn find_adm_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push(
            local
                .join("Programs")
                .join("AutoDarkMode")
                .join("adm-app")
                .join("ui")
                .join("AutoDarkModeApp.exe"),
        );
        candidates.push(
            local
                .join("Programs")
                .join("AutoDarkMode")
                .join("AutoDarkModeApp.exe"),
        );
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = env::var_os(var).map(PathBuf::from) {
            candidates.push(
                pf.join("AutoDarkMode")
                    .join("adm-app")
                    .join("ui")
                    .join("AutoDarkModeApp.exe"),
            );
            candidates.push(pf.join("AutoDarkMode").join("AutoDarkModeApp.exe"));
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

fn adm_logon_task_exists() -> bool {
    let user = env::var("USERNAME").unwrap_or_default();
    if user.trim().is_empty() {
        return false;
    }
    let tn = format!(r"\ADM_{user}\ADM Logon");
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", &tn])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn detect_adm_installation(icon_cache_dir: &Path) -> AdmDetection {
    let mut dir_candidates = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA").map(PathBuf::from) {
        dir_candidates.push(appdata.join("AutoDarkMode"));
    }
    let app_exe = find_adm_exe();
    if let Some(ref exe) = app_exe
        && let Some(p) = exe.parent().and_then(|d| d.parent()) {
            dir_candidates.push(p.join("config"));
            dir_candidates.push(p.to_path_buf());
        }

    let mut chosen_dir = None;
    let mut config_file = None;
    for dir in dir_candidates {
        let cfg = dir.join("config.yaml");
        if cfg.exists() {
            chosen_dir = Some(dir);
            config_file = Some(cfg);
            break;
        }
        let backup = dir.join("config_backup.yaml");
        if backup.exists() {
            chosen_dir = Some(dir);
            config_file = Some(backup);
            break;
        }
    }

    let scripts_file = chosen_dir
        .as_ref()
        .map(|d| d.join("scripts.yaml"))
        .filter(|p| p.exists());
    let location_file = chosen_dir
        .as_ref()
        .map(|d| d.join("location_data.yaml"))
        .filter(|p| p.exists());

    let icon_preview_bmp = if let Some(ref exe) = app_exe {
        let dst = icon_cache_dir.join("adm_icon_preview.bmp");
        if extract_exe_icon_bmp(exe, &dst).unwrap_or(false) && dst.exists() {
            Some(dst)
        } else {
            None
        }
    } else {
        None
    };

    let adm_autostart_active =
        has_hkcu_run_entry("AutoDarkMode") || has_hkcu_run_entry("Auto Dark Mode");
    let adm_task_active = adm_logon_task_exists();

    AdmDetection {
        config_dir: chosen_dir,
        config_file,
        scripts_file,
        location_file,
        app_exe,
        icon_preview_bmp,
        adm_task_active,
        adm_autostart_active,
    }
}

fn map_get<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let mapping = val.as_mapping()?;
    for &wanted in keys {
        if let Some(v) = mapping.get(Value::String(wanted.to_string())) {
            return Some(v);
        }
    }
    let lowered_targets: Vec<String> = keys.iter().map(|k| k.to_ascii_lowercase()).collect();
    for (k, v) in mapping {
        if let Some(ks) = k.as_str()
            && lowered_targets.contains(&ks.to_ascii_lowercase()) {
                return Some(v);
            }
    }
    None
}

fn val_bool(val: &Value, keys: &[&str]) -> Option<bool> {
    map_get(val, keys).and_then(|v| v.as_bool())
}

fn val_i64(val: &Value, keys: &[&str]) -> Option<i64> {
    let item = map_get(val, keys)?;
    if let Some(n) = item.as_i64() {
        Some(n)
    } else if let Some(f) = item.as_f64() {
        Some(f.round() as i64)
    } else {
        item.as_str()?.trim().parse::<i64>().ok()
    }
}

fn val_f64(val: &Value, keys: &[&str]) -> Option<f64> {
    let item = map_get(val, keys)?;
    if let Some(f) = item.as_f64() {
        Some(f)
    } else if let Some(n) = item.as_i64() {
        Some(n as f64)
    } else {
        item.as_str()?.trim().parse::<f64>().ok()
    }
}

fn val_str(val: &Value, keys: &[&str]) -> Option<String> {
    map_get(val, keys)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn val_str_vec(val: &Value, keys: &[&str]) -> Vec<String> {
    let Some(seq) = map_get(val, keys).and_then(|v| v.as_sequence()) else {
        return Vec::new();
    };
    seq.iter()
        .filter_map(|item| item.as_str().map(|s| s.to_string()))
        .collect()
}

fn parse_adm_time_hm(raw: &str) -> Option<(u8, u8)> {
    let trimmed = raw.trim();
    let time_part = if let Some(idx) = trimmed.find('T') {
        &trimmed[idx + 1..]
    } else if let Some(idx) = trimmed.find(' ') {
        &trimmed[idx + 1..]
    } else {
        trimmed
    };
    let mut parts = time_part.split(':');
    let h = parts.next()?.trim().parse::<u8>().ok()?;
    let m = parts.next()?.trim().chars().take(2).collect::<String>().parse::<u8>().ok()?;
    Some((h.min(23), m.min(59)))
}

fn parse_adm_area_mode(v: &Value) -> AreaBehavior {
    if let Some(n) = v.as_i64() {
        return match n {
            1 => AreaBehavior::AlwaysLight,
            2 => AreaBehavior::AlwaysDark,
            3 | 4 => AreaBehavior::Disabled,
            _ => AreaBehavior::Adapt,
        };
    }
    match v.as_str().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "lightonly" | "light_only" | "light" => AreaBehavior::AlwaysLight,
        "darkonly" | "dark_only" | "dark" => AreaBehavior::AlwaysDark,
        "accentonly" | "accent_only" | "followsystemtheme" | "disabled" => AreaBehavior::Disabled,
        _ => AreaBehavior::Adapt,
    }
}

fn parse_adm_wp_mode(v: &Value) -> WallpaperMode {
    if let Some(n) = v.as_i64() {
        return match n {
            3 => WallpaperMode::SolidColor,
            4 => WallpaperMode::Spotlight,
            _ => WallpaperMode::Picture,
        };
    }
    match v.as_str().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "solidcolor" | "solid_color" => WallpaperMode::SolidColor,
        "spotlight" => WallpaperMode::Spotlight,
        _ => WallpaperMode::Picture,
    }
}

fn parse_adm_wp_position(v: &Value) -> WallpaperPosition {
    if let Some(n) = v.as_i64() {
        return match n {
            0 => WallpaperPosition::Center,
            1 => WallpaperPosition::Tile,
            2 => WallpaperPosition::Stretch,
            3 => WallpaperPosition::Fit,
            5 => WallpaperPosition::Span,
            _ => WallpaperPosition::Fill,
        };
    }
    match v.as_str().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "center" => WallpaperPosition::Center,
        "tile" => WallpaperPosition::Tile,
        "stretch" => WallpaperPosition::Stretch,
        "fit" => WallpaperPosition::Fit,
        "span" => WallpaperPosition::Span,
        _ => WallpaperPosition::Fill,
    }
}

fn normalize_hex_color(raw: &str) -> Option<String> {
    let (r, g, b) = parse_hex_rgb(raw)?;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

fn parse_vk_token(tok: &str) -> Option<u32> {
    let up = tok.trim().to_ascii_uppercase();
    if up.len() == 1 {
        let ch = up.chars().next()?;
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u32);
        }
        return match ch {
            ';' => Some(0xBA),
            '=' => Some(0xBB),
            ',' => Some(0xBC),
            '-' => Some(0xBD),
            '.' => Some(0xBE),
            '/' => Some(0xBF),
            '`' | '~' => Some(0xC0),
            '[' => Some(0xDB),
            '\\' => Some(0xDC),
            ']' => Some(0xDD),
            '\'' => Some(0xDE),
            _ => None,
        };
    }
    if let Some(rest) = up.strip_prefix('F')
        && let Ok(n) = rest.parse::<u32>()
            && (1..=24).contains(&n) {
                return Some(0x6F + n);
            }
    if let Some(rest) = up.strip_prefix('D')
        && rest.len() == 1 {
            let ch = rest.chars().next()?;
            if ch.is_ascii_digit() {
                return Some(ch as u32);
            }
        }
    match up.as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "BACK" | "BACKSPACE" => Some(0x08),
        "DEL" | "DELETE" => Some(0x2E),
        "INS" | "INSERT" => Some(0x2D),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PRIOR" => Some(0x21),
        "PAGEDOWN" | "NEXT" => Some(0x22),
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        "OEMTILDE" | "OEM3" => Some(0xC0),
        _ => None,
    }
}

pub fn parse_adm_hotkey(raw: &str) -> Option<HotkeyBinding> {
    let mut modifiers = 0u32;
    let mut vk = 0u32;
    for part in raw.split('+') {
        let p = part.trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        match p.as_str() {
            "ctrl" | "control" | "lcontrol" | "rcontrol" => modifiers |= 0x0002,
            "alt" | "menu" | "lmenu" | "rmenu" => modifiers |= 0x0001,
            "shift" | "lshift" | "rshift" => modifiers |= 0x0004,
            "win" | "lwin" | "rwin" | "windows" => modifiers |= 0x0008,
            _ => {
                if let Some(parsed_vk) = parse_vk_token(part) {
                    vk = parsed_vk;
                }
            }
        }
    }
    if vk == 0 {
        None
    } else {
        Some(HotkeyBinding { modifiers, vk })
    }
}

fn parse_adm_switch_sources(val: &Value) -> Vec<SwitchSource> {
    let mut out = Vec::new();
    for raw in val_str_vec(val, &["AllowedSources", "allowedSources", "allowed_sources"]) {
        match raw.trim().to_ascii_lowercase().as_str() {
            "any" => return Vec::new(),
            "timeswitchmodule" => out.push(SwitchSource::Schedule),
            "nightlighttrackermodule" | "ambientlightsensormodule" | "startup" | "systemtimechanged" => {
                out.push(SwitchSource::Schedule)
            }
            "batterystatuschanged" | "energysaverstatuschanged" => out.push(SwitchSource::Battery),
            "systemresume" | "systemunlock" => out.push(SwitchSource::Resume),
            "manual" | "api" => out.push(SwitchSource::Manual),
            _ => {}
        }
    }
    out.sort_by_key(|s| s.as_str());
    out.dedup();
    out
}

fn map_adm_language(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with("es") {
        Some(String::from("es"))
    } else if lower.starts_with("ru") {
        Some(String::from("ru"))
    } else if lower.starts_with("zh") {
        Some(String::from("zh-Hans"))
    } else if lower.starts_with("en") {
        Some(String::from("en-US"))
    } else {
        None
    }
}

fn read_yaml_file(path: &Path) -> CoreResult<Value> {
    let raw = fs::read_to_string(path).map_err(|source| OcasumError::IoRead {
        path: path.to_string_lossy().to_string(),
        source,
    })?;
    serde_yaml_ng::from_str::<Value>(&raw).map_err(|e| OcasumError::YamlParse {
        path: path.to_string_lossy().to_string(),
        reason: e.to_string(),
    })
}

pub fn preview_adm_import(
    config_file: &Path,
    scripts_file: Option<&Path>,
    location_file: Option<&Path>,
) -> CoreResult<AdmImportSummary> {
    let cfg_val = read_yaml_file(config_file)?;
    let mut dummy = Config::default();
    let sel = AdmImportSelection {
        disable_adm_autostart: false,
        ..AdmImportSelection::default()
    };
    let summary = apply_adm_values(&cfg_val, scripts_file, location_file, &sel, &mut dummy)?;
    Ok(summary)
}

pub fn import_adm_into_config(
    config_file: &Path,
    scripts_file: Option<&Path>,
    location_file: Option<&Path>,
    selection: &AdmImportSelection,
    target: &mut Config,
) -> CoreResult<AdmImportSummary> {
    let cfg_val = read_yaml_file(config_file)?;
    let summary = apply_adm_values(&cfg_val, scripts_file, location_file, selection, target)?;
    if selection.disable_adm_autostart {
        disable_adm_background_and_autostart();
    }
    Ok(summary)
}

fn apply_adm_values(
    root: &Value,
    scripts_file: Option<&Path>,
    location_file: Option<&Path>,
    sel: &AdmImportSelection,
    out: &mut Config,
) -> CoreResult<AdmImportSummary> {
    let mut summary = AdmImportSummary::default();

    if sel.schedule_and_location {
        summary.has_schedule = true;
        if let Some(enabled) = val_bool(root, &["AutoThemeSwitchingEnabled", "autoThemeSwitchingEnabled"]) {
            out.schedule_enabled = enabled;
        }
        if let Some(sr) = val_str(root, &["Sunrise", "sunrise"]).and_then(|s| parse_adm_time_hm(&s)) {
            out.light_hour = sr.0;
            out.light_minute = sr.1;
        }
        if let Some(ss) = val_str(root, &["Sunset", "sunset"]).and_then(|s| parse_adm_time_hm(&s)) {
            out.dark_hour = ss.0;
            out.dark_minute = ss.1;
        }
        let loc_enabled = map_get(root, &["Location", "location"])
            .map(|loc| {
                let en = val_bool(loc, &["Enabled", "enabled"]).unwrap_or(false);
                let geo = val_bool(loc, &["UseGeolocatorService", "useGeolocatorService"]).unwrap_or(true);
                if let Some(lat) = val_f64(loc, &["CustomLat", "customLat", "Latitude", "Lat"])
                    && lat.is_finite() && (-90.0..=90.0).contains(&lat) && lat != 0.0 {
                        out.latitude = lat;
                    }
                if let Some(lon) = val_f64(loc, &["CustomLon", "customLon", "Longitude", "Lon"])
                    && lon.is_finite() && (-180.0..=180.0).contains(&lon) && lon != 0.0 {
                        out.longitude = lon;
                    }
                if let Some(o) = val_i64(loc, &["SunriseOffsetMin", "sunriseOffsetMin"]) {
                    out.sunrise_offset_min = o.clamp(-720, 720) as i32;
                }
                if let Some(o) = val_i64(loc, &["SunsetOffsetMin", "sunsetOffsetMin"]) {
                    out.sunset_offset_min = o.clamp(-720, 720) as i32;
                }
                (en, geo)
            });

        if let Some(loc_path) = location_file
            && let Ok(loc_val) = read_yaml_file(loc_path) {
                if let Some(lat) = val_f64(&loc_val, &["Lat", "lat"])
                    && lat.is_finite() && lat != 0.0 && out.latitude == Config::default().latitude {
                        out.latitude = lat.clamp(-90.0, 90.0);
                    }
                if let Some(lon) = val_f64(&loc_val, &["Lon", "lon"])
                    && lon.is_finite() && lon != 0.0 && out.longitude == Config::default().longitude {
                        out.longitude = lon.clamp(-180.0, 180.0);
                    }
            }

        let gov = val_str(root, &["Governor", "governor"]).unwrap_or_default();
        out.schedule_mode = match gov.to_ascii_lowercase().as_str() {
            "nightlight" | "1" => ScheduleMode::NightLight,
            "ambientlight" | "2" => ScheduleMode::AmbientSensor,
            _ => match loc_enabled {
                Some((true, true)) => ScheduleMode::LocationService,
                Some((true, false)) => ScheduleMode::Coordinates,
                _ => ScheduleMode::CustomTime,
            },
        };

        if let Some(als) = map_get(root, &["AmbientLight", "ambientLight"]) {
            let dark_t = val_f64(als, &["DarkThreshold"]).unwrap_or(40.0);
            let light_t = val_f64(als, &["LightThreshold"]).unwrap_or(80.0);
            let mid = ((dark_t + light_t) * 0.5).round().clamp(1.0, 10_000.0) as u32;
            out.als_lux_threshold = mid;
        }
        if let Some(tun) = map_get(root, &["Tunable", "tunable"]) {
            if let Some(show) = val_bool(tun, &["ShowTrayIcon", "showTrayIcon"]) {
                out.show_tray_icon = show;
            }
            if let Some(lang) = val_str(tun, &["UICulture", "uiCulture"]).and_then(|s| map_adm_language(&s)) {
                out.language = lang;
            }
        }
    }

    if sel.system_areas {
        summary.has_system_areas = true;
        if let Some(apps) = map_get(root, &["AppsSwitch", "appsSwitch"]) {
            let enabled = val_bool(apps, &["Enabled"]).unwrap_or(true);
            if !enabled {
                out.apps_mode = AreaBehavior::Disabled;
            } else if let Some(comp) = map_get(apps, &["Component"]) {
                if let Some(m) = map_get(comp, &["Mode"]) {
                    out.apps_mode = parse_adm_area_mode(m);
                }
            } else if let Some(m) = map_get(apps, &["Mode"]) {
                out.apps_mode = parse_adm_area_mode(m);
            }
        }
        if let Some(sys) = map_get(root, &["SystemSwitch", "systemSwitch"]) {
            let enabled = val_bool(sys, &["Enabled"]).unwrap_or(true);
            let comp = map_get(sys, &["Component"]).unwrap_or(sys);
            if !enabled {
                out.windows_mode = AreaBehavior::Disabled;
            } else if let Some(m) = map_get(comp, &["Mode"]) {
                out.windows_mode = parse_adm_area_mode(m);
            }
            if let Some(delay) = val_i64(comp, &["TaskbarSwitchDelay"]) {
                out.taskbar_switch_delay_ms = delay.clamp(0, 10_000) as u32;
            }
            if let Some(tb) = val_bool(comp, &["TaskbarColorSwitch"]) {
                out.accent_taskbar = tb;
            }
            if let Some(during) = val_str(comp, &["TaskbarColorDuring"]) {
                out.accent_taskbar_dark_only = during.eq_ignore_ascii_case("Dark");
            }
            if let Some(dwm) = val_bool(comp, &["DWMPrevalenceSwitch"]) {
                out.accent_titlebar = dwm;
            }
            if let Some(en_theme) = val_str(comp, &["DWMPrevalenceEnableTheme"]) {
                out.accent_titlebar_dark_only = en_theme.eq_ignore_ascii_case("Dark");
            }
        }
        if let Some(tk) = map_get(root, &["TouchKeyboardSwitch"])
            && let Some(en) = val_bool(tk, &["Enabled"]) {
                out.switch_touch_keyboard = en;
            }
        if let Some(cf) = map_get(root, &["ColorFilterSwitch"])
            && let Some(en) = val_bool(cf, &["Enabled"]) {
                out.dark_color_filter = en;
            }
        if let Some(ev) = map_get(root, &["Events"])
            && let Some(ls) = val_bool(ev, &["Win10AllowLockscreenSwitch"]) {
                out.switch_lockscreen = ls;
            }
        if let Some(wtm) = map_get(root, &["WindowsThemeMode"]) {
            if let Some(en) = val_bool(wtm, &["Enabled"]) {
                out.use_theme_files = en;
            }
            if let Some(lp) = val_str(wtm, &["LightThemePath"]) {
                out.light_theme_path = lp;
            }
            if let Some(dp) = val_str(wtm, &["DarkThemePath"]) {
                out.dark_theme_path = dp;
            }
        }
    }

    if sel.wallpapers_and_cursors {
        summary.has_wallpapers_or_cursors = true;
        if let Some(wp) = map_get(root, &["WallpaperSwitch", "wallpaperSwitch"]) {
            if let Some(en) = val_bool(wp, &["Enabled"]) {
                out.switch_wallpaper = en;
            }
            let comp = map_get(wp, &["Component"]).unwrap_or(wp);
            if let Some(tl) = map_get(comp, &["TypeLight"]) {
                let mode = parse_adm_wp_mode(tl);
                out.light_wallpaper_slot.mode = mode;
                if tl.as_str().is_some_and(|s| s.eq_ignore_ascii_case("Individual")) || tl.as_i64() == Some(0) {
                    out.per_monitor_wallpapers = true;
                }
            }
            if let Some(td) = map_get(comp, &["TypeDark"]) {
                out.dark_wallpaper_slot.mode = parse_adm_wp_mode(td);
            }
            if let Some(pos) = map_get(comp, &["Position"]) {
                let p = parse_adm_wp_position(pos);
                out.light_wallpaper_slot.position = p;
                out.dark_wallpaper_slot.position = p;
            }
            if let Some(gw) = map_get(comp, &["GlobalWallpaper"]) {
                if let Some(l) = val_str(gw, &["Light"]) {
                    out.light_wallpaper_slot.path = l;
                }
                if let Some(d) = val_str(gw, &["Dark"]) {
                    out.dark_wallpaper_slot.path = d;
                }
            }
            if let Some(sc) = map_get(comp, &["SolidColors"]) {
                if let Some(l) = val_str(sc, &["Light"]).and_then(|s| normalize_hex_color(&s)) {
                    out.light_wallpaper_slot.solid_color = l;
                }
                if let Some(d) = val_str(sc, &["Dark"]).and_then(|s| normalize_hex_color(&s)) {
                    out.dark_wallpaper_slot.solid_color = d;
                }
            }
            if let Some(mons) = map_get(comp, &["Monitors"]).and_then(|v| v.as_sequence()) {
                let mut imported_mons = Vec::new();
                for m in mons {
                    let id = val_str(m, &["Id"]).unwrap_or_default();
                    let lp = val_str(m, &["LightThemeWallpaper"]).unwrap_or_default();
                    let dp = val_str(m, &["DarkThemeWallpaper"]).unwrap_or_default();
                    if !id.is_empty() && (!lp.is_empty() || !dp.is_empty()) {
                        imported_mons.push(MonitorWallpaper {
                            monitor_id: id.clone(),
                            label: id,
                            light_path: lp,
                            dark_path: dp,
                        });
                    }
                }
                if !imported_mons.is_empty() {
                    out.monitor_wallpapers = imported_mons;
                }
            }
        }
        if let Some(cs) = map_get(root, &["CursorSwitch", "cursorSwitch"]) {
            if let Some(en) = val_bool(cs, &["Enabled"]) {
                out.switch_cursors = en;
            }
            let comp = map_get(cs, &["Component"]).unwrap_or(cs);
            if let Some(l) = val_str(comp, &["CursorsLight"]) {
                out.light_cursor_scheme = l;
            }
            if let Some(d) = val_str(comp, &["CursorsDark"]) {
                out.dark_cursor_scheme = d;
            }
        }
    }

    if sel.accent_colors {
        summary.has_accent_colors = true;
        if let Some(col) = map_get(root, &["ColorizationSwitch", "colorizationSwitch"]) {
            if let Some(en) = val_bool(col, &["Enabled"]) {
                out.switch_accent_color = en;
            }
            let comp = map_get(col, &["Component"]).unwrap_or(col);
            if let Some(l) = val_str(comp, &["LightHex"]).and_then(|s| normalize_hex_color(&s)) {
                out.light_accent_hex = l;
            }
            if let Some(d) = val_str(comp, &["DarkHex"]).and_then(|s| normalize_hex_color(&s)) {
                out.dark_accent_hex = d;
            }
            if let Some(la) = val_bool(comp, &["LightAutoColorization"]) {
                out.light_auto_accent = la;
            }
            if let Some(da) = val_bool(comp, &["DarkAutoColorization"]) {
                out.dark_auto_accent = da;
            }
        }
    }

    if sel.conditions {
        summary.has_conditions = true;
        if let Some(gpu) = map_get(root, &["GPUMonitoring"]) {
            if let Some(en) = val_bool(gpu, &["Enabled"]) {
                out.gpu_gaming_enabled = en;
                if en {
                    out.skip_on_games = true;
                }
            }
            if let Some(th) = val_i64(gpu, &["Threshold"]) {
                out.gpu_threshold_percent = th.clamp(1, 100) as u32;
            }
            if let Some(sm) = val_i64(gpu, &["Samples"]) {
                out.gpu_sample_secs = sm.clamp(1, 60) as u32;
            }
        }
        if let Some(pbl) = map_get(root, &["ProcessBlockList"]) {
            if let Some(en) = val_bool(pbl, &["Enabled"]) {
                out.skip_on_processes = en;
            }
            let names = val_str_vec(pbl, &["ProcessNames"]);
            if !names.is_empty() {
                out.process_block_list = names;
            }
        }
        if let Some(idle) = map_get(root, &["IdleChecker"]) {
            if let Some(en) = val_bool(idle, &["Enabled"]) {
                out.require_idle = en;
            }
            if let Some(th) = val_i64(idle, &["Threshold"]) {
                out.idle_threshold_min = th.clamp(1, 120) as u32;
            }
        }
        if let Some(nt) = map_get(root, &["AutoSwitchNotify"]) {
            if let Some(en) = val_bool(nt, &["Enabled"]) {
                out.notify_before_switch = en;
            }
            if let Some(gr) = val_i64(nt, &["GracePeriodMinutes"]) {
                out.notify_grace_min = gr.clamp(1, 60) as u32;
            }
        }
        if let Some(ev) = map_get(root, &["Events"]) {
            if let Some(b) = val_bool(ev, &["DarkThemeOnBattery"]) {
                out.dark_on_battery = b;
            }
            if let Some(es) = val_bool(ev, &["DarkThemeOnEnergySaver"]) {
                out.dark_on_energy_saver = es;
            }
        }
    }

    if sel.hotkeys
        && let Some(hk) = map_get(root, &["Hotkeys"]) {
            if let Some(en) = val_bool(hk, &["Enabled"]) {
                out.hotkey_enabled = en;
            }
            let mut count = 0usize;
            type HotkeySlotFn = fn(&mut Config) -> &mut Vec<HotkeyBinding>;
            let mappings: [(&str, HotkeySlotFn); 6] = [
                ("ToggleTheme", |c| &mut c.toggle_hotkeys),
                ("ForceLight", |c| &mut c.force_light_hotkeys),
                ("ForceDark", |c| &mut c.force_dark_hotkeys),
                ("NoForce", |c| &mut c.reset_auto_hotkeys),
                ("TogglePostpone", |c| &mut c.postpone_hotkeys),
                ("ToggleAutoThemeSwitch", |c| &mut c.pause_toggle_hotkeys),
            ];
            for (key, slot_fn) in mappings {
                if let Some(raw) = val_str(hk, &[key]) {
                    match parse_adm_hotkey(&raw) {
                        Some(parsed) => {
                            *slot_fn(out) = vec![parsed];
                            count += 1;
                        }
                        None => summary.warnings.push(format!("Skipped unsupported hotkey '{key}: {raw}'")),
                    }
                }
            }
            summary.hotkey_count = count;
        }

    if sel.scripts
        && let Some(sc_path) = scripts_file {
            match read_yaml_file(sc_path) {
                Ok(sc_root) => {
                    if let Some(en) = val_bool(&sc_root, &["Enabled"]) {
                        out.scripts_enabled = en;
                    }
                    let comp = map_get(&sc_root, &["Component"]).unwrap_or(&sc_root);
                    if let Some(items) = map_get(comp, &["Scripts"]).and_then(|v| v.as_sequence()) {
                        let mut imported = Vec::new();
                        for s in items {
                            let cmd = val_str(s, &["Command"]).unwrap_or_default();
                            if cmd.is_empty() {
                                continue;
                            }
                            let name = val_str(s, &["Name"]).unwrap_or_else(|| cmd.clone());
                            let wd = val_str(s, &["WorkingDirectory"]).unwrap_or_default();
                            let args_light = val_str_vec(s, &["ArgsLight"]);
                            let args_dark = val_str_vec(s, &["ArgsDark"]);
                            let allowed_sources = parse_adm_switch_sources(s);
                            imported.push(CustomScript {
                                name,
                                enabled: true,
                                command: cmd,
                                working_directory: wd,
                                args_light,
                                args_dark,
                                allowed_sources,
                                timeout_secs: 30,
                            });
                        }
                        summary.script_count = imported.len();
                        if !imported.is_empty() {
                            out.scripts = imported;
                        }
                    }
                }
                Err(e) => summary.warnings.push(format!("Could not read scripts.yaml: {e}")),
            }
        }

    Ok(summary)
}

pub fn disable_adm_background_and_autostart() {
    let subkey = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let _ = delete_reg_value(subkey, "AutoDarkMode");
    let _ = delete_reg_value(subkey, "Auto Dark Mode");
    let user = env::var("USERNAME").unwrap_or_default();
    if !user.trim().is_empty() {
        let tn = format!(r"\ADM_{user}\ADM Logon");
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", &tn, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/IM", "AutoDarkModeSvc.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}
