use crate::color_wheel::{WheelPickerState, render_hsv_wheel};
use crate::cursor_preview::{cursor_arrow_preview, cursor_strip_preview};
use crate::hot_views::{self, HeaderProps};
use crate::hotkey_recorder::{HotkeyRecorder, RecorderEvent};
use crate::ipc;
use crate::palettes::{UiPalette, sync_gpui_component_theme};
use crate::tokens::{layout, radii, sizes, spacing};
use crate::updater::{UpdateCheckOutcome, UpdateEvent, UpdateStatus};
use gpui::{
    App, Bounds, Context, Entity, Focusable, MouseDownEvent, MouseMoveEvent, Pixels, SharedString,
    Subscription, Window, div, prelude::*, px, rgb,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::slider::{SliderEvent, SliderState};
use gpui_kit_assets::IconName;
use ocasum_core::adm_import::{
    AdmDetection, AdmImportSelection, AdmImportSummary, detect_adm_installation,
    disable_adm_background_and_autostart, import_adm_into_config, preview_adm_import,
};
use ocasum_core::config::{
    Config, DaemonStatus, HotkeyBinding, MonitorWallpaper, ServiceState, ThemeMode, WallpaperMode,
    app_data_dir, config_mtime, current_windows_mode, load_config, load_daemon_status, save_config,
};
use ocasum_core::win32::{list_cursor_schemes, sync_daemon_autostart, system_uses_24h_time};
use ocasum_core::{logger, telemetry};
use rfd::FileDialog;
use std::cell::Cell;
use foldhash::{HashMap, HashMapExt as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const LANGUAGES: [(&str, &str); 5] = [
    ("auto", "set.lang.auto"),
    ("en-US", "English"),
    ("zh-Hans", "简体中文"),
    ("ru", "Русский"),
    ("es", "Español"),
];

pub fn resolve_locale(setting: &str) -> &'static str {
    match setting {
        "en-US" => "en-US",
        "zh-Hans" => "zh-Hans",
        "ru" => "ru",
        "es" => "es",
        _ => match sys_locale::get_locale() {
            Some(sys) => {
                let low = sys.to_ascii_lowercase();
                if low.starts_with("zh") {
                    "zh-Hans"
                } else if low.starts_with("ru") {
                    "ru"
                } else if low.starts_with("es") {
                    "es"
                } else {
                    "en-US"
                }
            }
            None => "en-US",
        },
    }
}

pub fn apply_locale(setting: &str) {
    rust_i18n::set_locale(resolve_locale(setting));
}

pub fn language_display_label(code: &str) -> String {
    match code {
        "zh-Hans" => String::from("简体中文"),
        "ru" => String::from("Русский"),
        "es" => String::from("Español"),
        "en-US" => String::from("English"),
        _ => rust_i18n::t!("set.lang.auto").into_owned(),
    }
}

fn is_valid_uint(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_int(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    let rest = s.strip_prefix('-').unwrap_or(s);
    rest.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_float(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    let rest = s.strip_prefix('-').unwrap_or(s);
    let mut seen_dot = false;
    for b in rest.bytes() {
        if b == b'.' {
            if seen_dot {
                return false;
            }
            seen_dot = true;
        } else if !b.is_ascii_digit() {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavPage {
    Personalization,
    Conditions,
    Schedule,
    Hotkeys,
    Scripts,
    About,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    Toggle,
    ForceLight,
    ForceDark,
    ResetAuto,
    Postpone,
    PauseToggle,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 6] = [
        HotkeyAction::Toggle,
        HotkeyAction::ForceLight,
        HotkeyAction::ForceDark,
        HotkeyAction::ResetAuto,
        HotkeyAction::Postpone,
        HotkeyAction::PauseToggle,
    ];

    pub fn row_id(self) -> &'static str {
        match self {
            HotkeyAction::Toggle => "hk-row-toggle",
            HotkeyAction::ForceLight => "hk-row-light",
            HotkeyAction::ForceDark => "hk-row-dark",
            HotkeyAction::ResetAuto => "hk-row-reset-auto",
            HotkeyAction::Postpone => "hk-row-postpone",
            HotkeyAction::PauseToggle => "hk-row-pause-toggle",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            HotkeyAction::Toggle => "hk.toggle",
            HotkeyAction::ForceLight => "hk.force_light",
            HotkeyAction::ForceDark => "hk.force_dark",
            HotkeyAction::ResetAuto => "hk.reset_auto",
            HotkeyAction::Postpone => "hk.postpone",
            HotkeyAction::PauseToggle => "hk.pause_toggle",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            HotkeyAction::Toggle => IconName::Contrast,
            HotkeyAction::ForceLight => IconName::Sun,
            HotkeyAction::ForceDark => IconName::Moon,
            HotkeyAction::ResetAuto => IconName::RotateCcw,
            HotkeyAction::Postpone => IconName::Timer,
            HotkeyAction::PauseToggle => IconName::Pause,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingTarget {
    pub action: HotkeyAction,
    pub slot_index: Option<usize>,
}

type ColorChangeHandler = Rc<dyn Fn(String, bool, &mut App)>;

fn is_valid_hex_partial(s: &str) -> bool {
    let trimmed = s.trim();
    let rest = trimmed.strip_prefix('#').unwrap_or(trimmed);
    rest.len() <= 6 && rest.bytes().all(|b| b.is_ascii_hexdigit())
}

fn normalize_complete_hex(s: &str) -> Option<String> {
    let trimmed = s.trim();
    let rest = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if rest.len() == 6 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(rest.to_ascii_uppercase())
    } else if rest.len() == 3 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut out = String::with_capacity(6);
        for ch in rest.chars() {
            let up = ch.to_ascii_uppercase();
            out.push(up);
            out.push(up);
        }
        Some(out)
    } else {
        None
    }
}

pub struct ColorWheelView {
    id: SharedString,
    state: WheelPickerState,
    border_color: u32,
    text_color: u32,
    editing_hex: bool,
    hex_input: Option<Entity<InputState>>,
    _hex_sub: Option<Subscription>,
    on_change: ColorChangeHandler,
}

impl ColorWheelView {
    pub fn new(
        id: impl Into<SharedString>,
        hex: &str,
        border_color: u32,
        text_color: u32,
        on_change: impl Fn(String, bool, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            state: WheelPickerState::new(hex),
            border_color,
            text_color,
            editing_hex: false,
            hex_input: None,
            _hex_sub: None,
            on_change: Rc::new(on_change),
        }
    }

    pub fn sync(&mut self, hex: &str, border_color: u32, text_color: u32) {
        self.state.sync_from_hex(hex);
        self.border_color = border_color;
        self.text_color = text_color;
    }

    fn ensure_hex_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(existing) = self.hex_input.as_ref() {
            return existing.clone();
        }
        let initial = self.state.hsv.to_hex().trim_start_matches('#').to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial)
                .validate(|s, _| is_valid_hex_partial(s))
        });
        let sub = cx.subscribe_in(&input, window, |this, state, event, window, cx| match event {
            InputEvent::Change => {
                let raw = state.read(cx).value().to_string();
                let trimmed = raw.trim();
                let stripped = trimmed.strip_prefix('#').unwrap_or(trimmed);
                let upper = stripped.to_ascii_uppercase();
                if raw != upper {
                    state.update(cx, |s, cx| s.set_value(upper.clone(), window, cx));
                }
                if upper.len() == 6 && upper.bytes().all(|b| b.is_ascii_hexdigit()) {
                    let full = format!("#{upper}");
                    this.state.sync_from_hex(&full);
                    let cb = this.on_change.clone();
                    cb(full, false, cx);
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let raw = state.read(cx).value().to_string();
                if let Some(norm) = normalize_complete_hex(&raw) {
                    let full = format!("#{norm}");
                    this.state.sync_from_hex(&full);
                    if raw != norm {
                        state.update(cx, |s, cx| s.set_value(norm, window, cx));
                    }
                    let cb = this.on_change.clone();
                    cb(full, true, cx);
                } else {
                    let fallback = this.state.hsv.to_hex().trim_start_matches('#').to_string();
                    state.update(cx, |s, cx| s.set_value(fallback, window, cx));
                }
                this.editing_hex = false;
                cx.notify();
            }
            InputEvent::Focus => {}
        });
        self.hex_input = Some(input.clone());
        self._hex_sub = Some(sub);
        input
    }

    fn local_coords(&self, pos: gpui::Point<gpui::Pixels>) -> Option<(f32, f32)> {
        let bounds = self.state.bounds.get()?;
        let lx = f32::from(pos.x - bounds.origin.x);
        let ly = f32::from(pos.y - bounds.origin.y);
        Some((lx, ly))
    }

    fn handle_down(&mut self, ev: &MouseDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if let Some((lx, ly)) = self.local_coords(ev.position)
            && let Some(target) = self.state.hit_target(lx, ly)
        {
            self.editing_hex = false;
            self.state.dragging = Some(target);
            self.state.apply_drag(target, lx, ly);
            let hex = self.state.hsv.to_hex();
            let cb = self.on_change.clone();
            cb(hex, false, cx);
            cx.notify();
        }
    }

    fn handle_move(&mut self, ev: &MouseMoveEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.state.dragging
            && let Some((lx, ly)) = self.local_coords(ev.position)
        {
            self.state.apply_drag(target, lx, ly);
            let hex = self.state.hsv.to_hex();
            let cb = self.on_change.clone();
            cb(hex, false, cx);
            cx.notify();
        }
    }

    fn handle_release(&mut self, cx: &mut Context<Self>) {
        if self.state.dragging.take().is_some() {
            let hex = self.state.hsv.to_hex();
            let cb = self.on_change.clone();
            cb(hex, true, cx);
            cx.notify();
        }
    }
}

impl Render for ColorWheelView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hex_digits = self.state.hsv.to_hex().trim_start_matches('#').to_string();
        let preview_u32 = self.state.hsv.to_u32();
        let border_c = self.border_color;
        let text_c = self.text_color;
        let id = self.id.clone();

        let value_el = if self.editing_hex
            && let Some(input) = self.hex_input.as_ref()
        {
            div()
                .w(px(78.0))
                .flex_shrink_0()
                .child(Input::new(input).xsmall())
                .into_any_element()
        } else {
            let digits_for_edit = hex_digits.clone();
            div()
                .id(SharedString::from(format!("hex-btn:{id:?}")))
                .min_w(px(64.0))
                .px(px(spacing::SM))
                .py(px(spacing::XXS))
                .rounded(px(radii::SM))
                .border_1()
                .border_color(rgb(border_c))
                .cursor_text()
                .text_left()
                .text_xs()
                .text_color(rgb(text_c))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let input = this.ensure_hex_input(window, cx);
                    input.update(cx, |s, cx| s.set_value(digits_for_edit.clone(), window, cx));
                    this.editing_hex = true;
                    let fh = input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                }))
                .child(hex_digits)
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(spacing::MD))
            .child(render_hsv_wheel(
                id,
                &self.state,
                border_c,
                cx,
                Self::handle_down,
                Self::handle_move,
                Self::handle_release,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_start()
                    .gap(px(spacing::SM))
                    .child(
                        div()
                            .size(px(sizes::SWATCH_SM))
                            .rounded(px(radii::SM))
                            .bg(rgb(preview_u32))
                            .border_1()
                            .border_color(rgb(border_c)),
                    )
                    .child(div().text_xs().text_color(rgb(text_c)).child("#"))
                    .child(value_el),
            )
    }
}

