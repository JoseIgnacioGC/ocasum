use crate::tokens::{brand, colors};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggled(self) -> Self {
        match self {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForceMode {
    #[default]
    NoForce,
    Light,
    Dark,
}

impl ForceMode {
    pub const ALL: [ForceMode; 3] = [ForceMode::NoForce, ForceMode::Light, ForceMode::Dark];

    pub fn i18n_key(self) -> &'static str {
        match self {
            ForceMode::NoForce => "force.auto",
            ForceMode::Light => "force.light",
            ForceMode::Dark => "force.dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchSource {
    Manual,
    Schedule,
    Battery,
    Resume,
    Hotkey,
}

impl SwitchSource {
    pub const ALL: [SwitchSource; 5] = [
        SwitchSource::Manual,
        SwitchSource::Schedule,
        SwitchSource::Battery,
        SwitchSource::Resume,
        SwitchSource::Hotkey,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            SwitchSource::Manual => "source.manual",
            SwitchSource::Schedule => "source.schedule",
            SwitchSource::Battery => "source.battery",
            SwitchSource::Resume => "source.resume",
            SwitchSource::Hotkey => "source.hotkey",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleMode {
    CustomTime,
    Coordinates,
    LocationService,
    NightLight,
    AmbientSensor,
}

impl ScheduleMode {
    pub const ALL: [ScheduleMode; 5] = [
        ScheduleMode::CustomTime,
        ScheduleMode::Coordinates,
        ScheduleMode::LocationService,
        ScheduleMode::NightLight,
        ScheduleMode::AmbientSensor,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            ScheduleMode::CustomTime => "sched.mode.custom_time",
            ScheduleMode::Coordinates => "sched.mode.coordinates",
            ScheduleMode::LocationService => "sched.mode.location_service",
            ScheduleMode::NightLight => "sched.mode.night_light",
            ScheduleMode::AmbientSensor => "sched.mode.ambient_sensor",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ScheduleMode::CustomTime => "custom_time",
            ScheduleMode::Coordinates => "coordinates",
            ScheduleMode::LocationService => "location_service",
            ScheduleMode::NightLight => "night_light",
            ScheduleMode::AmbientSensor => "ambient_sensor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaBehavior {
    Adapt,
    AlwaysLight,
    AlwaysDark,
    Disabled,
}

impl AreaBehavior {
    pub const ALL: [AreaBehavior; 4] = [
        AreaBehavior::Adapt,
        AreaBehavior::AlwaysLight,
        AreaBehavior::AlwaysDark,
        AreaBehavior::Disabled,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            AreaBehavior::Adapt => "area.adapt",
            AreaBehavior::AlwaysLight => "area.always_light",
            AreaBehavior::AlwaysDark => "area.always_dark",
            AreaBehavior::Disabled => "area.disabled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperMode {
    Picture,
    SolidColor,
    Spotlight,
}

impl WallpaperMode {
    pub const ALL: [WallpaperMode; 3] = [
        WallpaperMode::Picture,
        WallpaperMode::SolidColor,
        WallpaperMode::Spotlight,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            WallpaperMode::Picture => "wp.mode.picture",
            WallpaperMode::SolidColor => "wp.mode.solid_color",
            WallpaperMode::Spotlight => "wp.mode.spotlight",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperPosition {
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}

impl WallpaperPosition {
    pub const ALL: [WallpaperPosition; 6] = [
        WallpaperPosition::Fill,
        WallpaperPosition::Fit,
        WallpaperPosition::Stretch,
        WallpaperPosition::Tile,
        WallpaperPosition::Center,
        WallpaperPosition::Span,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            WallpaperPosition::Fill => "wp.pos.fill",
            WallpaperPosition::Fit => "wp.pos.fit",
            WallpaperPosition::Stretch => "wp.pos.stretch",
            WallpaperPosition::Tile => "wp.pos.tile",
            WallpaperPosition::Center => "wp.pos.center",
            WallpaperPosition::Span => "wp.pos.span",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperSlot {
    pub mode: WallpaperMode,
    pub path: String,
    pub position: WallpaperPosition,
    pub solid_color: String,
}

impl Default for WallpaperSlot {
    fn default() -> Self {
        Self {
            mode: WallpaperMode::Picture,
            path: String::new(),
            position: WallpaperPosition::Fill,
            solid_color: String::from("#141418"),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorWallpaper {
    pub monitor_id: String,
    #[serde(rename = "monitor_name", alias = "label")]
    pub label: String,
    pub light_path: String,
    pub dark_path: String,
}

fn default_script_timeout_secs() -> u32 {
    30
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_language() -> String {
    String::from("auto")
}

fn default_gpu_threshold_percent() -> u32 {
    30
}

fn default_gpu_sample_secs() -> u32 {
    5
}

fn default_als_lux_threshold() -> u32 {
    150
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomScript {
    pub name: String,
    pub enabled: bool,
    pub command: String,
    pub working_directory: String,
    pub args_light: Vec<String>,
    pub args_dark: Vec<String>,
    pub allowed_sources: Vec<SwitchSource>,
    #[serde(default = "default_script_timeout_secs")]
    pub timeout_secs: u32,
}

impl Default for CustomScript {
    fn default() -> Self {
        Self {
            name: String::from("Custom Script"),
            enabled: false,
            command: String::from("cmd"),
            working_directory: String::new(),
            args_light: Vec::new(),
            args_dark: Vec::new(),
            allowed_sources: Vec::new(),
            timeout_secs: default_script_timeout_secs(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub vk: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonStatus {
    pub hotkey_conflicts: Vec<String>,
    pub last_switch_epoch: u64,
    pub last_switch_source: String,
    pub last_script_errors: Vec<String>,
    pub last_error: String,
    pub version: String,
    pub detected_monitors: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub paused: bool,
    #[serde(default = "default_language")]
    pub language: String,
    pub logging_enabled: bool,
    pub force_mode: ForceMode,
    pub pause_on_rdp: bool,
    pub schedule_enabled: bool,
    pub schedule_mode: ScheduleMode,
    pub light_hour: u8,
    pub light_minute: u8,
    pub dark_hour: u8,
    pub dark_minute: u8,
    pub latitude: f64,
    pub longitude: f64,
    pub sunrise_offset_min: i32,
    pub sunset_offset_min: i32,
    pub postpone_hours: u32,
    pub postpone_minutes: u32,
    pub postponed_until_epoch: u64,
    pub windows_mode: AreaBehavior,
    pub apps_mode: AreaBehavior,
    pub accent_titlebar: bool,
    pub accent_titlebar_dark_only: bool,
    pub accent_taskbar: bool,
    pub accent_taskbar_dark_only: bool,
    pub taskbar_switch_delay_ms: u32,
    pub switch_touch_keyboard: bool,
    pub dark_color_filter: bool,
    pub switch_lockscreen: bool,
    pub switch_wallpaper: bool,
    pub light_wallpaper_slot: WallpaperSlot,
    pub dark_wallpaper_slot: WallpaperSlot,
    pub per_monitor_wallpapers: bool,
    pub monitor_wallpapers: Vec<MonitorWallpaper>,
    pub use_theme_files: bool,
    pub light_theme_path: String,
    pub dark_theme_path: String,
    pub switch_accent_color: bool,
    pub light_accent_hex: String,
    pub dark_accent_hex: String,
    pub light_auto_accent: bool,
    pub dark_auto_accent: bool,
    pub switch_cursors: bool,
    pub light_cursor_scheme: String,
    pub dark_cursor_scheme: String,
    pub skip_on_games: bool,
    pub gpu_gaming_enabled: bool,
    #[serde(default = "default_gpu_threshold_percent")]
    pub gpu_threshold_percent: u32,
    #[serde(default = "default_gpu_sample_secs")]
    pub gpu_sample_secs: u32,
    pub skip_on_processes: bool,
    pub process_block_list: Vec<String>,
    pub require_idle: bool,
    pub idle_threshold_min: u32,
    pub notify_before_switch: bool,
    pub notify_grace_min: u32,
    pub dark_on_energy_saver: bool,
    pub dark_on_battery: bool,
    pub ac_resume_delay_secs: u32,
    #[serde(default = "default_als_lux_threshold")]
    pub als_lux_threshold: u32,
    pub hotkey_enabled: bool,
    pub toggle_hotkeys: Vec<HotkeyBinding>,
    pub force_light_hotkeys: Vec<HotkeyBinding>,
    pub force_dark_hotkeys: Vec<HotkeyBinding>,
    pub reset_auto_hotkeys: Vec<HotkeyBinding>,
    pub postpone_hotkeys: Vec<HotkeyBinding>,
    pub pause_toggle_hotkeys: Vec<HotkeyBinding>,
    pub scripts_enabled: bool,
    pub scripts: Vec<CustomScript>,
    pub show_tray_icon: bool,
    pub autostart: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            paused: false,
            language: default_language(),
            logging_enabled: false,
            force_mode: ForceMode::NoForce,
            pause_on_rdp: false,
            schedule_enabled: true,
            schedule_mode: ScheduleMode::CustomTime,
            light_hour: 11,
            light_minute: 0,
            dark_hour: 18,
            dark_minute: 0,
            latitude: -33.4489,
            longitude: -70.6693,
            sunrise_offset_min: 0,
            sunset_offset_min: 0,
            postpone_hours: 0,
            postpone_minutes: 15,
            postponed_until_epoch: 0,
            windows_mode: AreaBehavior::Adapt,
            apps_mode: AreaBehavior::Adapt,
            accent_titlebar: false,
            accent_titlebar_dark_only: true,
            accent_taskbar: false,
            accent_taskbar_dark_only: true,
            taskbar_switch_delay_ms: 1200,
            switch_touch_keyboard: false,
            dark_color_filter: false,
            switch_lockscreen: false,
            switch_wallpaper: true,
            light_wallpaper_slot: WallpaperSlot {
                mode: WallpaperMode::Picture,
                path: String::from(r"C:\Users\tkdgi\Pictures\Saved Pictures\image-4.png"),
                position: WallpaperPosition::Fill,
                solid_color: String::from("#F5F5F7"),
            },
            dark_wallpaper_slot: WallpaperSlot {
                mode: WallpaperMode::Picture,
                path: String::from(r"C:\Users\tkdgi\Pictures\Saved Pictures\image-8.png"),
                position: WallpaperPosition::Fill,
                solid_color: String::from("#141418"),
            },
            per_monitor_wallpapers: false,
            monitor_wallpapers: Vec::new(),
            use_theme_files: false,
            light_theme_path: String::new(),
            dark_theme_path: String::new(),
            switch_accent_color: false,
            light_accent_hex: String::from("#EA580C"),
            dark_accent_hex: String::from("#F97316"),
            light_auto_accent: false,
            dark_auto_accent: false,
            switch_cursors: true,
            light_cursor_scheme: String::from("W11 Tail Cursor Light Free by Jepri Creations"),
            dark_cursor_scheme: String::from("W11 Tail Cursor Dark Free by Jepri Creations"),
            skip_on_games: false,
            gpu_gaming_enabled: false,
            gpu_threshold_percent: default_gpu_threshold_percent(),
            gpu_sample_secs: default_gpu_sample_secs(),
            skip_on_processes: false,
            process_block_list: Vec::new(),
            require_idle: false,
            idle_threshold_min: 5,
            notify_before_switch: false,
            notify_grace_min: 5,
            dark_on_energy_saver: false,
            dark_on_battery: false,
            ac_resume_delay_secs: 0,
            als_lux_threshold: default_als_lux_threshold(),
            hotkey_enabled: false,
            toggle_hotkeys: Vec::new(),
            force_light_hotkeys: Vec::new(),
            force_dark_hotkeys: Vec::new(),
            reset_auto_hotkeys: Vec::new(),
            postpone_hotkeys: Vec::new(),
            pause_toggle_hotkeys: Vec::new(),
            scripts_enabled: false,
            scripts: Vec::new(),
            show_tray_icon: false,
            autostart: true,
        }
    }
}

pub const PROCESS_PRESETS: [&str; 6] = [
    "obs64.exe",
    "Resolve.exe",
    "Photoshop.exe",
    "blender.exe",
    "vlc.exe",
    "zoom.exe",
];

pub fn modifiers_parts(modifiers: u32) -> Vec<&'static str> {
    let mut parts = Vec::new();
    if (modifiers & 0x0002) != 0 {
        parts.push("Ctrl");
    }
    if (modifiers & 0x0001) != 0 {
        parts.push("Alt");
    }
    if (modifiers & 0x0004) != 0 {
        parts.push("Shift");
    }
    if (modifiers & 0x0008) != 0 {
        parts.push("Win");
    }
    parts
}

pub fn modifiers_preview_label(modifiers: u32) -> String {
    let parts = modifiers_parts(modifiers);
    if parts.is_empty() {
        String::from("Press keys...")
    } else {
        format!("{}+...", parts.join("+"))
    }
}

pub fn vk_label(vk: u32) -> String {
    match vk {
        0x08 => String::from("Backspace"),
        0x09 => String::from("Tab"),
        0x0D => String::from("Enter"),
        0x1B => String::from("Esc"),
        0x20 => String::from("Space"),
        0x21 => String::from("PgUp"),
        0x22 => String::from("PgDn"),
        0x23 => String::from("End"),
        0x24 => String::from("Home"),
        0x25 => String::from("Left"),
        0x26 => String::from("Up"),
        0x27 => String::from("Right"),
        0x28 => String::from("Down"),
        0x2C => String::from("PrtSc"),
        0x2D => String::from("Ins"),
        0x2E => String::from("Del"),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xBA => String::from(";"),
        0xBB => String::from("="),
        0xBC => String::from(","),
        0xBD => String::from("-"),
        0xBE => String::from("."),
        0xBF => String::from("/"),
        0xC0 => String::from("`"),
        0xDB => String::from("["),
        0xDC => String::from("\\"),
        0xDD => String::from("]"),
        0xDE => String::from("'"),
        _ => format!("Key(0x{vk:X})"),
    }
}

pub fn hotkey_binding_label(binding: HotkeyBinding) -> String {
    if binding.vk == 0 {
        return String::from("Not set");
    }
    let mut parts = modifiers_parts(binding.modifiers);
    let key = vk_label(binding.vk);
    parts.push(&key);
    parts.join("+")
}

pub fn app_data_dir() -> PathBuf {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(brand::DATA_DIR_NAME)
}

pub fn legacy_app_data_dir() -> PathBuf {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(brand::LEGACY_DATA_DIR_NAME)
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.toml")
}

pub fn status_path() -> PathBuf {
    app_data_dir().join("status.toml")
}

pub fn log_path() -> PathBuf {
    app_data_dir().join(brand::LOG_FILE_NAME)
}

pub fn diagnostics_path() -> PathBuf {
    app_data_dir().join("diagnostics-anonymized.toml")
}

pub fn load_daemon_status() -> DaemonStatus {
    match fs::read_to_string(status_path()) {
        Ok(text) => toml::from_str::<DaemonStatus>(&text).unwrap_or_default(),
        Err(_) => DaemonStatus::default(),
    }
}

#[derive(Serialize)]
struct AnonymizedDiagnostics {
    schema_version: u32,
    version: String,
    language: String,
    schedule_mode: String,
    force_mode: String,
    paused: bool,
    schedule_enabled: bool,
    logging_enabled: bool,
    pause_on_rdp: bool,
    switch_wallpaper: bool,
    per_monitor_wallpapers: bool,
    use_theme_files: bool,
    switch_cursors: bool,
    switch_accent_color: bool,
    accent_titlebar: bool,
    accent_taskbar: bool,
    taskbar_switch_delay_ms: u32,
    switch_touch_keyboard: bool,
    switch_lockscreen: bool,
    dark_color_filter: bool,
    skip_on_games: bool,
    gpu_gaming_enabled: bool,
    gpu_threshold_percent: u32,
    gpu_sample_secs: u32,
    skip_on_processes: bool,
    blocked_process_count: usize,
    require_idle: bool,
    notify_before_switch: bool,
    dark_on_energy_saver: bool,
    dark_on_battery: bool,
    ac_resume_delay_secs: u32,
    als_lux_threshold: u32,
    hotkey_enabled: bool,
    hotkey_conflict_count: usize,
    scripts_enabled: bool,
    script_count: usize,
    script_error_count: usize,
    show_tray_icon: bool,
    autostart: bool,
}

pub fn export_anonymized_diagnostics(
    cfg: &Config,
    status: &DaemonStatus,
) -> Result<PathBuf, String> {
    let version = if status.version.is_empty() {
        String::from(env!("OCASUM_VERSION"))
    } else {
        status.version.clone()
    };
    let force_mode = match cfg.force_mode {
        ForceMode::NoForce => "no_force",
        ForceMode::Light => "light",
        ForceMode::Dark => "dark",
    };
    let report = AnonymizedDiagnostics {
        schema_version: cfg.schema_version,
        version,
        language: cfg.language.clone(),
        schedule_mode: cfg.schedule_mode.as_str().to_string(),
        force_mode: force_mode.to_string(),
        paused: cfg.paused,
        schedule_enabled: cfg.schedule_enabled,
        logging_enabled: cfg.logging_enabled,
        pause_on_rdp: cfg.pause_on_rdp,
        switch_wallpaper: cfg.switch_wallpaper,
        per_monitor_wallpapers: cfg.per_monitor_wallpapers,
        use_theme_files: cfg.use_theme_files,
        switch_cursors: cfg.switch_cursors,
        switch_accent_color: cfg.switch_accent_color,
        accent_titlebar: cfg.accent_titlebar,
        accent_taskbar: cfg.accent_taskbar,
        taskbar_switch_delay_ms: cfg.taskbar_switch_delay_ms,
        switch_touch_keyboard: cfg.switch_touch_keyboard,
        switch_lockscreen: cfg.switch_lockscreen,
        dark_color_filter: cfg.dark_color_filter,
        skip_on_games: cfg.skip_on_games,
        gpu_gaming_enabled: cfg.gpu_gaming_enabled,
        gpu_threshold_percent: cfg.gpu_threshold_percent,
        gpu_sample_secs: cfg.gpu_sample_secs,
        skip_on_processes: cfg.skip_on_processes,
        blocked_process_count: cfg.process_block_list.len(),
        require_idle: cfg.require_idle,
        notify_before_switch: cfg.notify_before_switch,
        dark_on_energy_saver: cfg.dark_on_energy_saver,
        dark_on_battery: cfg.dark_on_battery,
        ac_resume_delay_secs: cfg.ac_resume_delay_secs,
        als_lux_threshold: cfg.als_lux_threshold,
        hotkey_enabled: cfg.hotkey_enabled,
        hotkey_conflict_count: status.hotkey_conflicts.len(),
        scripts_enabled: cfg.scripts_enabled,
        script_count: cfg.scripts.len(),
        script_error_count: status.last_script_errors.len(),
        show_tray_icon: cfg.show_tray_icon,
        autostart: cfg.autostart,
    };
    let path = diagnostics_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = toml::to_string_pretty(&report).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn query_cursor_scheme_paths(scheme_name: &str) -> Vec<String> {
    if scheme_name.is_empty() {
        return Vec::new();
    }
    let subkey = to_wide(r"Control Panel\Cursors\Schemes");
    let value_name = to_wide(scheme_name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return Vec::new();
    }
    let mut size: u32 = 0;
    let mut reg_type: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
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
        return Vec::new();
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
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
        return Vec::new();
    }
    while buf.last() == Some(&0) {
        buf.pop();
    }
    let raw = String::from_utf16_lossy(&buf);
    raw.split(',').map(|s| expand_env_vars(s.trim())).collect()
}

pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if !var.is_empty() {
                if let Ok(val) = env::var(var) {
                    out.push_str(&val);
                } else {
                    out.push('%');
                    out.push_str(var);
                    out.push('%');
                }
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}

pub fn truncate_path_left(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars || max_chars < 6 {
        return path.to_string();
    }
    let sep = path.rfind(['\\', '/']);
    let file_part = sep.map(|i| &path[i..]).unwrap_or("");
    let file_len = file_part.chars().count();
    if file_len + 1 >= max_chars {
        let keep: String = path
            .chars()
            .skip(count.saturating_sub(max_chars - 1))
            .collect();
        return format!("…{keep}");
    }
    let tail: String = path
        .chars()
        .skip(count.saturating_sub(max_chars - 1))
        .collect();
    if let Some(idx) = tail.find(['\\', '/']) {
        format!("…{}", &tail[idx..])
    } else {
        format!("…{tail}")
    }
}

pub fn truncate_text_end(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 4 {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars - 1).collect();
    format!("{head}…")
}

fn migrate_toml_value(mut value: toml::Value, from_version: u32) -> toml::Value {
    if let Some(table) = value.as_table_mut() {
        if from_version < 2 {
            let total_postpone = table
                .get("postpone_minutes")
                .and_then(|v| v.as_integer())
                .unwrap_or(15)
                .max(0);
            if !table.contains_key("postpone_hours") && total_postpone >= 60 {
                let hrs = (total_postpone / 60).min(23);
                let mins = total_postpone % 60;
                table.insert("postpone_hours".to_string(), toml::Value::Integer(hrs));
                table.insert("postpone_minutes".to_string(), toml::Value::Integer(mins));
            }
            table.insert(
                "schema_version".to_string(),
                toml::Value::Integer(CURRENT_SCHEMA_VERSION as i64),
            );
        }
    }
    value
}

fn log_config_issue(msg: &str) {
    let path = app_data_dir().join("config-error.log");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{msg}");
    }
}

pub fn load_config() -> Config {
    let path = config_path();
    let legacy_path = legacy_app_data_dir().join("config.toml");

    if !path.exists() && legacy_path.exists() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(legacy_text) = fs::read_to_string(&legacy_path) {
            let _ = fs::write(&path, legacy_text);
        }
    }

    if !path.exists() {
        let cfg = Config::default();
        let _ = save_config(&cfg);
        return cfg;
    }

    let mut raw_text = None;
    let mut last_read_err = None;
    for _ in 0..4 {
        match fs::read_to_string(&path) {
            Ok(text) => {
                raw_text = Some(text);
                break;
            }
            Err(e) => {
                last_read_err = Some(e.to_string());
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    }
    let raw_text = match raw_text {
        Some(t) => t,
        None => {
            log_config_issue(&format!(
                "read_to_string failed: {}",
                last_read_err.unwrap_or_default()
            ));
            return Config::default();
        }
    };

    let parsed_value = match toml::from_str::<toml::Value>(&raw_text) {
        Ok(v) => v,
        Err(e) => {
            log_config_issue(&format!("toml::from_str::<toml::Value> failed: {e}"));
            return Config::default();
        }
    };

    let version = parsed_value
        .get("schema_version")
        .and_then(|v| v.as_integer())
        .map(|n| n.max(0) as u32)
        .unwrap_or(0);

    if version < CURRENT_SCHEMA_VERSION {
        let backup_path = path.with_file_name("config.toml.v1.bak");
        if !backup_path.exists() {
            let _ = fs::write(&backup_path, &raw_text);
        }
        let migrated = migrate_toml_value(parsed_value, version);
        let mut cfg: Config = match migrated.try_into() {
            Ok(c) => c,
            Err(e) => {
                log_config_issue(&format!("migrated try_into failed: {e}"));
                Config::default()
            }
        };
        cfg.schema_version = CURRENT_SCHEMA_VERSION;
        let _ = save_config(&cfg);
        return cfg;
    }

    let mut cfg: Config = match parsed_value.try_into() {
        Ok(c) => c,
        Err(e) => {
            log_config_issue(&format!("try_into::<Config> failed: {e}"));
            Config::default()
        }
    };
    cfg.schema_version = CURRENT_SCHEMA_VERSION;
    cfg
}

pub fn config_mtime() -> Option<std::time::SystemTime> {
    fs::metadata(config_path()).ok()?.modified().ok()
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp_path = path.with_file_name("config.toml.tmp");
    {
        let mut file = File::create(&tmp_path).map_err(|e| e.to_string())?;
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    let mut last_err = None;
    for _ in 0..6 {
        match fs::rename(&tmp_path, &path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e.to_string());
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| String::from("Failed to save config.toml")))
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn current_windows_mode() -> ThemeMode {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide("AppsUseLightTheme");
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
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

pub fn list_cursor_schemes() -> Vec<String> {
    let subkey = to_wide(r"Control Panel\Cursors\Schemes");
    let mut hkey = null_mut();
    let mut schemes = Vec::new();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return schemes;
    }
    let mut index: u32 = 0;
    loop {
        let mut name_buf = vec![0u16; 256];
        let mut name_len: u32 = name_buf.len() as u32;
        let status = unsafe {
            RegEnumValueW(
                hkey,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        let s = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if !s.is_empty() {
            schemes.push(s);
        }
        index += 1;
    }
    unsafe {
        RegCloseKey(hkey);
    }
    schemes.sort();
    schemes
}

pub fn sync_daemon_autostart(enabled: bool, daemon_exe: Option<&PathBuf>) {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let value_name = to_wide(brand::RUN_VALUE_NAME);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return;
    }
    if enabled {
        if let Some(exe) = daemon_exe {
            let cmd = format!("\"{}\"", exe.to_string_lossy());
            let data = to_wide(&cmd);
            unsafe {
                RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr() as *const u8,
                    (data.len() * 2) as u32,
                );
            }
        }
    } else {
        unsafe {
            RegDeleteValueW(hkey, value_name.as_ptr());
        }
    }
    unsafe {
        RegCloseKey(hkey);
    }
}

pub fn hex_to_u32(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap_or(colors::FALLBACK_ACCENT)
}
