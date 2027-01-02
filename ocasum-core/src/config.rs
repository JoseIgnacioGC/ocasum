use crate::error::{CoreResult, OcasumError};
use crate::win32::current_windows_is_light;
use bitflags::bitflags;
use bumpalo::Bump;
use parking_lot::Mutex;
#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use thin_vec::ThinVec;

pub const CURRENT_SCHEMA_VERSION: u32 = 2;
pub const APP_NAME: &str = "Ocasum";
pub const WINDOW_CLASS: &str = "OcasumDaemonWindowClass";
pub const DAEMON_EXE: &str = "ocasum-daemon.exe";
pub const UI_EXE: &str = "ocasum-ui.exe";
pub const DATA_DIR_NAME: &str = "Ocasum";
pub const LEGACY_DATA_DIR_NAME: &str = "Umbra";
pub const RUN_VALUE_NAME: &str = "OcasumDaemon";
pub const FALLBACK_ACCENT: u32 = 0xF97316;

static STATUS_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    static SCRATCH_ARENA: RefCell<Bump> = RefCell::new(Bump::with_capacity(2048));
}

pub fn with_scratch_arena<R>(f: impl FnOnce(&Bump) -> R) -> R {
    SCRATCH_ARENA.with(|cell| {
        let mut arena = cell.borrow_mut();
        arena.reset();
        f(&arena)
    })
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct DisplayStepFlags: u8 {
        const NIGHT_LIGHT_ON = 1 << 0;
        const BRIGHTNESS_ON = 1 << 1;
    }
}

pub struct DisplayScheduleSoa {
    pub secs_of_day: SmallVec<u32, 8>,
    pub kelvins: SmallVec<u16, 8>,
    pub brightnesses: SmallVec<u8, 8>,
    pub flags: SmallVec<DisplayStepFlags, 8>,
}

impl DisplayScheduleSoa {
    pub fn from_steps(steps: &[DisplayStep]) -> Self {
        let mut order: SmallVec<(u32, usize), 8> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| ((s.hour.min(23) as u32) * 3600 + (s.minute.min(59) as u32) * 60, i))
            .collect();
        order.sort_unstable_by_key(|(t, _)| *t);