pub struct NumericInputs {
    pub light_hour: Entity<InputState>,
    pub light_minute: Entity<InputState>,
    pub dark_hour: Entity<InputState>,
    pub dark_minute: Entity<InputState>,
    pub postpone_hours: Entity<InputState>,
    pub postpone_minutes: Entity<InputState>,
    pub idle_threshold_min: Entity<InputState>,
    pub notify_grace_min: Entity<InputState>,
    pub taskbar_delay_ms: Entity<InputState>,
    pub gpu_threshold_percent: Entity<InputState>,
    pub gpu_sample_secs: Entity<InputState>,
    pub als_lux_threshold: Entity<InputState>,
    pub ac_resume_delay_secs: Entity<InputState>,
    pub sunrise_offset_min: Entity<InputState>,
    pub sunset_offset_min: Entity<InputState>,
    pub latitude: Entity<InputState>,
    pub longitude: Entity<InputState>,
    pub pin_hour: Entity<InputState>,
    pub pin_minute: Entity<InputState>,
    pub script_timeouts: Vec<Entity<InputState>>,
}

pub struct DisplaySliders {
    pub temp_light: Entity<SliderState>,
    pub temp_dark: Entity<SliderState>,
    pub br_light: Entity<SliderState>,
    pub br_dark: Entity<SliderState>,
    pub pin_temp: Entity<SliderState>,
    pub pin_br: Entity<SliderState>,
    pub hdr_preview: Entity<SliderState>,
    pub hdr_light: HashMap<String, Entity<SliderState>>,
    pub hdr_dark: HashMap<String, Entity<SliderState>>,
    pub hdr_pin: HashMap<String, Entity<SliderState>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditField {
    LightHour,
    LightMinute,
    DarkHour,
    DarkMinute,
    PostponeHours,
    PostponeMinutes,
    IdleMin,
    NotifyGraceMin,
    TaskbarDelayMs,
    GpuThreshold,
    GpuSampleSecs,
    AlsLux,
    AcResumeDelay,
    SunriseOffset,
    SunsetOffset,
    Latitude,
    Longitude,
    PinHour,
    PinMinute,
    ScriptTimeout(usize),
}

pub struct AdmImportUiState {
    pub detected_once: bool,
    pub detection: AdmDetection,
    pub selection: AdmImportSelection,
    pub preview: Option<AdmImportSummary>,
    pub notice: Option<String>,
    pub notice_is_error: bool,
}

impl Default for AdmImportUiState {
    fn default() -> Self {
        Self {
            detected_once: false,
            detection: AdmDetection {
                config_dir: None,
                config_file: None,
                scripts_file: None,
                location_file: None,
                app_exe: None,
                icon_preview_bmp: None,
                adm_task_active: false,
                adm_autostart_active: false,
            },
            selection: AdmImportSelection::default(),
            preview: None,
            notice: None,
            notice_is_error: false,
        }
    }
}

pub struct OcasumApp {
    pub(crate) cfg: Config,
    pub(crate) mode: ThemeMode,
    pub(crate) page: NavPage,
    pub(crate) service_state: ServiceState,
    pub(crate) service_ram_mb: Option<f64>,
    pub(crate) daemon_status: DaemonStatus,
    pub(crate) cursor_schemes: Vec<String>,
    pub(crate) cursor_strip_cache: HashMap<(String, bool), PathBuf>,
    pub(crate) cursor_arrow_cache: HashMap<String, PathBuf>,
    pub(crate) hovered_hotkey_row: Option<HotkeyAction>,
    pub(crate) recording_target: Option<RecordingTarget>,
    pub(crate) recording_modifiers: u32,
    pub(crate) recorder: Option<HotkeyRecorder>,
    pub(crate) diag_notice: Option<String>,
    pub(crate) show_uninstall_modal: bool,
    pub(crate) show_adm_import_modal: bool,
    pub(crate) selected_display_step: Option<usize>,
    pub(crate) dragging_pin_idx: Option<usize>,
    pub(crate) timeline_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) use_24h_time: bool,
    pub(crate) ac_delay_unit: crate::numeric_input::DurationUnit,
    pub(crate) script_timeout_units: HashMap<usize, crate::numeric_input::DurationUnit>,
    pub(crate) last_config_mtime: Option<SystemTime>,
    pub(crate) last_status_shm_seq: Option<u64>,
    pub(crate) pending_input_sync: bool,
    pub(crate) update_status: UpdateStatus,
    pub(crate) update_rx: Option<Receiver<UpdateEvent>>,
    pub(crate) editing_field: Option<EditField>,
    pub(crate) inputs: NumericInputs,
    pub(crate) display_sliders: DisplaySliders,
    _input_subs: Vec<Subscription>,
    _slider_subs: Vec<Subscription>,
    _script_subs: Vec<Subscription>,
    _hdr_subs: Vec<Subscription>,
    pub(crate) accent_wheel_light: Entity<ColorWheelView>,
    pub(crate) accent_wheel_dark: Entity<ColorWheelView>,
    pub(crate) solid_wheel_light: Entity<ColorWheelView>,
    pub(crate) solid_wheel_dark: Entity<ColorWheelView>,
    pub(crate) adm: AdmImportUiState,
    pub(crate) started_at: Instant,
    pub(crate) mem_log_enabled: bool,
    pub(crate) mem_interval_secs: u64,
    pub(crate) last_mem_sample: Instant,
    pub(crate) last_live_slider_sync: Instant,
    pub(crate) control_rx: Option<std::sync::mpsc::Receiver<crate::control_server::UiPendingControl>>,
    pub(crate) control_hub: Option<ocasum_core::control::EventHub>,
    #[cfg(debug_assertions)]
    pub(crate) dev_menu_open: bool,
}

fn make_uint_input(
    initial: String,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial)
            .validate(|s, _| is_valid_uint(s))
    })
}

fn make_int_input(
    initial: String,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial)
            .validate(|s, _| is_valid_int(s))
    })
}

const MIRED_MIN: f32 = 1_000_000.0 / 6500.0;
const MIRED_MAX: f32 = 1_000_000.0 / 1200.0;
const TEMP_SLIDER_MAX: f32 = 1000.0;

pub(crate) fn kelvin_to_slider(kelvin: u16) -> f32 {
    let k = kelvin.clamp(1200, 6500) as f32;
    let mired = 1_000_000.0 / k;
    ((mired - MIRED_MIN) / (MIRED_MAX - MIRED_MIN) * TEMP_SLIDER_MAX)
        .clamp(0.0, TEMP_SLIDER_MAX)
}

pub(crate) fn slider_to_kelvin(val: f32) -> u16 {
    let t = (val.clamp(0.0, TEMP_SLIDER_MAX)) / TEMP_SLIDER_MAX;
    let mired = MIRED_MIN + t * (MIRED_MAX - MIRED_MIN);
    let raw_k = (1_000_000.0 / mired).clamp(1200.0, 6500.0);
    ((raw_k / 50.0).round() * 50.0).clamp(1200.0, 6500.0) as u16
}

#[cfg(test)]
mod temp_slider_tests {
    use super::*;

    #[test]
    fn mired_slider_endpoints_and_midpoint() {
        assert!((kelvin_to_slider(6500) - 0.0).abs() < 1e-3);
        assert!((kelvin_to_slider(1200) - 1000.0).abs() < 1e-3);
        assert_eq!(slider_to_kelvin(0.0), 6500);
        assert_eq!(slider_to_kelvin(1000.0), 1200);
        let mid = slider_to_kelvin(500.0);
        assert!((1950..=2100).contains(&mid), "unexpected midpoint {mid}");
        let mut prev = 0.0;
        for k in (1200..=6500).rev().step_by(50) {
            let s = kelvin_to_slider(k);
            assert!(s >= prev);
            prev = s;
            let back = slider_to_kelvin(s);
            assert!(back.abs_diff(k) <= 50);
        }
    }
}

fn make_slider(
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    cx: &mut Context<OcasumApp>,
) -> Entity<SliderState> {
    cx.new(|_| {
        SliderState::new()
            .min(min)
            .max(max)
            .step(step)
            .default_value(value.clamp(min, max))
    })
}

fn make_float_input(
    initial: String,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial)
            .validate(|s, _| is_valid_float(s))
    })
}

fn bind_hour_field(
    entity: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
    getter: fn(&Config) -> u8,
    setter: fn(&mut Config, u8),
) -> Subscription {
    cx.subscribe_in(entity, window, move |this, state, event, window, cx| {
        let mode = crate::numeric_input::TimeClockMode::from_bool(this.use_24h_time);
        let cur = getter(&this.cfg);
        match event {
            InputEvent::Change => {
                let txt = state.read(cx).value();
                match crate::numeric_input::clamp_hour_live(txt.as_ref(), mode, cur) {
                    crate::numeric_input::LiveClamp::Incomplete => {}
                    crate::numeric_input::LiveClamp::Valid(h24) => {
                        if h24 != cur {
                            setter(&mut this.cfg, h24);
                            this.persist_and_sync();
                            cx.notify();
                        }
                    }
                    crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                        if txt.as_ref() != rewritten {
                            state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                        }
                        if value != cur {
                            setter(&mut this.cfg, value);
                            this.persist_and_sync();
                        }
                        cx.notify();
                    }
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let txt = state.read(cx).value();
                let (h24, formatted) = crate::numeric_input::commit_hour(txt.as_ref(), mode, cur);
                if txt.as_ref() != formatted {
                    state.update(cx, |s, cx| s.set_value(formatted, window, cx));
                }
                if h24 != cur {
                    setter(&mut this.cfg, h24);
                    this.persist_and_sync();
                }
                this.editing_field = None;
                cx.notify();
            }
            InputEvent::Focus => {}
        }
    })
}

