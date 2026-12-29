use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::sync::Mutex;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WATCHDOG_TASK_NAME: &str = r"\Ocasum\OcasumDaemon";

static STATUS_LOCK: Mutex<()> = Mutex::new(());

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

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchSource {
    Manual,
    Schedule,
    Battery,
    Resume,
    Hotkey,
}

impl SwitchSource {
    pub fn as_str(self) -> &'static str {
        match self {
            SwitchSource::Manual => "manual",
            SwitchSource::Schedule => "schedule",
            SwitchSource::Battery => "battery",
            SwitchSource::Resume => "resume",
            SwitchSource::Hotkey => "hotkey",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaBehavior {
    Adapt,
    AlwaysLight,
    AlwaysDark,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperMode {
    Picture,
    SolidColor,
    Spotlight,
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
    pub monitor_name: String,
    pub light_path: String,
    pub dark_path: String,
}

fn default_script_timeout_secs() -> u32 {
    30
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
    pub timeout_secs: u32,
}

impl Default for CustomScript {
    fn default() -> Self {
        Self {
            name: String::from("Custom Script"),
            enabled: true,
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

impl HotkeyBinding {
    pub fn format(self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.modifiers & 0x0002 != 0 {
            parts.push(String::from("Ctrl"));
        }
        if self.modifiers & 0x0001 != 0 {
            parts.push(String::from("Alt"));
        }
        if self.modifiers & 0x0004 != 0 {
            parts.push(String::from("Shift"));
        }
        if self.modifiers & 0x0008 != 0 {
            parts.push(String::from("Win"));
        }
        let key = match self.vk {
            0x41..=0x5A | 0x30..=0x39 => (self.vk as u8 as char).to_string(),
            0x70..=0x87 => format!("F{}", self.vk - 0x6F),
            0x08 => String::from("Backspace"),
            0x09 => String::from("Tab"),
            0x0D => String::from("Enter"),
            0x1B => String::from("Esc"),
            0x20 => String::from("Space"),
            0x21 => String::from("PageUp"),
            0x22 => String::from("PageDown"),
            0x23 => String::from("End"),
            0x24 => String::from("Home"),
            0x25 => String::from("Left"),
            0x26 => String::from("Up"),
            0x27 => String::from("Right"),
            0x28 => String::from("Down"),
            0x2D => String::from("Insert"),
            0x2E => String::from("Delete"),
            other => format!("VK_{:#X}", other),
        };
        parts.push(key);
        parts.join("+")
    }
}

fn default_language() -> String {
    String::from("en-US")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema_version: u32,
    pub language: String,
    pub logging_enabled: bool,
    pub paused: bool,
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
    pub per_monitor_wallpapers: bool,
    pub monitor_wallpapers: Vec<MonitorWallpaper>,
    pub light_wallpaper_slot: WallpaperSlot,
    pub dark_wallpaper_slot: WallpaperSlot,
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
    pub gpu_threshold_percent: u32,
    pub gpu_sample_secs: u32,
    pub als_lux_threshold: u32,
    pub ac_resume_delay_secs: u32,
    pub skip_on_processes: bool,
    pub process_block_list: Vec<String>,
    pub require_idle: bool,
    pub idle_threshold_min: u32,
    pub notify_before_switch: bool,
    pub notify_grace_min: u32,
    pub dark_on_energy_saver: bool,
    pub dark_on_battery: bool,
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

impl Config {
    pub fn postpone_duration_secs(&self) -> u64 {
        (self.postpone_hours as u64)
            .saturating_mul(3600)
            .saturating_add((self.postpone_minutes as u64).saturating_mul(60))
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            language: default_language(),
            logging_enabled: false,
            paused: false,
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
            per_monitor_wallpapers: false,
            monitor_wallpapers: Vec::new(),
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
            gpu_threshold_percent: 30,
            gpu_sample_secs: 5,
            als_lux_threshold: 150,
            ac_resume_delay_secs: 0,
            skip_on_processes: false,
            process_block_list: Vec::new(),
            require_idle: false,
            idle_threshold_min: 5,
            notify_before_switch: false,
            notify_grace_min: 5,
            dark_on_energy_saver: false,
            dark_on_battery: false,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonStatus {
    pub hotkey_conflicts: Vec<String>,
    pub last_switch_epoch: u64,
    pub last_switch_source: String,
    pub last_script_errors: Vec<String>,
    pub last_error: String,
    pub detected_monitors: Vec<(String, String)>,
    pub version: String,
}

impl Default for DaemonStatus {
    fn default() -> Self {
        Self {
            hotkey_conflicts: Vec::new(),
            last_switch_epoch: 0,
            last_switch_source: String::new(),
            last_script_errors: Vec::new(),
            last_error: String::new(),
            detected_monitors: Vec::new(),
            version: String::from(env!("CARGO_PKG_VERSION")),
        }
    }
}

fn appdata_base() -> PathBuf {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn ocasum_dir() -> PathBuf {
    appdata_base().join("Ocasum")
}

pub fn logs_dir() -> PathBuf {
    ocasum_dir().join("logs")
}

fn legacy_umbra_config_path() -> PathBuf {
    appdata_base().join("Umbra").join("config.toml")
}

pub fn config_path() -> PathBuf {
    ocasum_dir().join("config.toml")
}

pub fn config_v1_backup_path() -> PathBuf {
    ocasum_dir().join("config.toml.v1.bak")
}

pub fn status_path() -> PathBuf {
    ocasum_dir().join("status.toml")
}

fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_name = path
        .file_name()
        .map(|n| format!("{}.tmp", n.to_string_lossy()))
        .unwrap_or_else(|| String::from("config.toml.tmp"));
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, content).map_err(|e| e.to_string())?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.to_string());
    }
    Ok(())
}

fn migrate_legacy_hotkey_pair(
    table: &mut toml::map::Map<String, toml::Value>,
    mod_key: &str,
    vk_key: &str,
    target_key: &str,
) -> bool {
    let mods = table.remove(mod_key).and_then(|v| v.as_integer());
    let vk = table.remove(vk_key).and_then(|v| v.as_integer());
    let Some(vk_val) = vk else {
        return mods.is_some();
    };
    if vk_val <= 0 {
        return true;
    }
    let target_empty = match table.get(target_key) {
        Some(toml::Value::Array(arr)) => arr.is_empty(),
        None => true,
        _ => false,
    };
    if target_empty {
        let mut binding = toml::map::Map::new();
        binding.insert(
            String::from("modifiers"),
            toml::Value::Integer(mods.unwrap_or(0).max(0)),
        );
        binding.insert(String::from("vk"), toml::Value::Integer(vk_val));
        table.insert(
            String::from(target_key),
            toml::Value::Array(vec![toml::Value::Table(binding)]),
        );
    }
    true
}

fn migrate_toml_value(value: &mut toml::Value) -> bool {
    let Some(table) = value.as_table_mut() else {
        return false;
    };
    let version = table
        .get("schema_version")
        .and_then(|v| v.as_integer())
        .unwrap_or(0) as u32;
    let mut changed = version < CURRENT_SCHEMA_VERSION;
    let hotkey_pairs = [
        ("hotkey_modifiers", "hotkey_vk", "toggle_hotkeys"),
        (
            "force_light_hotkey_modifiers",
            "force_light_hotkey_vk",
            "force_light_hotkeys",
        ),
        (
            "force_dark_hotkey_modifiers",
            "force_dark_hotkey_vk",
            "force_dark_hotkeys",
        ),
        (
            "reset_auto_hotkey_modifiers",
            "reset_auto_hotkey_vk",
            "reset_auto_hotkeys",
        ),
        (
            "postpone_hotkey_modifiers",
            "postpone_hotkey_vk",
            "postpone_hotkeys",
        ),
        (
            "pause_toggle_hotkey_modifiers",
            "pause_toggle_hotkey_vk",
            "pause_toggle_hotkeys",
        ),
    ];
    for (mod_k, vk_k, dst_k) in hotkey_pairs {
        if migrate_legacy_hotkey_pair(table, mod_k, vk_k, dst_k) {
            changed = true;
        }
    }
    if let Some(mins) = table.get("postpone_minutes").and_then(|v| v.as_integer()) {
        if mins >= 60 {
            let existing_hours = table
                .get("postpone_hours")
                .and_then(|v| v.as_integer())
                .unwrap_or(0)
                .max(0);
            let extra_hours = mins / 60;
            let rem_mins = mins % 60;
            table.insert(
                String::from("postpone_hours"),
                toml::Value::Integer(existing_hours + extra_hours),
            );
            table.insert(
                String::from("postpone_minutes"),
                toml::Value::Integer(rem_mins),
            );
            changed = true;
        }
    }
    if version < CURRENT_SCHEMA_VERSION {
        table.insert(
            String::from("schema_version"),
            toml::Value::Integer(CURRENT_SCHEMA_VERSION as i64),
        );
    }
    changed
}

fn parse_and_migrate_config(raw: &str, from_legacy_path: bool) -> Config {
    let mut value = match toml::from_str::<toml::Value>(raw) {
        Ok(v) => v,
        Err(_) => {
            let _ = atomic_write(&config_v1_backup_path(), raw);
            let cfg = Config::default();
            let _ = save_config(&cfg);
            return cfg;
        }
    };
    let migrated = migrate_toml_value(&mut value);
    if migrated {
        let _ = atomic_write(&config_v1_backup_path(), raw);
    }
    let mut cfg = value.try_into::<Config>().unwrap_or_default();
    cfg.schema_version = CURRENT_SCHEMA_VERSION;
    if cfg.postpone_minutes >= 60 {
        cfg.postpone_hours = cfg.postpone_hours.saturating_add(cfg.postpone_minutes / 60);
        cfg.postpone_minutes %= 60;
    }
    if migrated || from_legacy_path {
        let _ = save_config(&cfg);
    }
    cfg
}

pub fn load_config() -> Config {
    let path = config_path();
    if path.exists() {
        return match fs::read_to_string(&path) {
            Ok(text) => parse_and_migrate_config(&text, false),
            Err(_) => Config::default(),
        };
    }
    let legacy = legacy_umbra_config_path();
    if legacy.exists() {
        if let Ok(text) = fs::read_to_string(&legacy) {
            return parse_and_migrate_config(&text, true);
        }
    }
    let cfg = Config::default();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    let path = config_path();
    let text = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    atomic_write(&path, &text)
}

pub fn load_status() -> DaemonStatus {
    let path = status_path();
    match fs::read_to_string(&path) {
        Ok(text) => {
            let mut st = toml::from_str::<DaemonStatus>(&text).unwrap_or_default();
            st.version = String::from(env!("CARGO_PKG_VERSION"));
            st
        }
        Err(_) => DaemonStatus::default(),
    }
}

pub fn save_status(status: &DaemonStatus) -> Result<(), String> {
    let path = status_path();
    let text = toml::to_string_pretty(status).map_err(|e| e.to_string())?;
    atomic_write(&path, &text)
}

pub fn update_status<F: FnOnce(&mut DaemonStatus)>(f: F) {
    let _guard = match STATUS_LOCK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let mut st = load_status();
    f(&mut st);
    st.version = String::from(env!("CARGO_PKG_VERSION"));
    let _ = save_status(&st);
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn sync_autostart(enabled: bool) {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let value_name = to_wide("OcasumDaemon");
    let mut hkey = null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status != 0 {
        return;
    }
    if enabled {
        if let Ok(exe) = env::current_exe() {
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

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn sync_watchdog_task(enabled: bool) {
    if !enabled {
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", WATCHDOG_TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        return;
    }
    let Ok(exe) = env::current_exe() else {
        return;
    };
    let exe_escaped = escape_xml(&exe.to_string_lossy());
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Enabled>true</Enabled>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
    </Exec>
  </Actions>
</Task>"#,
        exe = exe_escaped
    );
    let mut utf16_bytes = Vec::with_capacity(2 + xml.len() * 2);
    utf16_bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in xml.encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let xml_path = env::temp_dir().join("ocasum-watchdog-task.xml");
    if fs::write(&xml_path, utf16_bytes).is_err() {
        return;
    }
    let _ = Command::new("schtasks.exe")
        .args([
            "/Create",
            "/TN",
            WATCHDOG_TASK_NAME,
            "/XML",
            &xml_path.to_string_lossy(),
            "/F",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = fs::remove_file(xml_path);
}
