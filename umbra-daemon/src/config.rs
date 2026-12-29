use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomScript {
    pub name: String,
    pub enabled: bool,
    pub command: String,
    pub working_directory: String,
    pub args_light: Vec<String>,
    pub args_dark: Vec<String>,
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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub vk: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub paused: bool,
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
    pub switch_accent_color: bool,
    pub light_accent_hex: String,
    pub dark_accent_hex: String,
    pub light_auto_accent: bool,
    pub dark_auto_accent: bool,
    pub switch_cursors: bool,
    pub light_cursor_scheme: String,
    pub dark_cursor_scheme: String,
    pub skip_on_games: bool,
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
    pub scripts_enabled: bool,
    pub scripts: Vec<CustomScript>,
    pub show_tray_icon: bool,
    pub autostart: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            paused: false,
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
            switch_accent_color: false,
            light_accent_hex: String::from("#EA580C"),
            dark_accent_hex: String::from("#F97316"),
            light_auto_accent: false,
            dark_auto_accent: false,
            switch_cursors: true,
            light_cursor_scheme: String::from("W11 Tail Cursor Light Free by Jepri Creations"),
            dark_cursor_scheme: String::from("W11 Tail Cursor Dark Free by Jepri Creations"),
            skip_on_games: false,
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
            scripts_enabled: false,
            scripts: Vec::new(),
            show_tray_icon: false,
            autostart: true,
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Umbra").join("config.toml")
}

pub fn load_config() -> Config {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(text) => toml::from_str::<Config>(&text).unwrap_or_default(),
        Err(_) => {
            let cfg = Config::default();
            let _ = save_config(&cfg);
            cfg
        }
    }
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn sync_autostart(enabled: bool) {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let value_name = to_wide("UmbraDaemon");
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