fn bind_u32_field(
    entity: &Entity<InputState>,
    bounds: (u32, u32, bool),
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
    getter: fn(&Config) -> u32,
    setter: fn(&mut Config, u32),
) -> Subscription {
    let (min, max, pad2) = bounds;
    cx.subscribe_in(entity, window, move |this, state, event, window, cx| match event {
        InputEvent::Change => {
            let txt = state.read(cx).value();
            match crate::numeric_input::clamp_uint_live(txt.as_ref(), min, max) {
                crate::numeric_input::LiveClamp::Incomplete => {}
                crate::numeric_input::LiveClamp::Valid(val) => {
                    if getter(&this.cfg) != val {
                        setter(&mut this.cfg, val);
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
                crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                    if txt.as_ref() != rewritten {
                        state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                    }
                    if getter(&this.cfg) != value {
                        setter(&mut this.cfg, value);
                        this.persist_and_sync();
                    }
                    cx.notify();
                }
            }
        }
        InputEvent::PressEnter { .. } | InputEvent::Blur => {
            let txt = state.read(cx).value();
            let val = txt
                .trim()
                .parse::<u32>()
                .unwrap_or_else(|_| getter(&this.cfg))
                .clamp(min, max);
            let formatted = if pad2 {
                format!("{val:02}")
            } else {
                val.to_string()
            };
            if txt.as_ref() != formatted {
                state.update(cx, |s, cx| s.set_value(formatted, window, cx));
            }
            if getter(&this.cfg) != val {
                setter(&mut this.cfg, val);
                this.persist_and_sync();
            }
            this.editing_field = None;
            cx.notify();
        }
        InputEvent::Focus => {}
    })
}

fn bind_i32_field(
    entity: &Entity<InputState>,
    min: i32,
    max: i32,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
    getter: fn(&Config) -> i32,
    setter: fn(&mut Config, i32),
) -> Subscription {
    cx.subscribe_in(entity, window, move |this, state, event, window, cx| match event {
        InputEvent::Change => {
            let txt = state.read(cx).value();
            match crate::numeric_input::clamp_int_live(txt.as_ref(), min, max) {
                crate::numeric_input::LiveClamp::Incomplete => {}
                crate::numeric_input::LiveClamp::Valid(val) => {
                    if getter(&this.cfg) != val {
                        setter(&mut this.cfg, val);
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
                crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                    if txt.as_ref() != rewritten {
                        state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                    }
                    if getter(&this.cfg) != value {
                        setter(&mut this.cfg, value);
                        this.persist_and_sync();
                    }
                    cx.notify();
                }
            }
        }
        InputEvent::PressEnter { .. } | InputEvent::Blur => {
            let txt = state.read(cx).value();
            let val = txt
                .trim()
                .parse::<i32>()
                .unwrap_or_else(|_| getter(&this.cfg))
                .clamp(min, max);
            let formatted = val.to_string();
            if txt.as_ref() != formatted {
                state.update(cx, |s, cx| s.set_value(formatted, window, cx));
            }
            if getter(&this.cfg) != val {
                setter(&mut this.cfg, val);
                this.persist_and_sync();
            }
            this.editing_field = None;
            cx.notify();
        }
        InputEvent::Focus => {}
    })
}

fn bind_f64_field(
    entity: &Entity<InputState>,
    min: f64,
    max: f64,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
    getter: fn(&Config) -> f64,
    setter: fn(&mut Config, f64),
) -> Subscription {
    cx.subscribe_in(entity, window, move |this, state, event, window, cx| match event {
        InputEvent::Change => {
            let txt = state.read(cx).value();
            match crate::numeric_input::clamp_float_live(txt.as_ref(), min, max) {
                crate::numeric_input::LiveClamp::Incomplete => {}
                crate::numeric_input::LiveClamp::Valid(val) => {
                    if (getter(&this.cfg) - val).abs() > 1e-6 {
                        setter(&mut this.cfg, val);
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
                crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                    if txt.as_ref() != rewritten {
                        state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                    }
                    if (getter(&this.cfg) - value).abs() > 1e-6 {
                        setter(&mut this.cfg, value);
                        this.persist_and_sync();
                    }
                    cx.notify();
                }
            }
        }
        InputEvent::PressEnter { .. } | InputEvent::Blur => {
            let txt = state.read(cx).value();
            let raw = txt
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .unwrap_or_else(|| getter(&this.cfg));
            let val = raw.clamp(min, max);
            let formatted = format!("{val:.2}");
            if txt.as_ref() != formatted {
                state.update(cx, |s, cx| s.set_value(formatted, window, cx));
            }
            if (getter(&this.cfg) - val).abs() > 1e-6 {
                setter(&mut this.cfg, val);
                this.persist_and_sync();
            }
            this.editing_field = None;
            cx.notify();
        }
        InputEvent::Focus => {}
    })
}

fn detect_from_custom_path(path: &Path) -> AdmDetection {
    let is_file = path.is_file();
    let dir = if is_file {
        path.parent().map(PathBuf::from)
    } else {
        Some(path.to_path_buf())
    };
    let config_file = if is_file {
        Some(path.to_path_buf())
    } else {
        dir.as_ref().and_then(|d| {
            let primary = d.join("config.yaml");
            if primary.exists() {
                Some(primary)
            } else {
                let backup = d.join("config_backup.yaml");
                backup.exists().then_some(backup)
            }
        })
    };
    let scripts_file = dir.as_ref().map(|d| d.join("scripts.yaml")).filter(|p| p.exists());
    let location_file = dir
        .as_ref()
        .map(|d| d.join("location_data.yaml"))
        .filter(|p| p.exists());
    let mut base = detect_adm_installation(&app_data_dir());
    base.config_dir = dir;
    base.config_file = config_file;
    base.scripts_file = scripts_file;
    base.location_file = location_file;
    base
}

impl OcasumApp {
    pub fn new(
        started_at: Instant,
        mem_log_enabled: bool,
        mem_interval_secs: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let cfg = load_config();
        apply_locale(&cfg.language);
        let mode = current_windows_mode();
        sync_gpui_component_theme(mode, cx);
        let pal = UiPalette::resolve(mode);

        let initial_running = ipc::is_daemon_running();
        let should_autostart = !cfg.paused && !initial_running;
        let service_state = ServiceState::derive(cfg.paused, initial_running, should_autostart);
        let service_ram_mb = if initial_running {
            ipc::daemon_ram_mb()
        } else {
            None
        };
        let daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
        let cursor_schemes = list_cursor_schemes();
        let mut cursor_strip_cache = HashMap::new();
        let mut cursor_arrow_cache = HashMap::new();

        for scheme in &cursor_schemes {
            if let Some(p) = cursor_arrow_preview(scheme) {
                cursor_arrow_cache.insert(scheme.clone(), p);
            }
        }
        if let Some(p) = cursor_strip_preview(&cfg.light_cursor_scheme, true) {
            cursor_strip_cache.insert((cfg.light_cursor_scheme.clone(), true), p);
        }
        if let Some(p) = cursor_strip_preview(&cfg.dark_cursor_scheme, false) {
            cursor_strip_cache.insert((cfg.dark_cursor_scheme.clone(), false), p);
        }

        let init_pin_idx = if cfg.display_steps.is_empty() {
            None
        } else {
            Some(0)
        };
        let init_pin = init_pin_idx.and_then(|i| cfg.display_steps.get(i));
        let init_pin_h = init_pin.map(|s| s.hour).unwrap_or(21);
        let init_pin_m = init_pin.map(|s| s.minute).unwrap_or(0);
        let init_pin_k = init_pin.map(|s| s.kelvin).unwrap_or(3400);
        let init_pin_b = init_pin.map(|s| s.brightness).unwrap_or(50);

        let init_use_24h = system_uses_24h_time();
        let init_clock = crate::numeric_input::TimeClockMode::from_bool(init_use_24h);
        let inputs = NumericInputs {
            light_hour: make_uint_input(
                crate::numeric_input::format_hour_for_input(cfg.light_hour, init_clock),
                window,
                cx,
            ),
            light_minute: make_uint_input(format!("{:02}", cfg.light_minute), window, cx),
            dark_hour: make_uint_input(
                crate::numeric_input::format_hour_for_input(cfg.dark_hour, init_clock),
                window,
                cx,
            ),
            dark_minute: make_uint_input(format!("{:02}", cfg.dark_minute), window, cx),
            postpone_hours: make_uint_input(cfg.postpone_hours.to_string(), window, cx),
            postpone_minutes: make_uint_input(cfg.postpone_minutes.to_string(), window, cx),
            idle_threshold_min: make_uint_input(cfg.idle_threshold_min.to_string(), window, cx),
            notify_grace_min: make_uint_input(cfg.notify_grace_min.to_string(), window, cx),
            taskbar_delay_ms: make_uint_input(cfg.taskbar_switch_delay_ms.to_string(), window, cx),
            gpu_threshold_percent: make_uint_input(
                cfg.gpu_threshold_percent.to_string(),
                window,
                cx,
            ),
            gpu_sample_secs: make_uint_input(cfg.gpu_sample_secs.to_string(), window, cx),
            als_lux_threshold: make_uint_input(cfg.als_lux_threshold.to_string(), window, cx),
            ac_resume_delay_secs: make_uint_input(cfg.ac_resume_delay_secs.to_string(), window, cx),
            sunrise_offset_min: make_int_input(cfg.sunrise_offset_min.to_string(), window, cx),
            sunset_offset_min: make_int_input(cfg.sunset_offset_min.to_string(), window, cx),
            latitude: make_float_input(format!("{:.2}", cfg.latitude), window, cx),
            longitude: make_float_input(format!("{:.2}", cfg.longitude), window, cx),
            pin_hour: make_uint_input(
                crate::numeric_input::format_hour_for_input(init_pin_h, init_clock),
                window,
                cx,
            ),
            pin_minute: make_uint_input(format!("{init_pin_m:02}"), window, cx),
            script_timeouts: Vec::new(),
        };

        let display_sliders = DisplaySliders {
            temp_light: make_slider(
                0.0,
                TEMP_SLIDER_MAX,
                1.0,
                kelvin_to_slider(cfg.light_night_light_kelvin),
                cx,
            ),
            temp_dark: make_slider(
                0.0,
                TEMP_SLIDER_MAX,
                1.0,
                kelvin_to_slider(cfg.dark_night_light_kelvin),
                cx,
            ),
            br_light: make_slider(0.0, 100.0, 1.0, cfg.light_brightness as f32, cx),
            br_dark: make_slider(0.0, 100.0, 1.0, cfg.dark_brightness as f32, cx),
            pin_temp: make_slider(0.0, TEMP_SLIDER_MAX, 1.0, kelvin_to_slider(init_pin_k), cx),
            pin_br: make_slider(0.0, 100.0, 1.0, init_pin_b as f32, cx),
            hdr_preview: make_slider(80.0, 480.0, 4.0, 200.0, cx),
            hdr_light: HashMap::new(),
            hdr_dark: HashMap::new(),
            hdr_pin: HashMap::new(),
        };

        let slider_subs = vec![
            cx.subscribe(&display_sliders.temp_light, |this, _, event: &SliderEvent, cx| {
                match event {
                    SliderEvent::Change(v) => {
                        let k = slider_to_kelvin(v.end());
                        this.cfg.light_night_light_kelvin = k;
                        if this.cfg.switch_display
                            && !this.cfg.display_advanced_enabled
                            && this.mode == ThemeMode::Light
                            && this.cfg.light_night_light_on
                        {
                            this.daemon_status.current_night_light_on = Some(true);
                            this.daemon_status.current_night_light_kelvin = Some(k);
                        }
                        this.persist_and_sync_throttled();
                        cx.notify();
                    }
                    SliderEvent::Release(v) => {
                        let k = slider_to_kelvin(v.end());
                        this.cfg.light_night_light_kelvin = k;
                        if this.cfg.switch_display
                            && !this.cfg.display_advanced_enabled
                            && this.mode == ThemeMode::Light
                            && this.cfg.light_night_light_on
                        {
                            this.daemon_status.current_night_light_on = Some(true);
                            this.daemon_status.current_night_light_kelvin = Some(k);
                        }
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
            }),
            cx.subscribe(&display_sliders.temp_dark, |this, _, event: &SliderEvent, cx| {
                match event {
                    SliderEvent::Change(v) => {
                        let k = slider_to_kelvin(v.end());
                        this.cfg.dark_night_light_kelvin = k;
                        if this.cfg.switch_display
                            && !this.cfg.display_advanced_enabled
                            && this.mode == ThemeMode::Dark
                            && this.cfg.dark_night_light_on
                        {
                            this.daemon_status.current_night_light_on = Some(true);
                            this.daemon_status.current_night_light_kelvin = Some(k);
                        }
                        this.persist_and_sync_throttled();
                        cx.notify();
                    }
                    SliderEvent::Release(v) => {
                        let k = slider_to_kelvin(v.end());
                        this.cfg.dark_night_light_kelvin = k;
                        if this.cfg.switch_display
                            && !this.cfg.display_advanced_enabled
                            && this.mode == ThemeMode::Dark
                            && this.cfg.dark_night_light_on
                        {
                            this.daemon_status.current_night_light_on = Some(true);
                            this.daemon_status.current_night_light_kelvin = Some(k);
                        }
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
            }),
            cx.subscribe(&display_sliders.br_light, |this, _, event: &SliderEvent, cx| {
                match event {
                    SliderEvent::Change(v) => {
                        this.cfg.light_brightness = v.end().round().clamp(0.0, 100.0) as u8;
                        this.persist_and_sync_throttled();
                        cx.notify();
                    }
                    SliderEvent::Release(v) => {
                        this.cfg.light_brightness = v.end().round().clamp(0.0, 100.0) as u8;
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
            }),
            cx.subscribe(&display_sliders.br_dark, |this, _, event: &SliderEvent, cx| {
                match event {
                    SliderEvent::Change(v) => {
                        this.cfg.dark_brightness = v.end().round().clamp(0.0, 100.0) as u8;
                        this.persist_and_sync_throttled();
                        cx.notify();
                    }
                    SliderEvent::Release(v) => {
                        this.cfg.dark_brightness = v.end().round().clamp(0.0, 100.0) as u8;
                        this.persist_and_sync();
                        cx.notify();
                    }
                }
            }),
            cx.subscribe(&display_sliders.pin_temp, |this, _, event: &SliderEvent, cx| {
                if let Some(idx) = this.selected_display_step
                    && let Some(step) = this.cfg.display_steps.get_mut(idx)
                {
                    match event {
                        SliderEvent::Change(v) => {
                            step.kelvin = slider_to_kelvin(v.end());
                            this.persist_and_sync_throttled();
                            cx.notify();
                        }
                        SliderEvent::Release(v) => {
                            step.kelvin = slider_to_kelvin(v.end());
                            this.persist_and_sync();
                            cx.notify();
                        }
                    }
                }
            }),
            cx.subscribe(&display_sliders.pin_br, |this, _, event: &SliderEvent, cx| {
                if let Some(idx) = this.selected_display_step
                    && let Some(step) = this.cfg.display_steps.get_mut(idx)
                {
                    match event {
                        SliderEvent::Change(v) => {
                            step.brightness = v.end().round().clamp(0.0, 100.0) as u8;
                            this.persist_and_sync_throttled();
                            cx.notify();
                        }
                        SliderEvent::Release(v) => {
                            step.brightness = v.end().round().clamp(0.0, 100.0) as u8;
                            this.persist_and_sync();
                            cx.notify();
                        }
                    }
                }
            }),
        ];

        let input_subs = vec![
            bind_hour_field(
                &inputs.light_hour,
                window,
                cx,
                |c| c.light_hour,
                |c, v| c.light_hour = v,
            ),
            bind_u32_field(
                &inputs.light_minute,
                (0, 59, true),
                window,
                cx,
                |c| c.light_minute as u32,
                |c, v| c.light_minute = v as u8,
            ),
            bind_hour_field(
                &inputs.dark_hour,
                window,
                cx,
                |c| c.dark_hour,
                |c, v| c.dark_hour = v,
            ),
            bind_u32_field(
                &inputs.dark_minute,
                (0, 59, true),
                window,
                cx,
                |c| c.dark_minute as u32,
                |c, v| c.dark_minute = v as u8,
            ),
            bind_u32_field(
                &inputs.postpone_hours,
                (0, 23, false),
                window,
                cx,
                |c| c.postpone_hours,
                |c, v| c.postpone_hours = v,
            ),
            bind_u32_field(
                &inputs.postpone_minutes,
                (0, 59, false),
                window,
                cx,
                |c| c.postpone_minutes,
                |c, v| c.postpone_minutes = v,
            ),
            bind_u32_field(
                &inputs.idle_threshold_min,
                (1, 120, false),
                window,
                cx,
                |c| c.idle_threshold_min,
                |c, v| c.idle_threshold_min = v,
            ),
            bind_u32_field(
                &inputs.notify_grace_min,
                (1, 60, false),
                window,
                cx,
                |c| c.notify_grace_min,
                |c, v| c.notify_grace_min = v,
            ),
            bind_u32_field(
                &inputs.taskbar_delay_ms,
                (0, 10000, false),
                window,
                cx,
                |c| c.taskbar_switch_delay_ms,
                |c, v| c.taskbar_switch_delay_ms = v,
            ),
            bind_u32_field(
                &inputs.gpu_threshold_percent,
                (1, 100, false),
                window,
                cx,
                |c| c.gpu_threshold_percent,
                |c, v| c.gpu_threshold_percent = v,
            ),
            bind_u32_field(
                &inputs.gpu_sample_secs,
                (1, 60, false),
                window,
                cx,
                |c| c.gpu_sample_secs,
                |c, v| c.gpu_sample_secs = v,
            ),
            bind_u32_field(
                &inputs.als_lux_threshold,
                (1, 2000, false),
                window,
                cx,
                |c| c.als_lux_threshold,
                |c, v| c.als_lux_threshold = v,
            ),
            cx.subscribe_in(&inputs.ac_resume_delay_secs, window, |this, state, event, window, cx| {
                let u = this.ac_delay_unit;
                let min_d = u.min_display(0);
                let max_d = u.max_display(300);
                match event {
                    InputEvent::Change => {
                        let txt = state.read(cx).value();
                        match crate::numeric_input::clamp_uint_live(txt.as_ref(), min_d, max_d) {
                            crate::numeric_input::LiveClamp::Incomplete => {}
                            crate::numeric_input::LiveClamp::Valid(val) => {
                                let secs = u.to_seconds(val).min(300);
                                if this.cfg.ac_resume_delay_secs != secs {
                                    this.cfg.ac_resume_delay_secs = secs;
                                    this.persist_and_sync();
                                    cx.notify();
                                }
                            }
                            crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                                if txt.as_ref() != rewritten {
                                    state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                                }
                                let secs = u.to_seconds(value).min(300);
                                if this.cfg.ac_resume_delay_secs != secs {
                                    this.cfg.ac_resume_delay_secs = secs;
                                    this.persist_and_sync();
                                }
                                cx.notify();
                            }
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        let txt = state.read(cx).value();
                        let fallback = u.display_value(this.cfg.ac_resume_delay_secs);
                        let val = txt
                            .trim()
                            .parse::<u32>()
                            .unwrap_or(fallback)
                            .clamp(min_d, max_d);
                        let formatted = val.to_string();
                        if txt.as_ref() != formatted {
                            state.update(cx, |s, cx| s.set_value(formatted, window, cx));
                        }
                        let secs = u.to_seconds(val).min(300);
                        if this.cfg.ac_resume_delay_secs != secs {
                            this.cfg.ac_resume_delay_secs = secs;
                            this.persist_and_sync();
                        }
                        this.editing_field = None;
                        cx.notify();
                    }
                    InputEvent::Focus => {}
                }
            }),
            bind_i32_field(
                &inputs.sunrise_offset_min,
                -120,
                120,
                window,
                cx,
                |c| c.sunrise_offset_min,
                |c, v| c.sunrise_offset_min = v,
            ),
            bind_i32_field(
                &inputs.sunset_offset_min,
                -120,
                120,
                window,
                cx,
                |c| c.sunset_offset_min,
                |c, v| c.sunset_offset_min = v,
            ),
            bind_f64_field(
                &inputs.latitude,
                -90.0,
                90.0,
                window,
                cx,
                |c| c.latitude,
                |c, v| c.latitude = v,
            ),
            bind_f64_field(
                &inputs.longitude,
                -180.0,
                180.0,
                window,
                cx,
                |c| c.longitude,
                |c, v| c.longitude = v,
            ),
            cx.subscribe_in(&inputs.pin_hour, window, |this, state, event, window, cx| {
                let Some(idx) = this.selected_display_step else {
                    return;
                };
                let mode = crate::numeric_input::TimeClockMode::from_bool(this.use_24h_time);
                let cur = this
                    .cfg
                    .display_steps
                    .get(idx)
                    .map(|s| s.hour)
                    .unwrap_or(0);
                match event {
                    InputEvent::Change => {
                        let txt = state.read(cx).value();
                        match crate::numeric_input::clamp_hour_live(txt.as_ref(), mode, cur) {
                            crate::numeric_input::LiveClamp::Incomplete => {}
                            crate::numeric_input::LiveClamp::Valid(h24) => {
                                if let Some(step) = this.cfg.display_steps.get_mut(idx)
                                    && step.hour != h24
                                {
                                    step.hour = h24;
                                    this.persist_and_sync();
                                    cx.notify();
                                }
                            }
                            crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                                if txt.as_ref() != rewritten {
                                    state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                                }
                                if let Some(step) = this.cfg.display_steps.get_mut(idx)
                                    && step.hour != value
                                {
                                    step.hour = value;
                                    this.persist_and_sync();
                                }
                                cx.notify();
                            }
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        let txt = state.read(cx).value();
                        let (h24, formatted) =
                            crate::numeric_input::commit_hour(txt.as_ref(), mode, cur);
                        if txt.as_ref() != formatted {
                            state.update(cx, |s, cx| s.set_value(formatted, window, cx));
                        }
                        if let Some(step) = this.cfg.display_steps.get_mut(idx)
                            && step.hour != h24
                        {
                            step.hour = h24;
                            this.persist_and_sync();
                        }
                        this.editing_field = None;
                        cx.notify();
                    }
                    InputEvent::Focus => {}
                }
            }),
            cx.subscribe_in(&inputs.pin_minute, window, |this, state, event, window, cx| {
                let Some(idx) = this.selected_display_step else {
                    return;
                };
                match event {
                    InputEvent::Change => {
                        let txt = state.read(cx).value();
                        match crate::numeric_input::clamp_uint_live(txt.as_ref(), 0, 59) {
                            crate::numeric_input::LiveClamp::Incomplete => {}
                            crate::numeric_input::LiveClamp::Valid(val) => {
                                if let Some(step) = this.cfg.display_steps.get_mut(idx)
                                    && step.minute != val as u8
                                {
                                    step.minute = val as u8;
                                    this.persist_and_sync();
                                    cx.notify();
                                }
                            }
                            crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                                if txt.as_ref() != rewritten {
                                    state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                                }
                                if let Some(step) = this.cfg.display_steps.get_mut(idx)
                                    && step.minute != value as u8
                                {
                                    step.minute = value as u8;
                                    this.persist_and_sync();
                                }
                                cx.notify();
                            }
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        let txt = state.read(cx).value();
                        let fallback = this
                            .cfg
                            .display_steps
                            .get(idx)
                            .map(|s| s.minute)
                            .unwrap_or(0);
                        let val = txt
                            .trim()
                            .parse::<u32>()
                            .unwrap_or(fallback as u32)
                            .min(59) as u8;
                        let formatted = format!("{val:02}");
                        if txt.as_ref() != formatted {
                            state.update(cx, |s, cx| s.set_value(formatted, window, cx));
                        }
                        if let Some(step) = this.cfg.display_steps.get_mut(idx)
                            && step.minute != val
                        {
                            step.minute = val;
                            this.persist_and_sync();
                        }
                        this.editing_field = None;
                        cx.notify();
                    }
                    InputEvent::Focus => {}
                }
            }),
        ];

        let weak_al = cx.weak_entity();
        let accent_wheel_light = cx.new(|_| {
            ColorWheelView::new(
                "accent-wheel-light",
                &cfg.light_accent_hex,
                pal.border,
                pal.text,
                move |hex, commit, cx| {
                    let _ = weak_al.update(cx, |app, cx| {
                        app.cfg.light_accent_hex = hex;
                        app.cfg.light_auto_accent = false;
                        if commit {
                            app.persist_and_sync();
                        }
                        cx.notify();
                    });
                },
            )
        });
        let weak_ad = cx.weak_entity();
        let accent_wheel_dark = cx.new(|_| {
            ColorWheelView::new(
                "accent-wheel-dark",
                &cfg.dark_accent_hex,
                pal.border,
                pal.text,
                move |hex, commit, cx| {
                    let _ = weak_ad.update(cx, |app, cx| {
                        app.cfg.dark_accent_hex = hex;
                        app.cfg.dark_auto_accent = false;
                        if commit {
                            app.persist_and_sync();
                        }
                        cx.notify();
                    });
                },
            )
        });
        let weak_sl = cx.weak_entity();
        let solid_wheel_light = cx.new(|_| {
            ColorWheelView::new(
                "solid-wheel-light",
                &cfg.light_wallpaper_slot.solid_color,
                pal.border,
                pal.text,
                move |hex, commit, cx| {
                    let _ = weak_sl.update(cx, |app, cx| {
                        app.cfg.light_wallpaper_slot.solid_color = hex;
                        if commit {
                            app.persist_and_sync();
                        }
                        cx.notify();
                    });
                },
            )
        });
        let weak_sd = cx.weak_entity();
        let solid_wheel_dark = cx.new(|_| {
            ColorWheelView::new(
                "solid-wheel-dark",
                &cfg.dark_wallpaper_slot.solid_color,
                pal.border,
                pal.text,
                move |hex, commit, cx| {
                    let _ = weak_sd.update(cx, |app, cx| {
                        app.cfg.dark_wallpaper_slot.solid_color = hex;
                        if commit {
                            app.persist_and_sync();
                        }
                        cx.notify();
                    });
                },
            )
        });

        let needs_welcome = !cfg.onboarding_completed;
        let ctl = crate::control_server::UiControlHandle::start();
        let (control_rx, control_hub) = match ctl {
            Some(h) => (Some(h.rx), Some(h.hub)),
            None => (None, None),
        };
        let last_config_mtime = config_mtime();
        let mut app = Self {
            cfg,
            mode,
            page: NavPage::Personalization,
            service_state,
            service_ram_mb,
            daemon_status,
            cursor_schemes,
            cursor_strip_cache,
            cursor_arrow_cache,
            hovered_hotkey_row: None,
            recording_target: None,
            recording_modifiers: 0,
            recorder: None,
            diag_notice: None,
            show_uninstall_modal: false,
            show_adm_import_modal: false,
            selected_display_step: init_pin_idx,
            dragging_pin_idx: None,
            timeline_bounds: Rc::new(Cell::new(None)),
            use_24h_time: init_use_24h,
            ac_delay_unit: crate::numeric_input::DurationUnit::Seconds,
            script_timeout_units: HashMap::new(),
            last_config_mtime,
            last_status_shm_seq: None,
            pending_input_sync: false,
            update_status: UpdateStatus::Idle,
            update_rx: None,
            editing_field: None,
            inputs,
            display_sliders,
            _input_subs: input_subs,
            _slider_subs: slider_subs,
            _script_subs: Vec::new(),
            _hdr_subs: Vec::new(),
            accent_wheel_light,
            accent_wheel_dark,
            solid_wheel_light,
            solid_wheel_dark,
            adm: AdmImportUiState::default(),
            started_at,
            mem_log_enabled,
            mem_interval_secs,
            last_mem_sample: Instant::now(),
            last_live_slider_sync: Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(Instant::now),
            control_rx,
            control_hub,
            #[cfg(debug_assertions)]
            dev_menu_open: false,
        };
        app.record_ui_telemetry("startup");
        app.rebuild_script_timeout_inputs(window, cx);
        app.sync_hdr_sliders(cx);
        if should_autostart {
            app.ensure_daemon_async(cx);
        }
        if needs_welcome {
            app.refresh_adm_detection_async(cx);
        }
        app.start_control_poller(cx);
        app
    }

    pub(crate) fn refresh_adm_detection_async(&mut self, cx: &mut Context<Self>) {
        self.adm.detected_once = true;
        self.adm.notice = None;
        self.adm.notice_is_error = false;
        cx.spawn(async move |this, cx| {
            let (detection, preview) = cx
                .background_executor()
                .spawn(async move {
                    let det = detect_adm_installation(&app_data_dir());
                    let prev = det.config_file.as_ref().and_then(|cfg_file| {
                        preview_adm_import(
                            cfg_file,
                            det.scripts_file.as_deref(),
                            det.location_file.as_deref(),
                        )
                        .ok()
                    });
                    (det, prev)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.adm.detection = detection;
                app.adm.preview = preview;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn pick_adm_config_file(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    FileDialog::new()
                        .add_filter("Auto Dark Mode Config", &["yaml", "yml"])
                        .pick_file()
                })
                .await;
            if let Some(path) = picked {
                let det = detect_from_custom_path(&path);
                let prev = det
                    .config_file
                    .as_ref()
                    .map(|f| {
                        preview_adm_import(
                            f,
                            det.scripts_file.as_deref(),
                            det.location_file.as_deref(),
                        )
                    });
                let _ = this.update(cx, |app, cx| {
                    app.adm.detected_once = true;
                    app.adm.detection = det;
                    match prev {
                        Some(Ok(summary)) => {
                            app.adm.preview = Some(summary);
                            app.adm.notice = None;
                            app.adm.notice_is_error = false;
                        }
                        Some(Err(err)) => {
                            app.adm.preview = None;
                            app.adm.notice = Some(err.to_string());
                            app.adm.notice_is_error = true;
                        }
                        None => {
                            app.adm.preview = None;
                            app.adm.notice = Some(app.tr("set.import_adm.nothing"));
                            app.adm.notice_is_error = true;
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_adm_folder(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move { FileDialog::new().pick_folder() })
                .await;
            if let Some(folder) = picked {
                let det = detect_from_custom_path(&folder);
                let prev = det
                    .config_file
                    .as_ref()
                    .map(|f| {
                        preview_adm_import(
                            f,
                            det.scripts_file.as_deref(),
                            det.location_file.as_deref(),
                        )
                    });
                let _ = this.update(cx, |app, cx| {
                    app.adm.detected_once = true;
                    app.adm.detection = det;
                    match prev {
                        Some(Ok(summary)) => {
                            app.adm.preview = Some(summary);
                            app.adm.notice = None;
                            app.adm.notice_is_error = false;
                        }
                        Some(Err(err)) => {
                            app.adm.preview = None;
                            app.adm.notice = Some(err.to_string());
                            app.adm.notice_is_error = true;
                        }
                        None => {
                            app.adm.preview = None;
                            app.adm.notice = Some(app.tr("set.import_adm.nothing"));
                            app.adm.notice_is_error = true;
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn finish_welcome_without_import(&mut self) {
        self.cfg.onboarding_completed = true;
        self.adm.notice = None;
        self.adm.notice_is_error = false;
        self.persist_and_sync();
    }

    pub(crate) fn apply_adm_import(
        &mut self,
        complete_onboarding: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cfg_file) = self.adm.detection.config_file.clone() else {
            self.adm.notice = Some(self.tr("set.import_adm.nothing"));
            self.adm.notice_is_error = true;
            cx.notify();
            return;
        };

        let mut next_cfg = self.cfg.clone();
        let res = import_adm_into_config(
            &cfg_file,
            self.adm.detection.scripts_file.as_deref(),
            self.adm.detection.location_file.as_deref(),
            &self.adm.selection,
            &mut next_cfg,
        );
        match res {
            Ok(summary) => {
                if complete_onboarding {
                    next_cfg.onboarding_completed = true;
                }
                if self.adm.selection.disable_adm_autostart {
                    disable_adm_background_and_autostart();
                }
                self.cfg = next_cfg;
                apply_locale(&self.cfg.language);
                let l_scheme = self.cfg.light_cursor_scheme.clone();
                let d_scheme = self.cfg.dark_cursor_scheme.clone();
                self.refresh_cursor_preview(&l_scheme, true);
                self.refresh_cursor_preview(&d_scheme, false);
                self.sync_all_inputs_from_config(window, cx);
                self.persist_and_sync();
                self.adm.notice_is_error = false;
                if summary.warnings.is_empty() {
                    self.adm.notice = Some(self.tr("set.import_adm.imported"));
                } else {
                    let joined = summary.warnings.join("; ");
                    self.adm.notice = Some(
                        rust_i18n::t!("set.import_adm.imported_warnings", warnings = joined)
                            .into_owned(),
                    );
                }
                self.adm.preview = Some(summary);
                cx.notify();
            }
            Err(err) => {
                let err_str = err.to_string();
                self.adm.notice_is_error = true;
                self.adm.notice = Some(
                    rust_i18n::t!("set.import_adm.failed", error = err_str).into_owned(),
                );
                cx.notify();
            }
        }
    }

    pub(crate) fn ensure_daemon_async(&mut self, cx: &mut Context<Self>) {
        if self.cfg.paused {
            return;
        }
        self.service_state = ServiceState::Starting;
        self.service_ram_mb = None;
        cx.spawn(async move |this, cx| {
            let (running, ram) = cx
                .background_executor()
                .spawn(async move {
                    if !ipc::is_daemon_running() {
                        let _ = ipc::start_daemon();
                        for _ in 0..25 {
                            if ipc::is_daemon_running() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                    let up = ipc::is_daemon_running();
                    let ram = if up { ipc::daemon_ram_mb() } else { None };
                    (up, ram)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.service_state = ServiceState::derive(app.cfg.paused, running, false);
                app.service_ram_mb = ram;
                app.daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn rebuild_script_timeout_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inputs.script_timeouts.clear();
        self._script_subs.clear();
        for idx in 0..self.cfg.scripts.len() {
            let unit = self
                .script_timeout_units
                .get(&idx)
                .copied()
                .unwrap_or(crate::numeric_input::DurationUnit::Seconds);
            let val = unit.display_value(self.cfg.scripts[idx].timeout_secs.clamp(1, 600));
            let input = make_uint_input(val.to_string(), window, cx);
            let sub = cx.subscribe_in(&input, window, move |this, state, event, window, cx| {
                let u = this
                    .script_timeout_units
                    .get(&idx)
                    .copied()
                    .unwrap_or(crate::numeric_input::DurationUnit::Seconds);
                let min_d = u.min_display(1);
                let max_d = u.max_display(600);
                match event {
                    InputEvent::Change => {
                        let txt = state.read(cx).value();
                        match crate::numeric_input::clamp_uint_live(txt.as_ref(), min_d, max_d) {
                            crate::numeric_input::LiveClamp::Incomplete => {}
                            crate::numeric_input::LiveClamp::Valid(parsed) => {
                                let secs = u.to_seconds(parsed).clamp(1, 600);
                                if let Some(item) = this.cfg.scripts.get_mut(idx)
                                    && item.timeout_secs != secs
                                {
                                    item.timeout_secs = secs;
                                    this.persist_and_sync();
                                    cx.notify();
                                }
                            }
                            crate::numeric_input::LiveClamp::Clamped { value, rewritten } => {
                                if txt.as_ref() != rewritten {
                                    state.update(cx, |s, cx| s.set_value(rewritten, window, cx));
                                }
                                let secs = u.to_seconds(value).clamp(1, 600);
                                if let Some(item) = this.cfg.scripts.get_mut(idx)
                                    && item.timeout_secs != secs
                                {
                                    item.timeout_secs = secs;
                                    this.persist_and_sync();
                                }
                                cx.notify();
                            }
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        let txt = state.read(cx).value();
                        let fallback = this
                            .cfg
                            .scripts
                            .get(idx)
                            .map(|s| u.display_value(s.timeout_secs))
                            .unwrap_or(u.display_value(30).max(min_d));
                        let clamped = txt
                            .trim()
                            .parse::<u32>()
                            .unwrap_or(fallback)
                            .clamp(min_d, max_d);
                        let formatted = clamped.to_string();
                        if txt.as_ref() != formatted {
                            state.update(cx, |s, cx| s.set_value(formatted, window, cx));
                        }
                        let secs = u.to_seconds(clamped).clamp(1, 600);
                        if let Some(item) = this.cfg.scripts.get_mut(idx)
                            && item.timeout_secs != secs
                        {
                            item.timeout_secs = secs;
                            this.persist_and_sync();
                        }
                        this.editing_field = None;
                        cx.notify();
                    }
                    InputEvent::Focus => {}
                }
            });
            self.inputs.script_timeouts.push(input);
            self._script_subs.push(sub);
        }
    }

    pub(crate) fn sync_pin_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cfg.display_steps.is_empty() {
            self.selected_display_step = None;
            return;
        }
        let idx = self
            .selected_display_step
            .filter(|i| *i < self.cfg.display_steps.len())
            .unwrap_or(0);
        self.selected_display_step = Some(idx);
        let step = self.cfg.display_steps[idx].clone();
        let mode = crate::numeric_input::TimeClockMode::from_bool(self.use_24h_time);
        let hh = crate::numeric_input::format_hour_for_input(step.hour, mode);
        let mm = format!("{:02}", step.minute);
        self.inputs.pin_hour.update(cx, |s, cx| s.set_value(hh, window, cx));
        self.inputs.pin_minute.update(cx, |s, cx| s.set_value(mm, window, cx));
        self.display_sliders
            .pin_temp
            .update(cx, |s, cx| s.set_value(kelvin_to_slider(step.kelvin), window, cx));
        self.display_sliders
            .pin_br
            .update(cx, |s, cx| s.set_value(step.brightness as f32, window, cx));
        for mon in &self.daemon_status.hdr_monitors {
            if let Some(sl) = self.display_sliders.hdr_pin.get(&mon.path) {
                let nits = step
                    .hdr_targets
                    .iter()
                    .find(|h| h.path == mon.path)
                    .map(|h| h.nits)
                    .unwrap_or(mon.current_nits);
                sl.update(cx, |s, cx| {
                    s.set_value(ocasum_core::config::snap_sdr_nits(nits) as f32, window, cx)
                });
            }
        }
    }

    pub(crate) fn ensure_hdr_target_mut(
        &mut self,
        path: &str,
        fallback_nits: u16,
    ) -> &mut ocasum_core::config::HdrMonitorTarget {
        if let Some(pos) = self.cfg.hdr_monitor_targets.iter().position(|t| t.path == path) {
            return &mut self.cfg.hdr_monitor_targets[pos];
        }
        let snapped = ocasum_core::config::snap_sdr_nits(fallback_nits);
        self.cfg
            .hdr_monitor_targets
            .push(ocasum_core::config::HdrMonitorTarget {
                path: path.to_string(),
                light_on: false,
                light_nits: snapped,
                dark_on: false,
                dark_nits: (snapped.saturating_sub(60)).max(80),
            });
        let last = self.cfg.hdr_monitor_targets.len() - 1;
        &mut self.cfg.hdr_monitor_targets[last]
    }

    pub(crate) fn ensure_pin_hdr_target_mut<'a>(
        step: &'a mut ocasum_core::config::DisplayStep,
        path: &str,
        fallback_nits: u16,
    ) -> &'a mut ocasum_core::config::PinHdrTarget {
        if let Some(pos) = step.hdr_targets.iter().position(|t| t.path == path) {
            return &mut step.hdr_targets[pos];
        }
        step.hdr_targets.push(ocasum_core::config::PinHdrTarget {
            path: path.to_string(),
            on: false,
            nits: ocasum_core::config::snap_sdr_nits(fallback_nits),
        });
        let last = step.hdr_targets.len() - 1;
        &mut step.hdr_targets[last]
    }

    pub(crate) fn sync_hdr_sliders(&mut self, cx: &mut Context<Self>) {
        let monitors = self.daemon_status.hdr_monitors.clone();
        if monitors.is_empty() {
            return;
        }
        let mut added = false;
        for mon in &monitors {
            if !self.display_sliders.hdr_light.contains_key(&mon.path) {
                let target = self
                    .cfg
                    .hdr_monitor_targets
                    .iter()
                    .find(|t| t.path == mon.path);
                let l_nits = target.map(|t| t.light_nits).unwrap_or(mon.current_nits);
                let d_nits = target
                    .map(|t| t.dark_nits)
                    .unwrap_or((mon.current_nits.saturating_sub(60)).max(80));
                let p_nits = self
                    .selected_display_step
                    .and_then(|i| self.cfg.display_steps.get(i))
                    .and_then(|s| s.hdr_targets.iter().find(|h| h.path == mon.path))
                    .map(|h| h.nits)
                    .unwrap_or(mon.current_nits);

                let sl_l = make_slider(
                    80.0,
                    480.0,
                    4.0,
                    ocasum_core::config::snap_sdr_nits(l_nits) as f32,
                    cx,
                );
                let sl_d = make_slider(
                    80.0,
                    480.0,
                    4.0,
                    ocasum_core::config::snap_sdr_nits(d_nits) as f32,
                    cx,
                );
                let sl_p = make_slider(
                    80.0,
                    480.0,
                    4.0,
                    ocasum_core::config::snap_sdr_nits(p_nits) as f32,
                    cx,
                );

                let p_l = mon.path.clone();
                let cur_l = mon.current_nits;
                let sub_l = cx.subscribe(&sl_l, move |this, _, event: &SliderEvent, cx| {
                    match event {
                        SliderEvent::Change(v) => {
                            let t = this.ensure_hdr_target_mut(&p_l, cur_l);
                            t.light_nits = ocasum_core::config::snap_sdr_nits(v.end().round() as u16);
                            this.persist_and_sync_throttled();
                            cx.notify();
                        }
                        SliderEvent::Release(v) => {
                            let t = this.ensure_hdr_target_mut(&p_l, cur_l);
                            t.light_nits = ocasum_core::config::snap_sdr_nits(v.end().round() as u16);
                            this.persist_and_sync();
                            cx.notify();
                        }
                    }
                });
                let p_d = mon.path.clone();
                let cur_d = mon.current_nits;
                let sub_d = cx.subscribe(&sl_d, move |this, _, event: &SliderEvent, cx| {
                    match event {
                        SliderEvent::Change(v) => {
                            let t = this.ensure_hdr_target_mut(&p_d, cur_d);
                            t.dark_nits = ocasum_core::config::snap_sdr_nits(v.end().round() as u16);
                            this.persist_and_sync_throttled();
                            cx.notify();
                        }
                        SliderEvent::Release(v) => {
                            let t = this.ensure_hdr_target_mut(&p_d, cur_d);
                            t.dark_nits = ocasum_core::config::snap_sdr_nits(v.end().round() as u16);
                            this.persist_and_sync();
                            cx.notify();
                        }
                    }
                });
                let p_p = mon.path.clone();
                let cur_p = mon.current_nits;
                let sub_p = cx.subscribe(&sl_p, move |this, _, event: &SliderEvent, cx| {
                    if let Some(idx) = this.selected_display_step
                        && let Some(step) = this.cfg.display_steps.get_mut(idx)
                    {
                        match event {
                            SliderEvent::Change(v) => {
                                let t = Self::ensure_pin_hdr_target_mut(step, &p_p, cur_p);
                                t.nits = ocasum_core::config::snap_sdr_nits(v.end().round() as u16);
                                this.persist_and_sync_throttled();
                                cx.notify();
                            }
                            SliderEvent::Release(v) => {
                                let t = Self::ensure_pin_hdr_target_mut(step, &p_p, cur_p);
                                t.nits = ocasum_core::config::snap_sdr_nits(v.end().round() as u16);
                                this.persist_and_sync();
                                cx.notify();
                            }
                        }
                    }
                });
                self.display_sliders.hdr_light.insert(mon.path.clone(), sl_l);
                self.display_sliders.hdr_dark.insert(mon.path.clone(), sl_d);
                self.display_sliders.hdr_pin.insert(mon.path.clone(), sl_p);
                self._hdr_subs.push(sub_l);
                self._hdr_subs.push(sub_d);
                self._hdr_subs.push(sub_p);
                added = true;
            }
        }
        if added {
            cx.notify();
        }
    }

    pub(crate) fn sync_all_inputs_from_config(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = crate::numeric_input::TimeClockMode::from_bool(self.use_24h_time);
        let pairs: Vec<(&Entity<InputState>, String)> = vec![
            (
                &self.inputs.light_hour,
                crate::numeric_input::format_hour_for_input(self.cfg.light_hour, mode),
            ),
            (
                &self.inputs.light_minute,
                format!("{:02}", self.cfg.light_minute),
            ),
            (
                &self.inputs.dark_hour,
                crate::numeric_input::format_hour_for_input(self.cfg.dark_hour, mode),
            ),
            (
                &self.inputs.dark_minute,
                format!("{:02}", self.cfg.dark_minute),
            ),
            (
                &self.inputs.postpone_hours,
                self.cfg.postpone_hours.to_string(),
            ),
            (
                &self.inputs.postpone_minutes,
                self.cfg.postpone_minutes.to_string(),
            ),
            (
                &self.inputs.idle_threshold_min,
                self.cfg.idle_threshold_min.to_string(),
            ),
            (
                &self.inputs.notify_grace_min,
                self.cfg.notify_grace_min.to_string(),
            ),
            (
                &self.inputs.taskbar_delay_ms,
                self.cfg.taskbar_switch_delay_ms.to_string(),
            ),
            (
                &self.inputs.gpu_threshold_percent,
                self.cfg.gpu_threshold_percent.to_string(),
            ),
            (
                &self.inputs.gpu_sample_secs,
                self.cfg.gpu_sample_secs.to_string(),
            ),
            (
                &self.inputs.als_lux_threshold,
                self.cfg.als_lux_threshold.to_string(),
            ),
            (
                &self.inputs.ac_resume_delay_secs,
                self.ac_delay_unit
                    .display_value(self.cfg.ac_resume_delay_secs)
                    .to_string(),
            ),
            (
                &self.inputs.sunrise_offset_min,
                self.cfg.sunrise_offset_min.to_string(),
            ),
            (
                &self.inputs.sunset_offset_min,
                self.cfg.sunset_offset_min.to_string(),
            ),
            (&self.inputs.latitude, format!("{:.2}", self.cfg.latitude)),
            (&self.inputs.longitude, format!("{:.2}", self.cfg.longitude)),
        ];
        for (entity, val) in pairs {
            entity.update(cx, |s, cx| s.set_value(val, window, cx));
        }
        let lk = kelvin_to_slider(self.cfg.light_night_light_kelvin);
        let dk = kelvin_to_slider(self.cfg.dark_night_light_kelvin);
        let lb = self.cfg.light_brightness as f32;
        let db = self.cfg.dark_brightness as f32;
        self.display_sliders
            .temp_light
            .update(cx, |s, cx| s.set_value(lk, window, cx));
        self.display_sliders
            .temp_dark
            .update(cx, |s, cx| s.set_value(dk, window, cx));
        self.display_sliders
            .br_light
            .update(cx, |s, cx| s.set_value(lb, window, cx));
        self.display_sliders
            .br_dark
            .update(cx, |s, cx| s.set_value(db, window, cx));
        self.sync_pin_controls(window, cx);
        self.sync_hdr_sliders(cx);
        self.rebuild_script_timeout_inputs(window, cx);
    }

    fn sync_color_wheels(&self, pal: &UiPalette, cx: &mut Context<Self>) {
        self.accent_wheel_light.update(cx, |w, _| {
            w.sync(&self.cfg.light_accent_hex, pal.border, pal.text);
        });
        self.accent_wheel_dark.update(cx, |w, _| {
            w.sync(&self.cfg.dark_accent_hex, pal.border, pal.text);
        });
        self.solid_wheel_light.update(cx, |w, _| {
            w.sync(
                &self.cfg.light_wallpaper_slot.solid_color,
                pal.border,
                pal.text,
            );
        });
        self.solid_wheel_dark.update(cx, |w, _| {
            w.sync(
                &self.cfg.dark_wallpaper_slot.solid_color,
                pal.border,
                pal.text,
            );
        });
    }

    fn start_control_poller(&self, cx: &mut Context<Self>) {
        if self.control_rx.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let _ = crate::control_server::poll_ui_control(app, None, cx);
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    pub fn start_live_ticker(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let mut dirty = false;

                    let os_mode = current_windows_mode();
                    if os_mode != app.mode {
                        app.mode = os_mode;
                        sync_gpui_component_theme(os_mode, cx);
                        dirty = true;
                    }

                    let cur_mtime = config_mtime();
                    if cur_mtime.is_some() && cur_mtime != app.last_config_mtime {
                        app.cfg = load_config();
                        app.last_config_mtime = cur_mtime;
                        apply_locale(&app.cfg.language);
                        app.pending_input_sync = true;
                        dirty = true;
                    }

                    let prev_state = app.service_state;
                    app.refresh_service_status();
                    if app.service_state != prev_state {
                        dirty = true;
                    }

                    let next_status_opt = match ocasum_core::shm_status::read_status_shm_seq() {
                        Some(seq) if app.last_status_shm_seq == Some(seq) => None,
                        Some(_) => match ocasum_core::shm_status::read_status_shm() {
                            Some((seq, st)) => {
                                app.last_status_shm_seq = Some(seq);
                                Some(st)
                            }
                            None => None,
                        },
                        None => Some(load_daemon_status(env!("OCASUM_VERSION"))),
                    };
                    if let Some(next_status) = next_status_opt
                        && (next_status.hotkey_conflicts != app.daemon_status.hotkey_conflicts
                            || next_status.last_script_errors != app.daemon_status.last_script_errors
                            || next_status.detected_monitors != app.daemon_status.detected_monitors
                            || next_status.last_switch_epoch != app.daemon_status.last_switch_epoch
                            || next_status.last_switch_source != app.daemon_status.last_switch_source
                            || next_status.brightness_supported != app.daemon_status.brightness_supported
                            || next_status.current_brightness != app.daemon_status.current_brightness
                            || next_status.current_night_light_on != app.daemon_status.current_night_light_on
                            || next_status.current_night_light_kelvin != app.daemon_status.current_night_light_kelvin)
                    {
                        app.daemon_status = next_status;
                        dirty = true;
                    }

                    let now = Self::now_epoch_secs();
                    if app.mem_log_enabled
                        && app.last_mem_sample.elapsed()
                            >= Duration::from_secs(app.mem_interval_secs.max(5))
                    {
                        app.last_mem_sample = Instant::now();
                        app.record_ui_telemetry("periodic");
                    }
                    match app.page {
                        NavPage::Schedule => {
                            if app.cfg.postponed_until_epoch > now {
                                dirty = true;
                            }
                        }
                        NavPage::About => {
                            dirty = true;
                        }
                        _ => {}
                    }

                    if dirty {
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn poll_updater(&mut self, cx: &mut Context<Self>) {
        let Some(rx) = self.update_rx.take() else {
            return;
        };
        self.update_rx = Some(rx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let Some(rx) = app.update_rx.as_ref() else {
                        return false;
                    };
                    match rx.try_recv() {
                        Ok(UpdateEvent::Checked(Ok(UpdateCheckOutcome::UpToDate(ver)))) => {
                            app.update_status = UpdateStatus::UpToDate(ver);
                            app.update_rx = None;
                            cx.notify();
                            false
                        }
                        Ok(UpdateEvent::Checked(Ok(UpdateCheckOutcome::Available {
                            version,
                            download_url,
                            asset_name,
                            minisig_url,
                            sha256_url,
                        }))) => {
                            app.update_status = UpdateStatus::Available {
                                version,
                                download_url,
                                asset_name,
                                minisig_url,
                                sha256_url,
                            };
                            app.update_rx = None;
                            cx.notify();
                            false
                        }
                        Ok(UpdateEvent::Checked(Err(err))) => {
                            app.update_status = UpdateStatus::Error(err);
                            app.update_rx = None;
                            cx.notify();
                            false
                        }
                        Ok(UpdateEvent::Installed(Ok(msg))) => {
                            app.update_rx = None;
                            if let Some(ver) = msg.strip_prefix("RESTART:") {
                                app.update_status = UpdateStatus::Installed(ver.to_string());
                                cx.notify();
                                cx.quit();
                            } else {
                                app.update_status = UpdateStatus::Installed(msg);
                                cx.notify();
                            }
                            false
                        }
                        Ok(UpdateEvent::Installed(Err(err))) => {
                            app.update_status = UpdateStatus::Error(err);
                            app.update_rx = None;
                            cx.notify();
                            false
                        }
                        Err(TryRecvError::Empty) => true,
                        Err(TryRecvError::Disconnected) => {
                            app.update_rx = None;
                            app.update_status =
                                UpdateStatus::Error(String::from("Update task stopped unexpectedly"));
                            cx.notify();
                            false
                        }
                    }
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn now_epoch_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    pub(crate) fn tr(&self, key: &str) -> String {
        rust_i18n::t!(key).into_owned()
    }

    pub(crate) fn format_clock_time(&self, hour: u8, minute: u8) -> String {
        let h = hour % 24;
        let m = minute.min(59);
        if self.use_24h_time {
            format!("{h:02}:{m:02}")
        } else {
            let suffix = if h < 12 { "AM" } else { "PM" };
            let h12 = match h % 12 {
                0 => 12,
                v => v,
            };
            format!("{h12}:{m:02} {suffix}")
        }
    }

    pub(crate) fn refresh_service_status(&mut self) {
        let running = ipc::is_daemon_running();
        let starting = self.service_state == ServiceState::Starting;
        self.service_state = ServiceState::derive(self.cfg.paused, running, starting);
        self.service_ram_mb = if running {
            ipc::daemon_ram_mb()
        } else {
            None
        };
    }

    pub(crate) fn refresh_cursor_preview(&mut self, scheme: &str, light: bool) {
        if let Some(p) = cursor_strip_preview(scheme, light) {
            self.cursor_strip_cache
                .insert((scheme.to_string(), light), p);
        }
        if !self.cursor_arrow_cache.contains_key(scheme)
            && let Some(p) = cursor_arrow_preview(scheme)
        {
            self.cursor_arrow_cache.insert(scheme.to_string(), p);
        }
    }

    pub(crate) fn record_ui_telemetry(&self, reason: &str) {
        if !self.mem_log_enabled {
            return;
        }
        if let Some(snap) =
            telemetry::sample_current_process("ui", env!("OCASUM_VERSION"), "open", self.started_at)
        {
            tracing::debug!(
                reason,
                working_set_kb = snap.working_set_kb,
                private_bytes_kb = snap.private_bytes_kb,
                handles = snap.handles,
                gdi = snap.gdi_objects,
                user = snap.user_objects,
                "ui telemetry snapshot"
            );
            if let Err(e) = telemetry::append_memory_sample(&snap) {
                tracing::warn!(error = %e, "failed to append ui memory telemetry");
            }
        }
    }

    pub(crate) fn persist_and_sync_throttled(&mut self) {
        if self.last_live_slider_sync.elapsed() >= Duration::from_millis(65) {
            self.last_live_slider_sync = Instant::now();
            self.persist_and_sync();
        }
    }

    pub(crate) fn persist_and_sync(&mut self) {
        logger::set_enabled("ocasum-ui", self.cfg.logging_enabled);
        let exe = ipc::locate_daemon_exe();
        if let Err(err) = sync_daemon_autostart(self.cfg.autostart && !self.cfg.paused, exe.as_deref()) {
            tracing::warn!(%err, "failed to sync daemon autostart registry key");
        }
        if let Err(err) = save_config(&self.cfg) {
            tracing::error!(%err, "failed to persist config.toml");
            return;
        }
        self.last_config_mtime = config_mtime();
        if self.cfg.paused {
            let _ = ipc::reload_daemon_if_running();
            self.service_state = ServiceState::Paused;
            self.service_ram_mb = None;
        } else {
            let reloaded = ipc::reload_daemon_if_running();
            if reloaded {
                self.service_state = ServiceState::Active;
                self.service_ram_mb = ipc::daemon_ram_mb();
            } else {
                self.service_state = ServiceState::Starting;
                self.service_ram_mb = None;
                std::thread::spawn(|| {
                    let _ = ipc::start_daemon();
                });
            }
        }
        self.daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
    }

    pub(crate) fn switch_theme_mode(&mut self, target: ThemeMode, cx: &mut Context<Self>) {
        self.mode = target;
        sync_gpui_component_theme(target, cx);
        if !self.cfg.paused {
            ipc::trigger_mode(target == ThemeMode::Light);
        }
        cx.notify();
    }

    pub(crate) fn format_countdown(remaining_secs: u64) -> String {
        let h = remaining_secs / 3600;
        let m = (remaining_secs % 3600) / 60;
        let s = remaining_secs % 60;
        if h > 0 {
            format!("{h}h {m:02}m {s:02}s")
        } else {
            format!("{m}m {s:02}s")
        }
    }

    pub(crate) fn pick_wallpaper(&mut self, light: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                        .pick_file()
                })
                .await;
            if let Some(path) = picked {
                let s = path.to_string_lossy().to_string();
                let _ = this.update(cx, |app, cx| {
                    if light {
                        app.cfg.light_wallpaper_slot.path = s;
                        app.cfg.light_wallpaper_slot.mode = WallpaperMode::Picture;
                    } else {
                        app.cfg.dark_wallpaper_slot.path = s;
                        app.cfg.dark_wallpaper_slot.mode = WallpaperMode::Picture;
                    }
                    app.persist_and_sync();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_theme_file(&mut self, light: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    FileDialog::new()
                        .add_filter("Windows Theme", &["theme"])
                        .pick_file()
                })
                .await;
            if let Some(path) = picked {
                let s = path.to_string_lossy().to_string();
                let _ = this.update(cx, |app, cx| {
                    if light {
                        app.cfg.light_theme_path = s;
                    } else {
                        app.cfg.dark_theme_path = s;
                    }
                    app.persist_and_sync();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_monitor_wallpaper(
        &mut self,
        monitor_id: String,
        label: String,
        light: bool,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                        .pick_file()
                })
                .await;
            if let Some(path) = picked {
                let s = path.to_string_lossy().to_string();
                let _ = this.update(cx, |app, cx| {
                    if let Some(entry) = app
                        .cfg
                        .monitor_wallpapers
                        .iter_mut()
                        .find(|m| m.monitor_id == monitor_id)
                    {
                        if light {
                            entry.light_path = s;
                        } else {
                            entry.dark_path = s;
                        }
                    } else {
                        let mut entry = MonitorWallpaper {
                            monitor_id,
                            label,
                            light_path: String::new(),
                            dark_path: String::new(),
                        };
                        if light {
                            entry.light_path = s;
                        } else {
                            entry.dark_path = s;
                        }
                        app.cfg.monitor_wallpapers.push(entry);
                    }
                    app.persist_and_sync();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_blocked_process(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    FileDialog::new()
                        .add_filter("Executables", &["exe"])
                        .pick_file()
                })
                .await;
            if let Some(path) = picked
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                let name = name.to_string();
                let _ = this.update(cx, |app, cx| {
                    app.add_blocked_process(&name);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn add_blocked_process(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let exists = self
            .cfg
            .process_block_list
            .iter()
            .any(|p| p.eq_ignore_ascii_case(trimmed));
        if !exists {
            self.cfg.process_block_list.push(trimmed.to_string());
            self.persist_and_sync();
        }
    }

    pub(crate) fn toggle_blocked_process(&mut self, name: &str) {
        if let Some(pos) = self
            .cfg
            .process_block_list
            .iter()
            .position(|p| p.eq_ignore_ascii_case(name))
        {
            self.cfg.process_block_list.remove(pos);
            self.persist_and_sync();
        } else {
            self.add_blocked_process(name);
        }
    }

    pub(crate) fn pick_script_command(&mut self, idx: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move { FileDialog::new().pick_file() })
                .await;
            if let Some(path) = picked {
                let s = path.to_string_lossy().to_string();
                let stem = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .map(|v| v.to_string());
                let _ = this.update(cx, |app, cx| {
                    if let Some(script) = app.cfg.scripts.get_mut(idx) {
                        if let Some(stem) = stem
                            && (script.name == "Custom Script" || script.name.trim().is_empty())
                        {
                            script.name = stem;
                        }
                        script.command = s;
                        app.persist_and_sync();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_script_folder(&mut self, idx: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move { FileDialog::new().pick_folder() })
                .await;
            if let Some(path) = picked {
                let s = path.to_string_lossy().to_string();
                let _ = this.update(cx, |app, cx| {
                    if let Some(script) = app.cfg.scripts.get_mut(idx) {
                        script.working_directory = s;
                        app.persist_and_sync();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn hotkeys_mut(&mut self, action: HotkeyAction) -> &mut Vec<HotkeyBinding> {
        match action {
            HotkeyAction::Toggle => &mut self.cfg.toggle_hotkeys,
            HotkeyAction::ForceLight => &mut self.cfg.force_light_hotkeys,
            HotkeyAction::ForceDark => &mut self.cfg.force_dark_hotkeys,
            HotkeyAction::ResetAuto => &mut self.cfg.reset_auto_hotkeys,
            HotkeyAction::Postpone => &mut self.cfg.postpone_hotkeys,
            HotkeyAction::PauseToggle => &mut self.cfg.pause_toggle_hotkeys,
        }
    }

    pub(crate) fn hotkeys(&self, action: HotkeyAction) -> &[HotkeyBinding] {
        match action {
            HotkeyAction::Toggle => &self.cfg.toggle_hotkeys,
            HotkeyAction::ForceLight => &self.cfg.force_light_hotkeys,
            HotkeyAction::ForceDark => &self.cfg.force_dark_hotkeys,
            HotkeyAction::ResetAuto => &self.cfg.reset_auto_hotkeys,
            HotkeyAction::Postpone => &self.cfg.postpone_hotkeys,
            HotkeyAction::PauseToggle => &self.cfg.pause_toggle_hotkeys,
        }
    }

    pub(crate) fn stop_recording(&mut self) {
        self.recorder = None;
        self.recording_target = None;
        self.recording_modifiers = 0;
    }

    pub(crate) fn start_recording(
        &mut self,
        target: RecordingTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_recording();
        self.recording_target = Some(target);
        self.recording_modifiers = 0;
        self.recorder = Some(HotkeyRecorder::start());
        cx.notify();

        let _ = window;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let keep_going = this
                .update(cx, |app, cx| {
                    let Some(target) = app.recording_target else {
                        return false;
                    };
                    let mut finished = false;
                    let mut changed = false;
                    let mut captured: Option<HotkeyBinding> = None;
                    let mut cleared = false;

                    if let Some(rec) = app.recorder.as_ref() {
                        loop {
                            match rec.rx.try_recv() {
                                Ok(RecorderEvent::Preview(mods)) => {
                                    if app.recording_modifiers != mods {
                                        app.recording_modifiers = mods;
                                        changed = true;
                                    }
                                }
                                Ok(RecorderEvent::Captured(binding)) => {
                                    captured = Some(binding);
                                    finished = true;
                                    break;
                                }
                                Ok(RecorderEvent::Clear) => {
                                    cleared = true;
                                    finished = true;
                                    break;
                                }
                                Ok(RecorderEvent::Cancel) => {
                                    finished = true;
                                    break;
                                }
                                Err(TryRecvError::Empty) => break,
                                Err(TryRecvError::Disconnected) => {
                                    finished = true;
                                    break;
                                }
                            }
                        }
                    } else {
                        return false;
                    }

                    if let Some(binding) = captured {
                        let list = app.hotkeys_mut(target.action);
                        if let Some(idx) = target.slot_index {
                            if idx < list.len() {
                                list[idx] = binding;
                            } else if !list.contains(&binding) {
                                list.push(binding);
                            }
                        } else if !list.contains(&binding) {
                            list.push(binding);
                        }
                        app.cfg.hotkey_enabled = true;
                        app.persist_and_sync();
                        changed = true;
                    } else if cleared {
                        let list = app.hotkeys_mut(target.action);
                        if let Some(idx) = target.slot_index {
                            if idx < list.len() {
                                list.remove(idx);
                            }
                        } else {
                            list.clear();
                        }
                        app.persist_and_sync();
                        changed = true;
                    }

                    if finished {
                        app.stop_recording();
                        cx.notify();
                        false
                    } else {
                        if changed {
                            cx.notify();
                        }
                        true
                    }
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }
}

impl Drop for OcasumApp {
    fn drop(&mut self) {
        self.stop_recording();
    }
}

impl Render for OcasumApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.recording_target.is_some() && !window.is_window_active() {
            self.stop_recording();
        }
        if self.pending_input_sync {
            self.pending_input_sync = false;
            self.sync_all_inputs_from_config(window, cx);
        }

        let pal = UiPalette::resolve(self.mode);
        self.sync_color_wheels(&pal, cx);

        let page_title = match self.page {
            NavPage::Personalization => self.tr("nav.personalization"),
            NavPage::Conditions => self.tr("nav.conditions"),
            NavPage::Schedule => self.tr("nav.schedule"),
            NavPage::Hotkeys => self.tr("nav.hotkeys"),
            NavPage::Scripts => self.tr("nav.scripts"),
            NavPage::About => self.tr("nav.about"),
            NavPage::Settings => self.tr("nav.settings"),
        };

        let header_props = HeaderProps {
            title: page_title,
            text_color: rgb(pal.text).into(),
        };
        let header_el = hot_views::render_page_header(&header_props, window, cx);

        let content_el = match self.page {
            NavPage::Personalization => self.render_personalization(&pal, cx).into_any_element(),
            NavPage::Conditions => self.render_conditions(&pal, cx).into_any_element(),
            NavPage::Schedule => self.render_schedule(&pal, cx).into_any_element(),
            NavPage::Hotkeys => self.render_hotkeys(&pal, cx).into_any_element(),
            NavPage::Scripts => self.render_scripts(&pal, cx).into_any_element(),
            NavPage::About => self.render_about(&pal, cx).into_any_element(),
            NavPage::Settings => self.render_settings(&pal, cx).into_any_element(),
        };

        let root_div = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(pal.chrome_bg))
            .text_color(rgb(pal.text))
            .child(self.render_custom_titlebar(&pal, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .child(self.render_sidebar(&pal, cx))
                    .child(
                        div()
                            .id("main-scroll")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .rounded_tl(px(radii::CONTENT_TL))
                            .bg(rgb(pal.body_bg))
                            .border_t_1()
                            .border_l_1()
                            .border_color(rgb(pal.border))
                            .p(px(layout::CONTENT_PADDING))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XXXL))
                                    .w_full()
                                    .min_w_0()
                                    .pb(px(layout::CONTENT_BOTTOM_PAD))
                                    .child(header_el)
                                    .child(content_el),
                            ),
                    ),
            );

        #[cfg(debug_assertions)]
        let root_div = root_div.child(self.render_dev_overlay(&pal, cx));

        root_div
            .when(self.show_uninstall_modal, |d| {
                d.child(self.render_uninstall_modal(&pal, cx))
            })
            .when(self.show_adm_import_modal && self.cfg.onboarding_completed, |d| {
                d.child(self.render_adm_import_modal(&pal, cx))
            })
            .when(!self.cfg.onboarding_completed, |d| {
                d.child(self.render_welcome_modal(&pal, cx))
            })
    }
}