        let cap = order.len();
        let mut secs_of_day = SmallVec::with_capacity(cap);
        let mut kelvins = SmallVec::with_capacity(cap);
        let mut brightnesses = SmallVec::with_capacity(cap);
        let mut flags = SmallVec::with_capacity(cap);
        for (t, idx) in order {
            let s = &steps[idx];
            secs_of_day.push(t);
            kelvins.push(s.kelvin.clamp(1200, 6500));
            brightnesses.push(s.brightness.min(100));
            let mut f = DisplayStepFlags::empty();
            if s.night_light_on {
                f |= DisplayStepFlags::NIGHT_LIGHT_ON;
            }
            if s.brightness_on {
                f |= DisplayStepFlags::BRIGHTNESS_ON;
            }
            flags.push(f);
        }
        Self {
            secs_of_day,
            kelvins,
            brightnesses,
            flags,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Active,
    Paused,
    Stopped,
    Starting,
}

impl ServiceState {
    pub fn derive(paused: bool, running: bool, starting: bool) -> Self {
        if paused {
            ServiceState::Paused
        } else if running {
            ServiceState::Active
        } else if starting {
            ServiceState::Starting
        } else {
            ServiceState::Stopped
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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

    pub fn as_str(self) -> &'static str {
        match self {
            SwitchSource::Manual => "manual",
            SwitchSource::Schedule => "schedule",
            SwitchSource::Battery => "battery",
            SwitchSource::Resume => "resume",
            SwitchSource::Hotkey => "hotkey",
        }
    }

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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct WallpaperSlot {
    pub path: String,
    pub solid_color: String,
    pub mode: WallpaperMode,
    pub position: WallpaperPosition,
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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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

fn default_automation_api() -> bool {
    true
}

fn default_light_kelvin() -> u16 {
    6500
}

fn default_dark_kelvin() -> u16 {
    3400
}

fn default_dark_nl_on() -> bool {
    true
}

fn default_true() -> bool {
    true
}

fn default_light_brightness() -> u8 {
    85
}

fn default_dark_brightness() -> u8 {
    45
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct PinHdrTarget {
    pub path: String,
    pub nits: u16,
    pub on: bool,
}

impl Default for PinHdrTarget {
    fn default() -> Self {
        Self {
            path: String::new(),
            on: false,
            nits: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct HdrMonitorTarget {
    pub path: String,
    pub light_nits: u16,
    pub dark_nits: u16,
    pub light_on: bool,
    pub dark_on: bool,
}

impl Default for HdrMonitorTarget {
    fn default() -> Self {
        Self {
            path: String::new(),
            light_on: false,
            light_nits: 240,
            dark_on: false,
            dark_nits: 140,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct HdrMonitorStatus {
    pub path: String,
    pub name: String,
    pub current_nits: u16,
    pub hdr_active: bool,
}

impl Default for HdrMonitorStatus {
    fn default() -> Self {
        Self {
            path: String::new(),
            name: String::new(),
            hdr_active: false,
            current_nits: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct DisplayStep {
    #[serde(default)]
    pub hdr_targets: Vec<PinHdrTarget>,
    pub kelvin: u16,
    pub hour: u8,
    pub minute: u8,
    pub night_light_on: bool,
    #[serde(default = "default_true")]
    pub brightness_on: bool,
    pub brightness: u8,
}

static_assertions::const_assert!(std::mem::size_of::<DisplayStep>() <= 32);

impl Default for DisplayStep {
    fn default() -> Self {
        Self {
            hour: 21,
            minute: 0,
            night_light_on: true,
            kelvin: 3400,
            brightness_on: true,
            brightness: 50,
            hdr_targets: Vec::new(),
        }
    }
}

pub fn default_display_steps() -> Vec<DisplayStep> {
    vec![
        DisplayStep {
            hour: 7,
            minute: 0,
            night_light_on: false,
            kelvin: 6500,
            brightness_on: true,
            brightness: 85,
            hdr_targets: Vec::new(),
        },
        DisplayStep {
            hour: 19,
            minute: 0,
            night_light_on: true,
            kelvin: 4200,
            brightness_on: true,
            brightness: 60,
            hdr_targets: Vec::new(),
        },
        DisplayStep {
            hour: 22,
            minute: 30,
            night_light_on: true,
            kelvin: 2400,
            brightness_on: true,
            brightness: 35,
            hdr_targets: Vec::new(),
        },
    ]
}

const KELVIN_RGB_LUT: [u32; 107] = [
    0xFF5600, 0xFF5A00, 0xFF5E00, 0xFF6200, 0xFF6500, 0xFF6900, 0xFF6C00, 0xFF7000,
    0xFF7300, 0xFF7600, 0xFF7900, 0xFF7C00, 0xFF7E00, 0xFF8100, 0xFF8400, 0xFF8607,
    0xFF890E, 0xFF8B15, 0xFF8E1B, 0xFF9021, 0xFF9227, 0xFF952D, 0xFF9732, 0xFF9937,
    0xFF9B3D, 0xFF9D41, 0xFF9F46, 0xFFA14B, 0xFFA34F, 0xFFA553, 0xFFA757, 0xFFA95B,
    0xFFAA5F, 0xFFAC63, 0xFFAE67, 0xFFB06A, 0xFFB16E, 0xFFB371, 0xFFB475, 0xFFB678,
    0xFFB87B, 0xFFB97E, 0xFFBB81, 0xFFBC84, 0xFFBE87, 0xFFBF8A, 0xFFC18D, 0xFFC290,
    0xFFC392, 0xFFC595, 0xFFC697, 0xFFC79A, 0xFFC99D, 0xFFCA9F, 0xFFCBA1, 0xFFCDA4,
    0xFFCEA6, 0xFFCFA8, 0xFFD0AB, 0xFFD1AD, 0xFFD3AF, 0xFFD4B1, 0xFFD5B3, 0xFFD6B5,
    0xFFD7B7, 0xFFD8B9, 0xFFDABB, 0xFFDBBD, 0xFFDCBF, 0xFFDDC1, 0xFFDEC3, 0xFFDFC5,
    0xFFE0C7, 0xFFE1C9, 0xFFE2CA, 0xFFE3CC, 0xFFE4CE, 0xFFE5D0, 0xFFE6D1, 0xFFE7D3,
    0xFFE8D5, 0xFFE9D6, 0xFFEAD8, 0xFFEBDA, 0xFFECDB, 0xFFEDDD, 0xFFEDDE, 0xFFEEE0,
    0xFFEFE1, 0xFFF0E3, 0xFFF1E4, 0xFFF2E6, 0xFFF3E7, 0xFFF4E9, 0xFFF4EA, 0xFFF5EB,
    0xFFF6ED, 0xFFF7EE, 0xFFF8F0, 0xFFF9F1, 0xFFF9F2, 0xFFFAF4, 0xFFFBF5, 0xFFFCF6,
    0xFFFDF8, 0xFFFDF9, 0xFFFEFA,
];

#[inline]
pub fn kelvin_to_preview_rgb(kelvin: u16) -> u32 {
    let clamped = kelvin.clamp(1200, 6500) - 1200;
    let idx = (clamped / 50) as usize;
    let rem = (clamped % 50) as u32;
    let a = KELVIN_RGB_LUT[idx];
    if rem == 0 || idx + 1 >= KELVIN_RGB_LUT.len() {
        return a;
    }
    let b = KELVIN_RGB_LUT[idx + 1];
    let r = (((a >> 16) & 0xFF) * (50 - rem) + ((b >> 16) & 0xFF) * rem + 25) / 50;
    let g = (((a >> 8) & 0xFF) * (50 - rem) + ((b >> 8) & 0xFF) * rem + 25) / 50;
    let bl = ((a & 0xFF) * (50 - rem) + (b & 0xFF) * rem + 25) / 50;
    (r << 16) | (g << 8) | bl
}

pub fn kelvin_to_tint_rgba(kelvin: u16, on: bool) -> u32 {
    if !on {
        return 0x0000_0000;
    }
    let clamped = kelvin.clamp(1200, 6500) as f32;
    let warmth = ((6500.0 - clamped) / (6500.0 - 1200.0)).clamp(0.0, 1.0);
    let alpha = (warmth * 135.0).round().clamp(0.0, 155.0) as u32;
    let rgb = kelvin_to_preview_rgb(kelvin);
    (rgb << 8) | alpha
}

pub fn relative_night_light_overlay_rgba(
    target_on: bool,
    target_kelvin: u16,
    active_on: Option<bool>,
    active_kelvin: Option<u16>,
) -> u32 {
    const MIRED_MIN: f32 = 1_000_000.0 / 6500.0;
    const MIRED_MAX: f32 = 1_000_000.0 / 1200.0;
    const MIRED_SPAN: f32 = MIRED_MAX - MIRED_MIN;

    let eff_target_k = if target_on {
        target_kelvin.clamp(1200, 6500) as f32
    } else {
        6500.0
    };
    let eff_active_k = if active_on == Some(true) {
        active_kelvin.unwrap_or(6500).clamp(1200, 6500) as f32
    } else {
        6500.0
    };

    let delta_mired = (1_000_000.0 / eff_target_k) - (1_000_000.0 / eff_active_k);
    if delta_mired.abs() < 4.0 {
        return 0x0000_0000;
    }
    if delta_mired > 0.0 {
        let strength = (delta_mired / MIRED_SPAN).clamp(0.0, 1.0);
        let alpha = (strength * 145.0).round().clamp(0.0, 155.0) as u32;
        let rgb = kelvin_to_preview_rgb(eff_target_k as u16);
        (rgb << 8) | alpha
    } else {
        let strength = ((-delta_mired) / MIRED_SPAN).clamp(0.0, 1.0);
        let alpha = (strength * 115.0).round().clamp(0.0, 115.0) as u32;
        (0x006E_A8FF << 8) | alpha
    }
}

#[cfg(test)]
mod night_light_overlay_tests {
    use super::*;

    #[test]
    fn matches_screen_state_without_double_tint() {
        assert_eq!(
            relative_night_light_overlay_rgba(false, 6500, Some(false), Some(6500)),
            0
        );
        assert_eq!(
            relative_night_light_overlay_rgba(true, 4500, Some(true), Some(4500)),
            0
        );
        assert_eq!(
            relative_night_light_overlay_rgba(true, 4500, Some(true), Some(4520)),
            0
        );
    }

    #[test]
    fn warm_delta_is_weaker_than_full_tint() {
        let full = relative_night_light_overlay_rgba(true, 3000, Some(false), Some(6500));
        let rel = relative_night_light_overlay_rgba(true, 3000, Some(true), Some(4500));
        assert!(full & 0xFF > 0);
        assert!(rel & 0xFF > 0);
        assert!((rel & 0xFF) < (full & 0xFF));
    }

    #[test]
    fn cooler_preview_applies_cool_counter_tint() {
        let cool = relative_night_light_overlay_rgba(false, 6500, Some(true), Some(3200));
        let r = (cool >> 24) & 0xFF;
        let b = (cool >> 8) & 0xFF;
        let a = cool & 0xFF;
        assert!(a > 0);
        assert!(b > r);
    }
}

pub fn snap_sdr_nits(nits: u16) -> u16 {
    let clamped = nits.clamp(80, 480);
    let rem = clamped % 4;
    if rem == 0 {
        clamped
    } else {
        (clamped + (4 - rem)).min(480)
    }
}

pub fn resolve_hdr_targets(
    cfg: &Config,
    mode: ThemeMode,
    now_secs_of_day: u32,
) -> Vec<(String, u16)> {
    if !cfg.switch_display {
        return Vec::new();
    }
    if !cfg.display_advanced_enabled || cfg.display_steps.is_empty() {
        return cfg
            .hdr_monitor_targets
            .iter()
            .filter_map(|t| {
                let (on, nits) = match mode {
                    ThemeMode::Light => (t.light_on, t.light_nits),
                    ThemeMode::Dark => (t.dark_on, t.dark_nits),
                };
                on.then(|| (t.path.clone(), snap_sdr_nits(nits)))
            })
            .collect();
    }

    let mut steps: Vec<(u32, &DisplayStep)> = cfg
        .display_steps
        .iter()
        .map(|s| ((s.hour.min(23) as u32) * 3600 + (s.minute.min(59) as u32) * 60, s))
        .collect();
    steps.sort_by_key(|(t, _)| *t);

    let day = 86_400u32;
    let now = now_secs_of_day % day;
    let cur_idx = steps
        .iter()
        .rposition(|(t, _)| *t <= now)
        .unwrap_or(steps.len() - 1);
    let next_idx = (cur_idx + 1) % steps.len();
    let (cur_t, cur) = steps[cur_idx];
    let (next_t, next) = steps[next_idx];

    if !cfg.display_smooth_transition || steps.len() == 1 {
        return cur
            .hdr_targets
            .iter()
            .filter(|h| h.on)
            .map(|h| (h.path.clone(), snap_sdr_nits(h.nits)))
            .collect();
    }

    let span = if next_t > cur_t {
        next_t - cur_t
    } else {
        (day - cur_t).saturating_add(next_t)
    }
    .max(1);
    let elapsed = if now >= cur_t {
        now - cur_t
    } else {
        (day - cur_t).saturating_add(now)
    };
    let frac = (elapsed as f32 / span as f32).clamp(0.0, 1.0);

    cur.hdr_targets
        .iter()
        .filter(|h| h.on)
        .map(|h| {
            let nits = if let Some(nh) = next.hdr_targets.iter().find(|n| n.path == h.path && n.on)
            {
                let a = snap_sdr_nits(h.nits) as f32;
                let b = snap_sdr_nits(nh.nits) as f32;
                snap_sdr_nits((a + (b - a) * frac).round() as u16)
            } else {
                snap_sdr_nits(h.nits)
            };
            (h.path.clone(), nits)
        })
        .collect()
}

pub fn resolve_display_target(
    cfg: &Config,
    mode: ThemeMode,
    now_secs_of_day: u32,
) -> (bool, u16, bool, u8, Option<u32>) {
    if !cfg.display_advanced_enabled || cfg.display_steps.is_empty() {
        return match mode {
            ThemeMode::Light => (
                cfg.light_night_light_on,
                cfg.light_night_light_kelvin.clamp(1200, 6500),
                cfg.light_brightness_on,
                cfg.light_brightness.min(100),
                None,
            ),
            ThemeMode::Dark => (
                cfg.dark_night_light_on,
                cfg.dark_night_light_kelvin.clamp(1200, 6500),
                cfg.dark_brightness_on,
                cfg.dark_brightness.min(100),
                None,
            ),
        };
    }

    let soa = DisplayScheduleSoa::from_steps(&cfg.display_steps);
    let len = soa.secs_of_day.len();
    let day = 86_400u32;
    let now = now_secs_of_day % day;
    let cur_idx = soa
        .secs_of_day
        .iter()
        .rposition(|&t| t <= now)
        .unwrap_or(len - 1);
    let next_idx = (cur_idx + 1) % len;
    let cur_t = soa.secs_of_day[cur_idx];
    let next_t = soa.secs_of_day[next_idx];
    let cur_flags = soa.flags[cur_idx];
    let next_flags = soa.flags[next_idx];
    let cur_nl_on = cur_flags.contains(DisplayStepFlags::NIGHT_LIGHT_ON);
    let next_nl_on = next_flags.contains(DisplayStepFlags::NIGHT_LIGHT_ON);
    let cur_br_on = cur_flags.contains(DisplayStepFlags::BRIGHTNESS_ON);
    let next_br_on = next_flags.contains(DisplayStepFlags::BRIGHTNESS_ON);
    let cur_k = soa.kelvins[cur_idx];
    let next_k = soa.kelvins[next_idx];
    let cur_b = soa.brightnesses[cur_idx];
    let next_b = soa.brightnesses[next_idx];

    let secs_to_next = if next_t > now {
        next_t - now
    } else {
        (day - now).saturating_add(next_t)
    }
    .max(1);

    if !cfg.display_smooth_transition || len == 1 {
        let ms = secs_to_next.min(86_400).saturating_mul(1000).saturating_add(250);
        return (cur_nl_on, cur_k, cur_br_on, cur_b, Some(ms));
    }

    let span_secs = if next_t > cur_t {
        next_t - cur_t
    } else {
        (day - cur_t).saturating_add(next_t)
    }
    .max(1);
    let elapsed_secs = if now >= cur_t {
        now - cur_t
    } else {
        (day - cur_t).saturating_add(now)
    };
    let frac = (elapsed_secs as f32 / span_secs as f32).clamp(0.0, 1.0);

    let k0 = if cur_nl_on { cur_k as f32 } else { 6500.0 };
    let k1 = if next_nl_on { next_k as f32 } else { 6500.0 };
    let interp_k = (k0 + (k1 - k0) * frac).round().clamp(1200.0, 6500.0) as u16;
    let interp_on = cur_nl_on || (next_nl_on && interp_k < 6450);
    let interp_br_on = cur_br_on || next_br_on;
    let b0 = cur_b as f32;
    let b1 = next_b as f32;
    let interp_b = (b0 + (b1 - b0) * frac).round().clamp(0.0, 100.0) as u8;
    let tick_ms = 60_000u32.min(secs_to_next.saturating_mul(1000).max(1000));
    (interp_on, interp_k, interp_br_on, interp_b, Some(tick_ms))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct CustomScript {
    pub name: String,
    pub command: String,
    pub working_directory: String,
    pub args_light: Vec<String>,
    pub args_dark: Vec<String>,
    pub allowed_sources: Vec<SwitchSource>,
    #[serde(default = "default_script_timeout_secs")]
    pub timeout_secs: u32,
    pub enabled: bool,
}

static_assertions::const_assert!(std::mem::size_of::<CustomScript>() <= 152);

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
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub vk: u32,
}

static_assertions::const_assert_eq!(std::mem::size_of::<HotkeyBinding>(), 8);

impl HotkeyBinding {
    pub fn format(self) -> String {
        hotkey_binding_label(self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonStatus {
    pub last_switch_epoch: u64,
    #[serde(default)]
    pub notify_due_epoch: u64,
    pub hotkey_conflicts: Vec<String>,
    pub last_script_errors: Vec<String>,
    pub detected_monitors: Vec<(String, String)>,
    #[serde(default)]
    pub hdr_monitors: Vec<HdrMonitorStatus>,
    pub last_switch_source: String,
    pub last_error: String,
    pub version: String,
    #[serde(default)]
    pub notify_deferred_target: String,
    #[serde(default)]
    pub current_night_light_kelvin: Option<u16>,
    #[serde(default)]
    pub current_brightness: Option<u8>,
    #[serde(default)]
    pub current_night_light_on: Option<bool>,
    #[serde(default)]
    pub brightness_supported: bool,
    #[serde(default)]
    pub als_supported: bool,
    #[serde(default)]
    pub has_battery: bool,
}

static_assertions::const_assert!(std::mem::size_of::<DaemonStatus>() <= 224);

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
            notify_deferred_target: String::new(),
            notify_due_epoch: 0,
            brightness_supported: false,
            als_supported: false,
            has_battery: false,
            hdr_monitors: Vec::new(),
            current_brightness: None,
            current_night_light_on: None,
            current_night_light_kelvin: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(default)]
pub struct Config {
    #[serde(default)]
    pub manual_override_until_epoch: u64,
    pub postponed_until_epoch: u64,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default = "default_language")]
    pub language: String,
    pub light_wallpaper_slot: WallpaperSlot,
    pub dark_wallpaper_slot: WallpaperSlot,
    #[serde(default)]
    pub display_steps: Vec<DisplayStep>,
    #[serde(default)]
    pub hdr_monitor_targets: Vec<HdrMonitorTarget>,
    pub monitor_wallpapers: Vec<MonitorWallpaper>,
    pub light_theme_path: String,
    pub dark_theme_path: String,
    pub light_accent_hex: String,
    pub dark_accent_hex: String,
    pub light_cursor_scheme: String,
    pub dark_cursor_scheme: String,
    pub process_block_list: Vec<String>,
    pub toggle_hotkeys: Vec<HotkeyBinding>,
    pub force_light_hotkeys: Vec<HotkeyBinding>,
    pub force_dark_hotkeys: Vec<HotkeyBinding>,
    pub reset_auto_hotkeys: Vec<HotkeyBinding>,
    pub postpone_hotkeys: Vec<HotkeyBinding>,
    pub pause_toggle_hotkeys: Vec<HotkeyBinding>,
    pub scripts: Vec<CustomScript>,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub sunrise_offset_min: i32,
    pub sunset_offset_min: i32,
    pub postpone_hours: u32,
    pub postpone_minutes: u32,
    pub taskbar_switch_delay_ms: u32,
    #[serde(default = "default_gpu_threshold_percent")]
    pub gpu_threshold_percent: u32,
    #[serde(default = "default_gpu_sample_secs")]
    pub gpu_sample_secs: u32,
    pub idle_threshold_min: u32,
    pub notify_grace_min: u32,
    pub ac_resume_delay_secs: u32,
    #[serde(default = "default_als_lux_threshold")]
    pub als_lux_threshold: u32,
    #[serde(default = "default_light_kelvin")]
    pub light_night_light_kelvin: u16,
    #[serde(default = "default_dark_kelvin")]
    pub dark_night_light_kelvin: u16,
    pub onboarding_completed: bool,
    #[serde(default = "default_automation_api")]
    pub automation_api: bool,
    pub paused: bool,
    pub logging_enabled: bool,
    pub force_mode: ForceMode,
    pub pause_on_rdp: bool,
    pub schedule_enabled: bool,
    pub schedule_mode: ScheduleMode,
    pub light_hour: u8,
    pub light_minute: u8,
    pub dark_hour: u8,
    pub dark_minute: u8,
    pub windows_mode: AreaBehavior,
    pub apps_mode: AreaBehavior,
    pub accent_titlebar: bool,
    pub accent_titlebar_dark_only: bool,
    pub accent_taskbar: bool,
    pub accent_taskbar_dark_only: bool,
    pub switch_touch_keyboard: bool,
    pub dark_color_filter: bool,
    pub switch_lockscreen: bool,
    pub switch_wallpaper: bool,
    #[serde(default)]
    pub switch_display: bool,
    #[serde(default)]
    pub light_night_light_on: bool,
    #[serde(default = "default_dark_nl_on")]
    pub dark_night_light_on: bool,
    #[serde(default)]
    pub light_brightness_on: bool,
    #[serde(default)]
    pub dark_brightness_on: bool,
    #[serde(default = "default_light_brightness")]
    pub light_brightness: u8,
    #[serde(default = "default_dark_brightness")]
    pub dark_brightness: u8,
    #[serde(default)]
    pub display_advanced_enabled: bool,
    #[serde(default)]
    pub display_smooth_transition: bool,
    pub per_monitor_wallpapers: bool,
    pub use_theme_files: bool,
    pub switch_accent_color: bool,
    pub light_auto_accent: bool,
    pub dark_auto_accent: bool,
    pub switch_cursors: bool,
    pub skip_on_games: bool,
    pub gpu_gaming_enabled: bool,
    pub skip_on_processes: bool,
    pub require_idle: bool,
    pub notify_before_switch: bool,
    pub dark_on_energy_saver: bool,
    pub dark_on_battery: bool,
    pub hotkey_enabled: bool,
    pub scripts_enabled: bool,
    pub show_tray_icon: bool,
    pub autostart: bool,
}

static_assertions::const_assert!(std::mem::size_of::<Config>() <= 680);

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            onboarding_completed: false,
            automation_api: default_automation_api(),
            paused: false,
            language: default_language(),
            logging_enabled: false,
            force_mode: ForceMode::NoForce,
            manual_override_until_epoch: 0,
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
            switch_display: false,
            light_night_light_on: false,
            light_night_light_kelvin: default_light_kelvin(),
            dark_night_light_on: default_dark_nl_on(),
            dark_night_light_kelvin: default_dark_kelvin(),
            light_brightness_on: false,
            dark_brightness_on: false,
            light_brightness: default_light_brightness(),
            dark_brightness: default_dark_brightness(),
            display_advanced_enabled: false,
            display_smooth_transition: false,
            display_steps: Vec::new(),
            hdr_monitor_targets: Vec::new(),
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

impl Config {
    pub fn postpone_duration_secs(&self) -> u64 {
        let h = (self.postpone_hours as u64).saturating_mul(3600);
        let m = (self.postpone_minutes as u64).saturating_mul(60);
        h.saturating_add(m).max(60)
    }

    pub fn sanitized(mut self) -> Self {
        self.schema_version = CURRENT_SCHEMA_VERSION;
        self.light_hour = self.light_hour.min(23);
        self.light_minute = self.light_minute.min(59);
        self.dark_hour = self.dark_hour.min(23);
        self.dark_minute = self.dark_minute.min(59);
        if !self.latitude.is_finite() {
            self.latitude = -33.4489;
        } else {
            self.latitude = self.latitude.clamp(-90.0, 90.0);
        }
        if !self.longitude.is_finite() {
            self.longitude = -70.6693;
        } else {
            self.longitude = self.longitude.clamp(-180.0, 180.0);
        }
        self.sunrise_offset_min = self.sunrise_offset_min.clamp(-720, 720);
        self.sunset_offset_min = self.sunset_offset_min.clamp(-720, 720);
        if self.postpone_minutes >= 60 {
            self.postpone_hours = self.postpone_hours.saturating_add(self.postpone_minutes / 60);
            self.postpone_minutes %= 60;
        }
        self.postpone_hours = self.postpone_hours.min(23);
        self.taskbar_switch_delay_ms = self.taskbar_switch_delay_ms.min(10_000);
        self.gpu_threshold_percent = self.gpu_threshold_percent.clamp(1, 100);
        self.gpu_sample_secs = self.gpu_sample_secs.clamp(1, 60);
        self.idle_threshold_min = self.idle_threshold_min.clamp(1, 120);
        self.notify_grace_min = self.notify_grace_min.clamp(1, 60);
        self.ac_resume_delay_secs = self.ac_resume_delay_secs.min(300);
        self.als_lux_threshold = self.als_lux_threshold.clamp(1, 10_000);
        if parse_hex_rgb(&self.light_accent_hex).is_none() {
            self.light_accent_hex = String::from("#EA580C");
        }
        if parse_hex_rgb(&self.dark_accent_hex).is_none() {
            self.dark_accent_hex = String::from("#F97316");
        }
        if parse_hex_rgb(&self.light_wallpaper_slot.solid_color).is_none() {
            self.light_wallpaper_slot.solid_color = String::from("#F5F5F7");
        }
        if parse_hex_rgb(&self.dark_wallpaper_slot.solid_color).is_none() {
            self.dark_wallpaper_slot.solid_color = String::from("#141418");
        }
        self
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

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 && s.len() != 8 {
        return None;
    }
    let off = if s.len() == 8 { 2 } else { 0 };
    let r = u8::from_str_radix(&s[off..off + 2], 16).ok()?;
    let g = u8::from_str_radix(&s[off + 2..off + 4], 16).ok()?;
    let b = u8::from_str_radix(&s[off + 4..off + 6], 16).ok()?;
    Some((r, g, b))
}

pub fn hex_to_u32(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap_or(FALLBACK_ACCENT)
}

pub fn modifiers_parts(modifiers: u32) -> SmallVec<&'static str, 4> {
    let mut parts = SmallVec::new();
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
        0 => String::from("None"),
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
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => {
            let mut itoa_buf = itoa::Buffer::new();
            let mut out = String::with_capacity(3);
            out.push('F');
            out.push_str(itoa_buf.format(vk - 0x6F));
            out
        }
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

pub fn format_hotkey_compact(binding: HotkeyBinding) -> compact_str::CompactString {
    use std::fmt::Write as _;
    if binding.vk == 0 {
        return compact_str::CompactString::const_new("Not set");
    }
    let mut out = compact_str::CompactString::with_capacity(24);
    let parts = modifiers_parts(binding.modifiers);
    for p in &parts {
        out.push_str(p);
        out.push('+');
    }
    let _ = write!(&mut out, "{}", vk_label(binding.vk));
    out
}

pub fn hotkey_binding_label(binding: HotkeyBinding) -> String {
    format_hotkey_compact(binding).into_string()
}

pub fn app_data_dir() -> PathBuf {
    if let Some(custom) = env::var_os("OCASUM_DATA_DIR")
        && !custom.is_empty()
    {
        return PathBuf::from(custom);
    }
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DATA_DIR_NAME)
}

pub fn legacy_app_data_dir() -> PathBuf {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(LEGACY_DATA_DIR_NAME)
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.toml")
}

pub fn config_v1_backup_path() -> PathBuf {
    app_data_dir().join("config.toml.v1.bak")
}

pub fn status_path() -> PathBuf {
    app_data_dir().join("status.toml")
}

pub fn logs_dir() -> PathBuf {
    app_data_dir().join("logs")
}

pub fn crashes_dir() -> PathBuf {
    app_data_dir().join("crashes")
}

pub fn diagnostics_path() -> PathBuf {
    app_data_dir().join("diagnostics-anonymized.toml")
}

pub fn current_windows_mode() -> ThemeMode {
    if current_windows_is_light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

pub fn truncate_path_left(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars || max_chars < 6 {
        return path.to_string();
    }
    let bytes = path.as_bytes();
    let sep = memchr::memrchr2(b'\\', b'/', bytes);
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
    if let Some(idx) = memchr::memchr2(b'\\', b'/', tail.as_bytes()) {
        format!("…{}", &tail[idx..])
    } else {
        format!("…{tail}")
    }
}

pub fn make_thin_slice<T>(items: Vec<T>) -> ThinVec<T> {
    items.into_iter().collect()
}

pub fn truncate_text_end(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 4 {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars - 1).collect();
    format!("{head}…")
}

pub fn atomic_write(path: &Path, content: &str) -> CoreResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| OcasumError::IoRead {
            path: parent.to_string_lossy().to_string(),
            source,
        })?;
    }
    let tmp_name = path
        .file_name()
        .map(|n| format!("{}.tmp", n.to_string_lossy()))
        .unwrap_or_else(|| String::from("ocasum.tmp"));
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut file = File::create(&tmp_path).map_err(|e| OcasumError::IoWrite {
            path: tmp_path.to_string_lossy().to_string(),
            reason: e.to_string(),
        })?;
        file.write_all(content.as_bytes())
            .map_err(|e| OcasumError::IoWrite {
                path: tmp_path.to_string_lossy().to_string(),
                reason: e.to_string(),
            })?;
        file.sync_all().map_err(|e| OcasumError::IoWrite {
            path: tmp_path.to_string_lossy().to_string(),
            reason: e.to_string(),
        })?;
    }
    let mut last_err = None;
    for _ in 0..6 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_err = Some(err.to_string());
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    }
    let _ = fs::remove_file(&tmp_path);
    Err(OcasumError::IoWrite {
        path: path.to_string_lossy().to_string(),
        reason: last_err.unwrap_or_else(|| String::from("rename failed")),
    })
}

fn migrate_legacy_hotkey_pair(
    table: &mut toml::map::Map<String, toml::Value>,
    mod_key: &str,
    vk_key: &str,
    dest_key: &str,
) -> bool {
    let mod_val = table.remove(mod_key);
    let vk_val = table.remove(vk_key);
    let Some(vk) = vk_val.and_then(|v| v.as_integer()) else {
        return false;
    };
    if vk <= 0 {
        return false;
    }
    let should_insert = match table.get(dest_key) {
        None => true,
        Some(toml::Value::Array(arr)) => arr.is_empty(),
        _ => false,
    };
    if should_insert {
        let mods = mod_val.and_then(|v| v.as_integer()).unwrap_or(0).max(0);
        let mut binding = toml::map::Map::new();
        binding.insert(String::from("modifiers"), toml::Value::Integer(mods));
        binding.insert(String::from("vk"), toml::Value::Integer(vk));
        table.insert(
            String::from(dest_key),
            toml::Value::Array(vec![toml::Value::Table(binding)]),
        );
        return true;
    }
    false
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
    if let Some(mins) = table.get("postpone_minutes").and_then(|v| v.as_integer())
        && mins >= 60 {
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
    if !table.contains_key("onboarding_completed") && version >= CURRENT_SCHEMA_VERSION {
        table.insert(
            String::from("onboarding_completed"),
            toml::Value::Boolean(false),
        );
    }
    if version < CURRENT_SCHEMA_VERSION {
        table.insert(
            String::from("schema_version"),
            toml::Value::Integer(CURRENT_SCHEMA_VERSION as i64),
        );
    }
    changed
}

fn read_text_with_retry(path: &Path) -> CoreResult<String> {
    let mut last_err = None;
    for _ in 0..4 {
        match fs::read_to_string(path) {
            Ok(text) => return Ok(text),
            Err(source) => {
                last_err = Some(source);
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    }
    Err(OcasumError::IoRead {
        path: path.to_string_lossy().to_string(),
        source: last_err.unwrap_or_else(|| {
            std::io::Error::other("unknown read error")
        }),
    })
}

pub fn load_config_checked() -> CoreResult<Config> {
    let path = config_path();
    let legacy_path = legacy_app_data_dir().join("config.toml");

    if !path.exists() && legacy_path.exists() {
        let legacy_text = read_text_with_retry(&legacy_path)?;
        let mut value = toml::from_str::<toml::Value>(&legacy_text).map_err(|e| {
            OcasumError::TomlParse {
                path: legacy_path.to_string_lossy().to_string(),
                reason: e.to_string(),
            }
        })?;
        migrate_toml_value(&mut value);
        let cfg = value
            .try_into::<Config>()
            .map_err(|e| OcasumError::TomlParse {
                path: legacy_path.to_string_lossy().to_string(),
                reason: e.to_string(),
            })?
            .sanitized();
        save_config(&cfg)?;
        return Ok(cfg);
    }

    if !path.exists() {
        let cfg = Config::default();
        save_config(&cfg)?;
        return Ok(cfg);
    }

    let raw = read_text_with_retry(&path)?;
    let mut value = toml::from_str::<toml::Value>(&raw).map_err(|e| OcasumError::TomlParse {
        path: path.to_string_lossy().to_string(),
        reason: e.to_string(),
    })?;
    let migrated = migrate_toml_value(&mut value);
    if migrated {
        let _ = atomic_write(&config_v1_backup_path(), &raw);
    }
    let cfg = value
        .try_into::<Config>()
        .map_err(|e| OcasumError::TomlParse {
            path: path.to_string_lossy().to_string(),
            reason: e.to_string(),
        })?
        .sanitized();
    if migrated {
        save_config(&cfg)?;
    }
    Ok(cfg)
}

#[cold]
#[inline(never)]
fn fallback_load_config(err: &OcasumError) -> Config {
    tracing::error!(error = %err, "failed to load config.toml; falling back to defaults");
    Config::default()
}

pub fn load_config() -> Config {
    match load_config_checked() {
        Ok(cfg) => cfg,
        Err(err) => fallback_load_config(&err),
    }
}

pub fn config_mtime() -> Option<std::time::SystemTime> {
    fs::metadata(config_path()).ok()?.modified().ok()
}

pub fn save_config(cfg: &Config) -> CoreResult<()> {
    let path = config_path();
    let clean = cfg.clone().sanitized();
    let text = toml::to_string_pretty(&clean)?;
    atomic_write(&path, &text)
}

pub fn load_daemon_status_checked(runtime_version: &str) -> CoreResult<DaemonStatus> {
    let path = status_path();
    if !path.exists() {
        return Ok(DaemonStatus {
            version: runtime_version.to_string(),
            ..DaemonStatus::default()
        });
    }
    let text = read_text_with_retry(&path)?;
    let mut st = toml::from_str::<DaemonStatus>(&text).map_err(|e| OcasumError::TomlParse {
        path: path.to_string_lossy().to_string(),
        reason: e.to_string(),
    })?;
    if st.version.trim().is_empty() {
        st.version = runtime_version.to_string();
    }
    Ok(st)
}

#[cold]
#[inline(never)]
fn fallback_load_status(err: &OcasumError, runtime_version: &str) -> DaemonStatus {
    tracing::warn!(error = %err, "failed to load status.toml; using default status");
    DaemonStatus {
        version: runtime_version.to_string(),
        ..DaemonStatus::default()
    }
}

pub fn load_daemon_status(runtime_version: &str) -> DaemonStatus {
    if let Some((_, mut st)) = crate::shm_status::read_status_shm() {
        if st.version.trim().is_empty() {
            st.version = runtime_version.to_string();
        }
        return st;
    }
    match load_daemon_status_checked(runtime_version) {
        Ok(st) => st,
        Err(err) => fallback_load_status(&err, runtime_version),
    }
}

pub fn save_daemon_status(status: &DaemonStatus) -> CoreResult<()> {
    let _ = crate::shm_status::publish_status_shm(status);
    let path = status_path();
    let text = toml::to_string_pretty(status)?;
    atomic_write(&path, &text)
}

pub fn update_daemon_status<F: FnOnce(&mut DaemonStatus)>(
    runtime_version: &str,
    f: F,
) -> CoreResult<()> {
    let _guard = STATUS_LOCK.lock();
    let mut st = load_daemon_status(runtime_version);
    f(&mut st);
    st.version = runtime_version.to_string();
    save_daemon_status(&st)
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
    hotkey_enabled: bool,
    scripts_enabled: bool,
    script_count: usize,
    monitor_count: usize,
    show_tray_icon: bool,
    autostart: bool,
    windows_major_hint: String,
}

pub fn export_anonymized_diagnostics(cfg: &Config, runtime_version: &str) -> CoreResult<PathBuf> {
    let st = load_daemon_status(runtime_version);
    let diag = AnonymizedDiagnostics {
        schema_version: cfg.schema_version,
        version: runtime_version.to_string(),
        language: cfg.language.clone(),
        schedule_mode: String::from(cfg.schedule_mode.as_str()),
        force_mode: format!("{:?}", cfg.force_mode),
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
        hotkey_enabled: cfg.hotkey_enabled,
        scripts_enabled: cfg.scripts_enabled,
        script_count: cfg.scripts.len(),
        monitor_count: st.detected_monitors.len(),
        show_tray_icon: cfg.show_tray_icon,
        autostart: cfg.autostart,
        windows_major_hint: std::env::consts::OS.to_string(),
    };
    let text = toml::to_string_pretty(&diag)?;
    let path = diagnostics_path();
    atomic_write(&path, &text)?;
    Ok(path)
}

#[cfg(feature = "schema")]
pub fn config_json_schema() -> serde_json::Value {
    let schema = schemars::schema_for!(Config);
    serde_json::to_value(schema).unwrap_or_else(|_| serde_json::json!({}))
}

fn merge_json_checked(
    target: &mut serde_json::Value,
    patch: &serde_json::Value,
    path: &str,
) -> CoreResult<()> {
    let (Some(dst), Some(src)) = (target.as_object_mut(), patch.as_object()) else {
        return Err(OcasumError::ConfigValidation(format!(
            "expected JSON object at '{path}'"
        )));
    };
    for (k, v) in src {
        let field_path = if path.is_empty() {
            k.clone()
        } else {
            format!("{path}.{k}")
        };
        let Some(existing) = dst.get_mut(k) else {
            return Err(OcasumError::ConfigValidation(format!(
                "unknown config field '{field_path}'"
            )));
        };
        if v.is_object() && existing.is_object() {
            merge_json_checked(existing, v, &field_path)?;
        } else {
            *existing = v.clone();
        }
    }
    Ok(())
}

pub fn validate_config_json_patch(current: &Config, patch: &serde_json::Value) -> CoreResult<Config> {
    if !patch.is_object() {
        return Err(OcasumError::ConfigValidation(String::from(
            "patch must be a JSON object",
        )));
    }
    let mut base = serde_json::to_value(current)
        .map_err(|e| OcasumError::ConfigValidation(e.to_string()))?;
    merge_json_checked(&mut base, patch, "")?;
    let next: Config = serde_json::from_value(base)
        .map_err(|e| OcasumError::ConfigValidation(e.to_string()))?;
    Ok(next.sanitized())
}
