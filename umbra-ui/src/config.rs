use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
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

impl ScheduleMode {
    pub const ALL: [ScheduleMode; 5] = [
        ScheduleMode::CustomTime,
        ScheduleMode::Coordinates,
        ScheduleMode::LocationService,
        ScheduleMode::NightLight,
        ScheduleMode::AmbientSensor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ScheduleMode::CustomTime => "Custom time",
            ScheduleMode::Coordinates => "Sunset to sunrise (coordinates)",
            ScheduleMode::LocationService => "Sunset to sunrise (location service)",
            ScheduleMode::NightLight => "Follow Windows Night Light",
            ScheduleMode::AmbientSensor => "Ambient light sensor",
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

    pub fn label(self) -> &'static str {
        match self {
            AreaBehavior::Adapt => "Adapt to system",
            AreaBehavior::AlwaysLight => "Always Light",
            AreaBehavior::AlwaysDark => "Always Dark",
            AreaBehavior::Disabled => "Disabled",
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

    pub fn label(self) -> &'static str {
        match self {
            WallpaperMode::Picture => "Picture",
            WallpaperMode::SolidColor => "Solid Color",
            WallpaperMode::Spotlight => "Spotlight",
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

    pub fn label(self) -> &'static str {
        match self {
            WallpaperPosition::Fill => "Fill",
            WallpaperPosition::Fit => "Fit",
            WallpaperPosition::Stretch => "Stretch",
            WallpaperPosition::Tile => "Tile",
            WallpaperPosition::Center => "Center",
            WallpaperPosition::Span => "Span",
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
            enabled: false,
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
            paused: true,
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

pub const POSTPONE_OPTIONS: [u32; 4] = [15, 30, 60, 120];

pub const ACCENT_SWATCHES: [&str; 12] = [
    "#F97316", "#EA580C", "#F59E0B", "#EAB308", "#EF4444", "#EC4899", "#8B5CF6", "#6366F1",
    "#3B82F6", "#0EA5E9", "#10B981", "#71717A",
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
        .join("Umbra")
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.toml")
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
    let value_name = to_wide("UmbraDaemon");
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
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap_or(0xF97316)
}
