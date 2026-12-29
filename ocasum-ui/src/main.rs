#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en-US");

mod assets;
mod color_wheel;
mod config;
mod cursor_preview;
mod hot_bridge;
mod hot_views;
mod hotkey_recorder;
mod ipc;
mod palettes;
mod tokens;
mod updater;

use assets::OcasumAssets;
use color_wheel::{WheelPickerState, render_hsv_wheel};
use config::{
    AreaBehavior, Config, CustomScript, DaemonStatus, ForceMode, HotkeyBinding, MonitorWallpaper,
    PROCESS_PRESETS, ScheduleMode, SwitchSource, ThemeMode, WallpaperMode, WallpaperPosition,
    config_mtime, current_windows_mode, export_anonymized_diagnostics, hex_to_u32,
    hotkey_binding_label, list_cursor_schemes, load_config, load_daemon_status, log_path,
    modifiers_preview_label, save_config, sync_daemon_autostart, truncate_path_left,
    truncate_text_end,
};
use cursor_preview::{cursor_arrow_preview, cursor_strip_preview};
use gpui::{
    App, Bounds, Context, ElementId, Entity, Focusable, MouseDownEvent, MouseMoveEvent, ObjectFit,
    SharedString, Subscription, Window, WindowBounds, WindowControlArea, WindowOptions, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rgb, size,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::popover::Popover;
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Root, Sizable as _, TitleBar};
use gpui_kit_assets::IconName;
use gpui_platform::application;
use hot_views::HeaderProps;
use hotkey_recorder::{HotkeyRecorder, RecorderEvent};
use palettes::{UiPalette, sync_gpui_component_theme};
use rfd::FileDialog;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokens::{brand, colors, layout, radii, sizes, spacing, swatches};
use updater::{UpdateCheckOutcome, UpdateEvent, UpdateStatus};

const LANGUAGES: [(&str, &str); 5] = [
    ("auto", "set.lang.auto"),
    ("en-US", "English"),
    ("zh-Hans", "简体中文"),
    ("ru", "Русский"),
    ("es", "Español"),
];

fn resolve_locale(setting: &str) -> &'static str {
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

fn language_display_label(code: &str) -> String {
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
enum NavPage {
    Personalization,
    Conditions,
    Schedule,
    Hotkeys,
    Scripts,
    About,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum HotkeyAction {
    Toggle,
    ForceLight,
    ForceDark,
    ResetAuto,
    Postpone,
    PauseToggle,
}

impl HotkeyAction {
    const ALL: [HotkeyAction; 6] = [
        HotkeyAction::Toggle,
        HotkeyAction::ForceLight,
        HotkeyAction::ForceDark,
        HotkeyAction::ResetAuto,
        HotkeyAction::Postpone,
        HotkeyAction::PauseToggle,
    ];

    fn row_id(self) -> &'static str {
        match self {
            HotkeyAction::Toggle => "hk-row-toggle",
            HotkeyAction::ForceLight => "hk-row-light",
            HotkeyAction::ForceDark => "hk-row-dark",
            HotkeyAction::ResetAuto => "hk-row-reset-auto",
            HotkeyAction::Postpone => "hk-row-postpone",
            HotkeyAction::PauseToggle => "hk-row-pause-toggle",
        }
    }

    fn i18n_key(self) -> &'static str {
        match self {
            HotkeyAction::Toggle => "hk.toggle",
            HotkeyAction::ForceLight => "hk.force_light",
            HotkeyAction::ForceDark => "hk.force_dark",
            HotkeyAction::ResetAuto => "hk.reset_auto",
            HotkeyAction::Postpone => "hk.postpone",
            HotkeyAction::PauseToggle => "hk.pause_toggle",
        }
    }

    fn icon(self) -> IconName {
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
struct RecordingTarget {
    action: HotkeyAction,
    slot_index: Option<usize>,
}

struct ColorWheelView {
    id: SharedString,
    state: WheelPickerState,
    border_color: u32,
    text_color: u32,
    on_change: Rc<dyn Fn(String, bool, &mut App)>,
}

impl ColorWheelView {
    fn new(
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
            on_change: Rc::new(on_change),
        }
    }

    fn sync(&mut self, hex: &str, border_color: u32, text_color: u32) {
        self.state.sync_from_hex(hex);
        self.border_color = border_color;
        self.text_color = text_color;
    }

    fn local_coords(&self, pos: gpui::Point<gpui::Pixels>) -> Option<(f32, f32)> {
        let bounds = self.state.bounds.get()?;
        let lx = f32::from(pos.x - bounds.origin.x);
        let ly = f32::from(pos.y - bounds.origin.y);
        Some((lx, ly))
    }

    fn handle_down(&mut self, ev: &MouseDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if let Some((lx, ly)) = self.local_coords(ev.position) {
            if let Some(target) = self.state.hit_target(lx, ly) {
                self.state.dragging = Some(target);
                self.state.apply_drag(target, lx, ly);
                let hex = self.state.hsv.to_hex();
                let cb = self.on_change.clone();
                cb(hex, false, cx);
                cx.notify();
            }
        }
    }

    fn handle_move(&mut self, ev: &MouseMoveEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.state.dragging {
            if let Some((lx, ly)) = self.local_coords(ev.position) {
                self.state.apply_drag(target, lx, ly);
                let hex = self.state.hsv.to_hex();
                let cb = self.on_change.clone();
                cb(hex, false, cx);
                cx.notify();
            }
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
        let hex = self.state.hsv.to_hex();
        let preview_u32 = self.state.hsv.to_u32();
        let border_c = self.border_color;
        let text_c = self.text_color;
        let id = self.id.clone();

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
                    .flex()
                    .items_center()
                    .gap(px(spacing::MD))
                    .child(
                        div()
                            .size(px(sizes::SWATCH_SM))
                            .rounded(px(radii::SM))
                            .bg(rgb(preview_u32))
                            .border_1()
                            .border_color(rgb(border_c)),
                    )
                    .child(div().text_xs().text_color(rgb(text_c)).child(hex)),
            )
    }
}

struct NumericInputs {
    light_hour: Entity<InputState>,
    light_minute: Entity<InputState>,
    dark_hour: Entity<InputState>,
    dark_minute: Entity<InputState>,
    postpone_hours: Entity<InputState>,
    postpone_minutes: Entity<InputState>,
    idle_threshold_min: Entity<InputState>,
    notify_grace_min: Entity<InputState>,
    taskbar_delay_ms: Entity<InputState>,
    gpu_threshold_percent: Entity<InputState>,
    gpu_sample_secs: Entity<InputState>,
    als_lux_threshold: Entity<InputState>,
    ac_resume_delay_secs: Entity<InputState>,
    sunrise_offset_min: Entity<InputState>,
    sunset_offset_min: Entity<InputState>,
    latitude: Entity<InputState>,
    longitude: Entity<InputState>,
    script_timeouts: Vec<Entity<InputState>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditField {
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
    ScriptTimeout(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServiceState {
    Active,
    Paused,
    Stopped,
    Starting,
}

impl ServiceState {
    fn derive(paused: bool, running: bool, starting: bool) -> Self {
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

struct OcasumApp {
    cfg: Config,
    mode: ThemeMode,
    page: NavPage,
    service_state: ServiceState,
    service_ram_mb: Option<f64>,
    daemon_status: DaemonStatus,
    cursor_schemes: Vec<String>,
    cursor_strip_cache: HashMap<(String, bool), PathBuf>,
    cursor_arrow_cache: HashMap<String, PathBuf>,
    accent_edit_dark: bool,
    hovered_hotkey_row: Option<HotkeyAction>,
    recording_target: Option<RecordingTarget>,
    recording_modifiers: u32,
    recorder: Option<HotkeyRecorder>,
    diag_notice: Option<String>,
    show_uninstall_modal: bool,
    last_config_mtime: Option<SystemTime>,
    pending_input_sync: bool,
    update_status: UpdateStatus,
    update_rx: Option<Receiver<UpdateEvent>>,
    editing_field: Option<EditField>,
    inputs: NumericInputs,
    _input_subs: Vec<Subscription>,
    _script_subs: Vec<Subscription>,
    accent_wheel_light: Entity<ColorWheelView>,
    accent_wheel_dark: Entity<ColorWheelView>,
    solid_wheel_light: Entity<ColorWheelView>,
    solid_wheel_dark: Entity<ColorWheelView>,
    #[cfg(debug_assertions)]
    dev_menu_open: bool,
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

fn bind_u32_field(
    entity: &Entity<InputState>,
    min: u32,
    max: u32,
    pad2: bool,
    window: &mut Window,
    cx: &mut Context<OcasumApp>,
    getter: fn(&Config) -> u32,
    setter: fn(&mut Config, u32),
) -> Subscription {
    cx.subscribe_in(entity, window, move |this, state, event, window, cx| match event {
        InputEvent::Change => {
            let txt = state.read(cx).value();
            if let Ok(parsed) = txt.trim().parse::<u32>() {
                if (min..=max).contains(&parsed) && getter(&this.cfg) != parsed {
                    setter(&mut this.cfg, parsed);
                    this.persist_and_sync();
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
            if let Ok(parsed) = txt.trim().parse::<i32>() {
                if (min..=max).contains(&parsed) && getter(&this.cfg) != parsed {
                    setter(&mut this.cfg, parsed);
                    this.persist_and_sync();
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
            if let Ok(parsed) = txt.trim().parse::<f64>() {
                if parsed.is_finite()
                    && (min..=max).contains(&parsed)
                    && (getter(&this.cfg) - parsed).abs() > 1e-6
                {
                    setter(&mut this.cfg, parsed);
                    this.persist_and_sync();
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

impl OcasumApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = load_config();
        rust_i18n::set_locale(resolve_locale(&cfg.language));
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
        let daemon_status = load_daemon_status();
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

        let inputs = NumericInputs {
            light_hour: make_uint_input(format!("{:02}", cfg.light_hour), window, cx),
            light_minute: make_uint_input(format!("{:02}", cfg.light_minute), window, cx),
            dark_hour: make_uint_input(format!("{:02}", cfg.dark_hour), window, cx),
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
            script_timeouts: Vec::new(),
        };

        let input_subs = vec![
            bind_u32_field(
                &inputs.light_hour,
                0,
                23,
                true,
                window,
                cx,
                |c| c.light_hour as u32,
                |c, v| c.light_hour = v as u8,
            ),
            bind_u32_field(
                &inputs.light_minute,
                0,
                59,
                true,
                window,
                cx,
                |c| c.light_minute as u32,
                |c, v| c.light_minute = v as u8,
            ),
            bind_u32_field(
                &inputs.dark_hour,
                0,
                23,
                true,
                window,
                cx,
                |c| c.dark_hour as u32,
                |c, v| c.dark_hour = v as u8,
            ),
            bind_u32_field(
                &inputs.dark_minute,
                0,
                59,
                true,
                window,
                cx,
                |c| c.dark_minute as u32,
                |c, v| c.dark_minute = v as u8,
            ),
            bind_u32_field(
                &inputs.postpone_hours,
                0,
                23,
                false,
                window,
                cx,
                |c| c.postpone_hours,
                |c, v| c.postpone_hours = v,
            ),
            bind_u32_field(
                &inputs.postpone_minutes,
                0,
                59,
                false,
                window,
                cx,
                |c| c.postpone_minutes,
                |c, v| c.postpone_minutes = v,
            ),
            bind_u32_field(
                &inputs.idle_threshold_min,
                1,
                120,
                false,
                window,
                cx,
                |c| c.idle_threshold_min,
                |c, v| c.idle_threshold_min = v,
            ),
            bind_u32_field(
                &inputs.notify_grace_min,
                1,
                60,
                false,
                window,
                cx,
                |c| c.notify_grace_min,
                |c, v| c.notify_grace_min = v,
            ),
            bind_u32_field(
                &inputs.taskbar_delay_ms,
                0,
                10000,
                false,
                window,
                cx,
                |c| c.taskbar_switch_delay_ms,
                |c, v| c.taskbar_switch_delay_ms = v,
            ),
            bind_u32_field(
                &inputs.gpu_threshold_percent,
                1,
                100,
                false,
                window,
                cx,
                |c| c.gpu_threshold_percent,
                |c, v| c.gpu_threshold_percent = v,
            ),
            bind_u32_field(
                &inputs.gpu_sample_secs,
                1,
                60,
                false,
                window,
                cx,
                |c| c.gpu_sample_secs,
                |c, v| c.gpu_sample_secs = v,
            ),
            bind_u32_field(
                &inputs.als_lux_threshold,
                1,
                2000,
                false,
                window,
                cx,
                |c| c.als_lux_threshold,
                |c, v| c.als_lux_threshold = v,
            ),
            bind_u32_field(
                &inputs.ac_resume_delay_secs,
                0,
                300,
                false,
                window,
                cx,
                |c| c.ac_resume_delay_secs,
                |c, v| c.ac_resume_delay_secs = v,
            ),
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
            accent_edit_dark: mode == ThemeMode::Dark,
            hovered_hotkey_row: None,
            recording_target: None,
            recording_modifiers: 0,
            recorder: None,
            diag_notice: None,
            show_uninstall_modal: false,
            last_config_mtime,
            pending_input_sync: false,
            update_status: UpdateStatus::Idle,
            update_rx: None,
            editing_field: None,
            inputs,
            _input_subs: input_subs,
            _script_subs: Vec::new(),
            accent_wheel_light,
            accent_wheel_dark,
            solid_wheel_light,
            solid_wheel_dark,
            #[cfg(debug_assertions)]
            dev_menu_open: false,
        };
        app.rebuild_script_timeout_inputs(window, cx);
        if should_autostart {
            app.ensure_daemon_async(cx);
        }
        app
    }

    fn ensure_daemon_async(&mut self, cx: &mut Context<Self>) {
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
                app.daemon_status = load_daemon_status();
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_script_timeout_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inputs.script_timeouts.clear();
        self._script_subs.clear();
        for idx in 0..self.cfg.scripts.len() {
            let val = self.cfg.scripts[idx].timeout_secs.clamp(1, 600);
            let input = make_uint_input(val.to_string(), window, cx);
            let sub = cx.subscribe_in(&input, window, move |this, state, event, window, cx| {
                match event {
                    InputEvent::Change => {
                        let txt = state.read(cx).value();
                        if let Ok(parsed) = txt.trim().parse::<u32>() {
                            if (1..=600).contains(&parsed) {
                                if let Some(item) = this.cfg.scripts.get_mut(idx) {
                                    if item.timeout_secs != parsed {
                                        item.timeout_secs = parsed;
                                        this.persist_and_sync();
                                        cx.notify();
                                    }
                                }
                            }
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        let txt = state.read(cx).value();
                        let fallback = this
                            .cfg
                            .scripts
                            .get(idx)
                            .map(|s| s.timeout_secs)
                            .unwrap_or(30);
                        let clamped = txt.trim().parse::<u32>().unwrap_or(fallback).clamp(1, 600);
                        let formatted = clamped.to_string();
                        if txt.as_ref() != formatted {
                            state.update(cx, |s, cx| s.set_value(formatted, window, cx));
                        }
                        if let Some(item) = this.cfg.scripts.get_mut(idx) {
                            if item.timeout_secs != clamped {
                                item.timeout_secs = clamped;
                                this.persist_and_sync();
                            }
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

    fn sync_all_inputs_from_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pairs: Vec<(&Entity<InputState>, String)> = vec![
            (&self.inputs.light_hour, format!("{:02}", self.cfg.light_hour)),
            (&self.inputs.light_minute, format!("{:02}", self.cfg.light_minute)),
            (&self.inputs.dark_hour, format!("{:02}", self.cfg.dark_hour)),
            (&self.inputs.dark_minute, format!("{:02}", self.cfg.dark_minute)),
            (&self.inputs.postpone_hours, self.cfg.postpone_hours.to_string()),
            (&self.inputs.postpone_minutes, self.cfg.postpone_minutes.to_string()),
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
                self.cfg.ac_resume_delay_secs.to_string(),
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
            w.sync(&self.cfg.light_wallpaper_slot.solid_color, pal.border, pal.text);
        });
        self.solid_wheel_dark.update(cx, |w, _| {
            w.sync(&self.cfg.dark_wallpaper_slot.solid_color, pal.border, pal.text);
        });
    }

    fn start_live_ticker(&self, cx: &mut Context<Self>) {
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
                        rust_i18n::set_locale(resolve_locale(&app.cfg.language));
                        app.pending_input_sync = true;
                        dirty = true;
                    }

                    let prev_state = app.service_state;
                    app.refresh_service_status();
                    if app.service_state != prev_state {
                        dirty = true;
                    }

                    let next_status = load_daemon_status();
                    if next_status.hotkey_conflicts != app.daemon_status.hotkey_conflicts
                        || next_status.last_script_errors != app.daemon_status.last_script_errors
                        || next_status.detected_monitors != app.daemon_status.detected_monitors
                        || next_status.last_switch_epoch != app.daemon_status.last_switch_epoch
                        || next_status.last_switch_source != app.daemon_status.last_switch_source
                    {
                        app.daemon_status = next_status;
                        dirty = true;
                    }

                    let now = Self::now_epoch_secs();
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

    fn poll_updater(&mut self, cx: &mut Context<Self>) {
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

    fn now_epoch_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn tr(&self, key: &str) -> String {
        rust_i18n::t!(key).into_owned()
    }

    fn refresh_service_status(&mut self) {
        let running = ipc::is_daemon_running();
        let starting = self.service_state == ServiceState::Starting;
        self.service_state = ServiceState::derive(self.cfg.paused, running, starting);
        self.service_ram_mb = if running {
            ipc::daemon_ram_mb()
        } else {
            None
        };
    }

    fn refresh_cursor_preview(&mut self, scheme: &str, light: bool) {
        if let Some(p) = cursor_strip_preview(scheme, light) {
            self.cursor_strip_cache
                .insert((scheme.to_string(), light), p);
        }
        if !self.cursor_arrow_cache.contains_key(scheme) {
            if let Some(p) = cursor_arrow_preview(scheme) {
                self.cursor_arrow_cache.insert(scheme.to_string(), p);
            }
        }
    }

    fn persist_and_sync(&mut self) {
        let exe = ipc::locate_daemon_exe();
        sync_daemon_autostart(self.cfg.autostart && !self.cfg.paused, exe.as_ref());
        if save_config(&self.cfg).is_ok() {
            self.last_config_mtime = config_mtime();
            if self.cfg.paused {
                if ipc::is_daemon_running() {
                    ipc::send_ipc("OCASUM_QUIT");
                }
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
            self.daemon_status = load_daemon_status();
        }
    }

    fn switch_theme_mode(&mut self, target: ThemeMode, cx: &mut Context<Self>) {
        self.mode = target;
        sync_gpui_component_theme(target, cx);
        if !self.cfg.paused {
            ipc::trigger_mode(target == ThemeMode::Light);
        }
        cx.notify();
    }

    fn format_countdown(remaining_secs: u64) -> String {
        let h = remaining_secs / 3600;
        let m = (remaining_secs % 3600) / 60;
        let s = remaining_secs % 60;
        if h > 0 {
            format!("{h}h {m:02}m {s:02}s")
        } else {
            format!("{m}m {s:02}s")
        }
    }

    fn pick_wallpaper(&mut self, light: bool, cx: &mut Context<Self>) {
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

    fn pick_theme_file(&mut self, light: bool, cx: &mut Context<Self>) {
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

    fn pick_monitor_wallpaper(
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

    fn pick_blocked_process(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    FileDialog::new()
                        .add_filter("Executables", &["exe"])
                        .pick_file()
                })
                .await;
            if let Some(path) = picked {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    let name = name.to_string();
                    let _ = this.update(cx, |app, cx| {
                        app.add_blocked_process(&name);
                        cx.notify();
                    });
                }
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

    fn toggle_blocked_process(&mut self, name: &str) {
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

    fn pick_script_command(&mut self, idx: usize, cx: &mut Context<Self>) {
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
                        if let Some(stem) = stem {
                            if script.name == "Custom Script" || script.name.trim().is_empty() {
                                script.name = stem;
                            }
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

    fn pick_script_folder(&mut self, idx: usize, cx: &mut Context<Self>) {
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

    fn hotkeys_mut(&mut self, action: HotkeyAction) -> &mut Vec<HotkeyBinding> {
        match action {
            HotkeyAction::Toggle => &mut self.cfg.toggle_hotkeys,
            HotkeyAction::ForceLight => &mut self.cfg.force_light_hotkeys,
            HotkeyAction::ForceDark => &mut self.cfg.force_dark_hotkeys,
            HotkeyAction::ResetAuto => &mut self.cfg.reset_auto_hotkeys,
            HotkeyAction::Postpone => &mut self.cfg.postpone_hotkeys,
            HotkeyAction::PauseToggle => &mut self.cfg.pause_toggle_hotkeys,
        }
    }

    fn hotkeys(&self, action: HotkeyAction) -> &[HotkeyBinding] {
        match action {
            HotkeyAction::Toggle => &self.cfg.toggle_hotkeys,
            HotkeyAction::ForceLight => &self.cfg.force_light_hotkeys,
            HotkeyAction::ForceDark => &self.cfg.force_dark_hotkeys,
            HotkeyAction::ResetAuto => &self.cfg.reset_auto_hotkeys,
            HotkeyAction::Postpone => &self.cfg.postpone_hotkeys,
            HotkeyAction::PauseToggle => &self.cfg.pause_toggle_hotkeys,
        }
    }

    fn stop_recording(&mut self) {
        self.recorder = None;
        self.recording_target = None;
        self.recording_modifiers = 0;
    }

    fn start_recording(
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

    fn render_wheel_popover(
        id: impl Into<ElementId> + Clone,
        label: String,
        hex: &str,
        wheel: Entity<ColorWheelView>,
        pal: &UiPalette,
    ) -> impl IntoElement {
        let card_bg = pal.card_bg;
        let border = pal.border;
        let pop_id = id.clone().into();
        let preview_u32 = hex_to_u32(hex);

        let trigger = Button::new(id)
            .xsmall()
            .label(label)
            .child(
                div()
                    .size(px(12.0))
                    .rounded(px(radii::SM))
                    .bg(rgb(preview_u32))
                    .border_1()
                    .border_color(rgb(border)),
            );

        Popover::new(SharedString::from(format!("cpop:{pop_id:?}")))
            .appearance(false)
            .overlay_closable(true)
            .trigger(trigger)
            .content(move |_, _, _| {
                div()
                    .p(px(spacing::XL))
                    .rounded_lg()
                    .bg(rgb(card_bg))
                    .border_1()
                    .border_color(rgb(border))
                    .shadow_lg()
                    .child(wheel.clone())
            })
    }

    fn dropdown_select(
        id: impl Into<ElementId> + Clone,
        current_label: impl Into<SharedString>,
        options: Vec<(String, bool, Option<PathBuf>)>,
        min_width: f32,
        pal: &UiPalette,
        cx: &mut Context<Self>,
        on_pick: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let card_bg = pal.card_bg;
        let border = pal.border;
        let hover_bg = pal.surface_alt;
        let text_color = pal.text;
        let accent = pal.accent;
        let on_pick = Rc::new(on_pick);
        let weak = cx.weak_entity();
        let pop_id: ElementId = id.clone().into();
        let trigger = Button::new(id)
            .small()
            .label(current_label.into())
            .dropdown_caret(true);

        Popover::new(SharedString::from(format!("pop:{pop_id:?}")))
            .appearance(false)
            .overlay_closable(true)
            .trigger(trigger)
            .content(move |pop_state, _window, _cx| {
                let weak_inner = weak.clone();
                let pop_entity = _cx.entity().clone();
                let on_pick_outer = on_pick.clone();
                let mut list = div()
                    .flex()
                    .flex_col()
                    .min_w(px(min_width))
                    .max_w(px(layout::DROPDOWN_MAX_WIDTH))
                    .max_h(px(layout::DROPDOWN_MAX_HEIGHT))
                    .p(px(spacing::XS))
                    .rounded_lg()
                    .bg(rgb(card_bg))
                    .border_1()
                    .border_color(rgb(border))
                    .shadow_lg()
                    .gap(px(spacing::XXS))
                    .overflow_hidden();

                for (idx, (label, selected, preview_path)) in options.iter().enumerate() {
                    let weak_item = weak_inner.clone();
                    let pop_item = pop_entity.clone();
                    let on_pick_item = on_pick_outer.clone();
                    let lbl = truncate_text_end(label, 34);
                    let sel = *selected;
                    let preview = preview_path.clone();
                    let item = div()
                        .id(SharedString::from(format!("opt:{pop_id:?}:{idx}")))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(spacing::LG))
                        .w_full()
                        .min_w_0()
                        .px(px(spacing::LG))
                        .py(px(spacing::SM))
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .bg(rgb(if sel { hover_bg } else { card_bg }))
                        .text_color(rgb(text_color))
                        .hover(|s| s.bg(rgb(hover_bg)))
                        .on_click(move |_, window, cx| {
                            let _ = weak_item.update(cx, |this, cx| {
                                on_pick_item(this, idx, cx);
                                cx.notify();
                            });
                            let _ = pop_item.update(cx, |p, cx| {
                                p.dismiss(window, cx);
                            });
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(lbl),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(sizes::CURSOR_THUMB_BOX))
                                .flex_shrink_0()
                                .when(sel, |d| {
                                    d.child(
                                        Icon::new(IconName::Check)
                                            .size(px(sizes::ICON_SM))
                                            .text_color(rgb(accent)),
                                    )
                                })
                                .when(!sel && preview.is_some(), |d| {
                                    d.child(
                                        img(preview.unwrap())
                                            .size(px(sizes::CURSOR_THUMB))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                }),
                        );
                    list = list.child(item);
                }
                let _ = pop_state;
                list
            })
    }

    fn render_custom_titlebar(
        &self,
        pal: &UiPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_max = window.is_maximized();
        let is_dark = self.mode == ThemeMode::Dark;
        let hover_bg = pal.surface_alt;
        let danger_bg = pal.danger;

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(layout::TITLEBAR_HEIGHT))
            .px(px(spacing::XL))
            .bg(rgb(pal.chrome_bg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::MD))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .relative()
                            .size(px(sizes::TITLEBAR_ICON))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .absolute()
                                    .left(px(1.8))
                                    .top(px(1.8))
                                    .size(px(15.2))
                                    .rounded_full()
                                    .bg(linear_gradient(
                                        135.0,
                                        linear_color_stop(rgb(brand::ECLIPSE_HALO_START), 0.0),
                                        linear_color_stop(rgb(brand::ECLIPSE_HALO_END), 1.0),
                                    )),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(4.9))
                                    .top(px(4.9))
                                    .size(px(13.8))
                                    .rounded_full()
                                    .bg(linear_gradient(
                                        135.0,
                                        linear_color_stop(rgb(brand::ECLIPSE_BODY_START), 0.0),
                                        linear_color_stop(rgb(brand::ECLIPSE_BODY_END), 1.0),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(pal.text))
                            .child(brand::APP_NAME),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        div()
                            .id("titlebar-theme-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(sizes::TITLEBAR_BTN))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(hover_bg)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switch_theme_mode(this.mode.toggled(), cx);
                            }))
                            .child(
                                Icon::new(if is_dark {
                                    IconName::Moon
                                } else {
                                    IconName::Sun
                                })
                                .size(px(sizes::ICON_BASE))
                                .text_color(rgb(pal.text)),
                            ),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h(px(sizes::ICON_LG))
                            .mx(px(spacing::XS))
                            .bg(rgb(pal.border)),
                    )
                    .child(
                        div()
                            .id("win-btn-min")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(sizes::TITLEBAR_BTN))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(hover_bg)))
                            .on_click(|_, window, _| window.minimize_window())
                            .child(
                                Icon::new(IconName::Minus)
                                    .size(px(sizes::ICON_SM))
                                    .text_color(rgb(pal.text)),
                            ),
                    )
                    .child(
                        div()
                            .id("win-btn-max")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(sizes::TITLEBAR_BTN))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(hover_bg)))
                            .on_click(|_, window, _| window.zoom_window())
                            .child(
                                Icon::new(if is_max {
                                    IconName::Copy
                                } else {
                                    IconName::Square
                                })
                                .size(px(sizes::ICON_XS))
                                .text_color(rgb(pal.text)),
                            ),
                    )
                    .child(
                        div()
                            .id("win-btn-close")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(sizes::TITLEBAR_BTN))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(danger_bg)))
                            .on_click(|_, window, _| window.remove_window())
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(sizes::ICON_SM))
                                    .text_color(rgb(pal.text)),
                            ),
                    ),
            )
    }

    fn nav_item(
        &self,
        id: &'static str,
        page: NavPage,
        icon: IconName,
        label: String,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.page == page;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(spacing::LG))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px(px(spacing::LG))
            .py(px(spacing::MD))
            .rounded_md()
            .cursor_pointer()
            .bg(rgb(if active {
                pal.surface_alt
            } else {
                pal.chrome_bg
            }))
            .text_color(rgb(if active { pal.text } else { pal.muted }))
            .hover(|s| s.bg(rgb(pal.surface_alt)).text_color(rgb(pal.text)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.stop_recording();
                this.page = page;
                this.daemon_status = load_daemon_status();
                if page == NavPage::About {
                    this.refresh_service_status();
                }
                cx.notify();
            }))
            .child(
                Icon::new(icon)
                    .size(px(sizes::ICON_LG))
                    .flex_shrink_0()
                    .text_color(rgb(if active { pal.accent } else { pal.muted })),
            )
            .child(
                div()
                    .text_sm()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(truncate_text_end(&label, 22)),
            )
    }

    fn render_sidebar(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .justify_between()
            .w(px(layout::SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .px(px(spacing::LG))
            .py(px(spacing::LG))
            .bg(rgb(pal.chrome_bg))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XS))
                    .child(self.nav_item(
                        "nav-personalization",
                        NavPage::Personalization,
                        IconName::Palette,
                        self.tr("nav.personalization"),
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-conditions",
                        NavPage::Conditions,
                        IconName::SlidersHorizontal,
                        self.tr("nav.conditions"),
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-schedule",
                        NavPage::Schedule,
                        IconName::Clock,
                        self.tr("nav.schedule"),
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-hotkeys",
                        NavPage::Hotkeys,
                        IconName::Keyboard,
                        self.tr("nav.hotkeys"),
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-scripts",
                        NavPage::Scripts,
                        IconName::FileCode,
                        self.tr("nav.scripts"),
                        pal,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XS))
                    .pt(px(spacing::MD))
                    .border_t_1()
                    .border_color(rgb(pal.border))
                    .child(self.nav_item(
                        "nav-about",
                        NavPage::About,
                        IconName::Info,
                        self.tr("nav.about"),
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-settings",
                        NavPage::Settings,
                        IconName::Settings,
                        self.tr("nav.settings"),
                        pal,
                        cx,
                    )),
            )
    }

    fn setting_card(
        &self,
        pal: &UiPalette,
        icon: IconName,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        right: impl IntoElement,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .p(px(spacing::XXL))
            .rounded_lg()
            .bg(rgb(pal.card_bg))
            .border_1()
            .border_color(rgb(pal.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::XL))
                    .flex_1()
                    .min_w_0()
                    .child(
                        Icon::new(icon)
                            .size(px(sizes::ICON_XL))
                            .text_color(rgb(pal.muted))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::XXS))
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(pal.text))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(title.into()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(subtitle.into()),
                            ),
                    ),
            )
            .child(div().flex_shrink_0().child(right))
    }

    fn render_banner(
        &self,
        pal: &UiPalette,
        tone: u32,
        title: String,
        items: &[String],
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::SM))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .p(px(spacing::XL))
            .rounded_lg()
            .bg(rgb(pal.surface_alt))
            .border_1()
            .border_color(rgb(tone))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::MD))
                    .min_w_0()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size(px(sizes::ICON_BASE))
                            .flex_shrink_0()
                            .text_color(rgb(tone)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(tone))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(title),
                    ),
            )
            .children(items.iter().map(|line| {
                div()
                    .text_xs()
                    .text_color(rgb(pal.text))
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(truncate_text_end(line, 92))
            }))
    }

    fn step_time(hour: &mut u8, minute: &mut u8, delta_min: i32) {
        let total = ((*hour as i32) * 60 + (*minute as i32) + delta_min).rem_euclid(1440);
        *hour = (total / 60) as u8;
        *minute = (total % 60) as u8;
    }

    fn step_postpone(hours: &mut u32, minutes: &mut u32, delta_min: i32) {
        let cur = (*hours as i32) * 60 + (*minutes as i32);
        let next = (cur + delta_min).clamp(1, 23 * 60 + 59);
        *hours = (next / 60) as u32;
        *minutes = (next % 60) as u32;
    }

    fn clickable_numeric(
        &self,
        id: impl Into<ElementId>,
        field: EditField,
        display: String,
        state: &Entity<InputState>,
        width: f32,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.editing_field == Some(field) {
            div()
                .w(px(width))
                .flex_shrink_0()
                .child(Input::new(state).small())
                .into_any_element()
        } else {
            let state_click = state.clone();
            let hover_bg = pal.surface_alt;
            let text_c = pal.text;
            div()
                .id(id)
                .px(px(spacing::XS))
                .py(px(spacing::XXS))
                .rounded(px(radii::SM))
                .cursor_text()
                .text_sm()
                .text_color(rgb(text_c))
                .hover(move |s| s.bg(rgb(hover_bg)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.editing_field = Some(field);
                    let fh = state_click.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                }))
                .child(display)
                .into_any_element()
        }
    }

    fn render_wallpaper_panel(
        &self,
        light: bool,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let slot = if light {
            &self.cfg.light_wallpaper_slot
        } else {
            &self.cfg.dark_wallpaper_slot
        };
        let label = if light {
            self.tr("pers.wp.light_mode")
        } else {
            self.tr("pers.wp.dark_mode")
        };
        let mockup_bg = if light {
            colors::MOCKUP_BG_LIGHT
        } else {
            colors::MOCKUP_BG_DARK
        };
        let mockup_line = if light {
            colors::MOCKUP_LINE_LIGHT
        } else {
            colors::MOCKUP_LINE_DARK
        };
        let path_exists = !slot.path.is_empty() && PathBuf::from(&slot.path).exists();
        let solid_hex = slot.solid_color.clone();
        let solid_u32 = hex_to_u32(&solid_hex);
        let display_path = if slot.mode == WallpaperMode::SolidColor {
            format!("{}: {}", self.tr("pers.wp.solid_color"), solid_hex)
        } else if slot.path.is_empty() {
            self.tr("pers.wp.no_path")
        } else {
            truncate_path_left(&slot.path, 38)
        };

        let mode_opts: Vec<(String, bool, Option<PathBuf>)> = WallpaperMode::ALL
            .iter()
            .map(|m| (self.tr(m.i18n_key()), *m == slot.mode, None))
            .collect();
        let pos_opts: Vec<(String, bool, Option<PathBuf>)> = WallpaperPosition::ALL
            .iter()
            .map(|p| (self.tr(p.i18n_key()), *p == slot.position, None))
            .collect();

        let browse_id = if light {
            "wp-browse-light"
        } else {
            "wp-browse-dark"
        };
        let mode_id = if light {
            "wp-mode-light"
        } else {
            "wp-mode-dark"
        };
        let pos_id = if light { "wp-pos-light" } else { "wp-pos-dark" };
        let picker_id = if light {
            "wp-wheel-light"
        } else {
            "wp-wheel-dark"
        };
        let wheel = if light {
            self.solid_wheel_light.clone()
        } else {
            self.solid_wheel_dark.clone()
        };

        let is_solid = slot.mode == WallpaperMode::SolidColor;
        let is_picture = slot.mode == WallpaperMode::Picture;
        let is_spotlight = slot.mode == WallpaperMode::Spotlight;

        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(spacing::LG))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Icon::new(if light { IconName::Sun } else { IconName::Moon })
                            .size(px(sizes::ICON_MD))
                            .text_color(rgb(pal.accent)),
                    )
                    .child(div().text_sm().text_color(rgb(pal.text)).child(label)),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(layout::WALLPAPER_PREVIEW_HEIGHT))
                    .rounded_md()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .bg(rgb(solid_u32))
                    .when(is_picture && path_exists, |d| {
                        d.child(
                            img(PathBuf::from(&slot.path))
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .when(is_spotlight, |d| {
                        d.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child(self.tr("pers.wp.spotlight")),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .right(px(spacing::LG))
                            .bottom(px(spacing::LG))
                            .w(px(layout::MOCKUP_WIDTH))
                            .h(px(layout::MOCKUP_HEIGHT))
                            .p(px(spacing::SM))
                            .rounded_md()
                            .bg(rgb(mockup_bg))
                            .border_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XS))
                                    .child(
                                        div()
                                            .h(px(3.0))
                                            .w(px(44.0))
                                            .rounded_full()
                                            .bg(rgb(mockup_line)),
                                    )
                                    .child(
                                        div()
                                            .h(px(3.0))
                                            .w(px(56.0))
                                            .rounded_full()
                                            .bg(rgb(mockup_line)),
                                    )
                                    .child(
                                        div()
                                            .h(px(3.0))
                                            .w(px(36.0))
                                            .rounded_full()
                                            .bg(rgb(mockup_line)),
                                    ),
                            )
                            .child(
                                div().flex().justify_end().child(
                                    div()
                                        .h(px(6.0))
                                        .w(px(18.0))
                                        .rounded_sm()
                                        .bg(rgb(pal.accent)),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(display_path),
            )
            .when(is_solid, |d| {
                let text_c = pal.text;
                let border_c = pal.border;
                let current_hex = solid_hex.clone();
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(spacing::SM))
                        .children(swatches::SOLID_COLOR.iter().enumerate().map(|(i, hex)| {
                            let hex_s = (*hex).to_string();
                            let selected = current_hex.eq_ignore_ascii_case(hex);
                            let id_prefix = if light { "solid-l" } else { "solid-d" };
                            div()
                                .id((id_prefix, i))
                                .size(px(sizes::SWATCH_SM))
                                .rounded(px(radii::SM))
                                .bg(rgb(hex_to_u32(hex)))
                                .border_2()
                                .border_color(rgb(if selected { text_c } else { border_c }))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if light {
                                        this.cfg.light_wallpaper_slot.solid_color = hex_s.clone();
                                    } else {
                                        this.cfg.dark_wallpaper_slot.solid_color = hex_s.clone();
                                    }
                                    this.persist_and_sync();
                                    cx.notify();
                                }))
                        }))
                        .child(Self::render_wheel_popover(
                            picker_id,
                            self.tr("pers.wp.pick_color"),
                            &solid_hex,
                            wheel,
                            pal,
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Button::new(browse_id)
                            .small()
                            .primary()
                            .icon(Icon::new(IconName::FolderOpen))
                            .label(self.tr("common.browse"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pick_wallpaper(light, cx);
                            })),
                    )
                    .child(Self::dropdown_select(
                        mode_id,
                        self.tr(slot.mode.i18n_key()),
                        mode_opts,
                        150.0,
                        pal,
                        cx,
                        move |this, idx, _| {
                            let val = WallpaperMode::ALL[idx];
                            if light {
                                this.cfg.light_wallpaper_slot.mode = val;
                            } else {
                                this.cfg.dark_wallpaper_slot.mode = val;
                            }
                            this.persist_and_sync();
                        },
                    ))
                    .child(Self::dropdown_select(
                        pos_id,
                        self.tr(slot.position.i18n_key()),
                        pos_opts,
                        140.0,
                        pal,
                        cx,
                        move |this, idx, _| {
                            let val = WallpaperPosition::ALL[idx];
                            if light {
                                this.cfg.light_wallpaper_slot.position = val;
                            } else {
                                this.cfg.dark_wallpaper_slot.position = val;
                            }
                            this.persist_and_sync();
                        },
                    )),
            )
    }

    fn render_cursor_panel(
        &self,
        light: bool,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = if light {
            &self.cfg.light_cursor_scheme
        } else {
            &self.cfg.dark_cursor_scheme
        };
        let label = if light {
            self.tr("pers.cur.light")
        } else {
            self.tr("pers.cur.dark")
        };
        let preview_bg = if light {
            colors::CURSOR_BG_LIGHT_HEX
        } else {
            colors::CURSOR_BG_DARK_HEX
        };
        let preview_path = self
            .cursor_strip_cache
            .get(&(selected.clone(), light))
            .cloned();
        let options: Vec<(String, bool, Option<PathBuf>)> = self
            .cursor_schemes
            .iter()
            .map(|s| {
                let arrow = self.cursor_arrow_cache.get(s).cloned();
                (s.clone(), s == selected, arrow)
            })
            .collect();
        let trigger_label = if selected.is_empty() {
            self.tr("pers.cur.select")
        } else {
            truncate_text_end(selected, 30)
        };
        let drop_id = if light {
            "cur-drop-light"
        } else {
            "cur-drop-dark"
        };

        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(spacing::LG))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Icon::new(if light { IconName::Sun } else { IconName::Moon })
                            .size(px(sizes::ICON_MD))
                            .text_color(rgb(pal.accent)),
                    )
                    .child(div().text_sm().text_color(rgb(pal.text)).child(label)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(layout::CURSOR_PREVIEW_HEIGHT))
                    .rounded_md()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .bg(rgb(preview_bg))
                    .when_some(preview_path, |d, p| {
                        d.child(
                            img(p)
                                .h(px(layout::CURSOR_STRIP_HEIGHT))
                                .object_fit(ObjectFit::Contain),
                        )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .child(Self::dropdown_select(
                        drop_id,
                        trigger_label,
                        options,
                        240.0,
                        pal,
                        cx,
                        move |this, idx, _| {
                            if let Some(name) = this.cursor_schemes.get(idx).cloned() {
                                this.refresh_cursor_preview(&name, light);
                                if light {
                                    this.cfg.light_cursor_scheme = name;
                                } else {
                                    this.cfg.dark_cursor_scheme = name;
                                }
                                this.persist_and_sync();
                            }
                        },
                    )),
            )
    }

    fn render_personalization(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let edit_dark = self.accent_edit_dark;
        let active_hex = if edit_dark {
            &self.cfg.dark_accent_hex
        } else {
            &self.cfg.light_accent_hex
        };
        let active_auto_accent = if edit_dark {
            self.cfg.dark_auto_accent
        } else {
            self.cfg.light_auto_accent
        };
        let active_accent_wheel = if edit_dark {
            self.accent_wheel_dark.clone()
        } else {
            self.accent_wheel_light.clone()
        };
        let win_mode_opts: Vec<(String, bool, Option<PathBuf>)> = AreaBehavior::ALL
            .iter()
            .map(|b| (self.tr(b.i18n_key()), *b == self.cfg.windows_mode, None))
            .collect();
        let app_mode_opts: Vec<(String, bool, Option<PathBuf>)> = AreaBehavior::ALL
            .iter()
            .map(|b| (self.tr(b.i18n_key()), *b == self.cfg.apps_mode, None))
            .collect();

        let dark_only_label = self.tr("common.dark_only");
        let light_only_label = self.tr("common.light_only");
        let titlebar_scope_opts = vec![
            (dark_only_label.clone(), self.cfg.accent_titlebar_dark_only, None),
            (light_only_label.clone(), !self.cfg.accent_titlebar_dark_only, None),
        ];
        let taskbar_scope_opts = vec![
            (dark_only_label.clone(), self.cfg.accent_taskbar_dark_only, None),
            (light_only_label.clone(), !self.cfg.accent_taskbar_dark_only, None),
        ];
        let light_theme_label = if self.cfg.light_theme_path.is_empty() {
            self.tr("pers.wp.no_path")
        } else {
            truncate_path_left(&self.cfg.light_theme_path, 34)
        };
        let dark_theme_label = if self.cfg.dark_theme_path.is_empty() {
            self.tr("pers.wp.no_path")
        } else {
            truncate_path_left(&self.cfg.dark_theme_path, 34)
        };
        let wp_dim = if self.cfg.switch_wallpaper {
            1.0
        } else {
            layout::DIMMED_OPACITY
        };
        let cur_dim = if self.cfg.switch_cursors {
            1.0
        } else {
            layout::DIMMED_OPACITY
        };

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XXL))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XL))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(spacing::XXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::XL))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::XL))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        Icon::new(IconName::Image)
                                            .size(px(sizes::ICON_XL))
                                            .text_color(rgb(pal.muted))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(spacing::XXS))
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(pal.text))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("pers.wp.title")),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.muted))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("pers.wp.desc")),
                                            ),
                                    ),
                            )
                            .child(
                                Switch::new("sw-wallpaper")
                                    .checked(self.cfg.switch_wallpaper)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.switch_wallpaper = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::XL))
                            .w_full()
                            .min_w_0()
                            .opacity(wp_dim)
                            .child(
                                div()
                                    .flex()
                                    .gap(px(spacing::XXXL))
                                    .w_full()
                                    .min_w_0()
                                    .child(self.render_wallpaper_panel(true, pal, cx))
                                    .child(self.render_wallpaper_panel(false, pal, cx)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::MD))
                                    .pt(px(spacing::LG))
                                    .border_t_1()
                                    .border_color(rgb(pal.border))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(spacing::MD))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text))
                                                    .child(self.tr("pers.wp.use_theme_files")),
                                            )
                                            .child(
                                                Switch::new("sw-theme-files")
                                                    .checked(self.cfg.use_theme_files)
                                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                        this.cfg.use_theme_files = *v;
                                                        this.persist_and_sync();
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .when(self.cfg.use_theme_files, |d| {
                                        d.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(spacing::XL))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(spacing::MD))
                                                        .child(
                                                            div()
                                                                .min_w_0()
                                                                .overflow_hidden()
                                                                .whitespace_nowrap()
                                                                .text_xs()
                                                                .text_color(rgb(pal.muted))
                                                                .child(format!(
                                                                    "{}: {}",
                                                                    self.tr("pers.wp.theme_light"),
                                                                    light_theme_label
                                                                )),
                                                        )
                                                        .child(
                                                            Button::new("btn-theme-light")
                                                                .xsmall()
                                                                .label(self.tr("common.browse"))
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.pick_theme_file(
                                                                            true, cx,
                                                                        );
                                                                    },
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(spacing::MD))
                                                        .child(
                                                            div()
                                                                .min_w_0()
                                                                .overflow_hidden()
                                                                .whitespace_nowrap()
                                                                .text_xs()
                                                                .text_color(rgb(pal.muted))
                                                                .child(format!(
                                                                    "{}: {}",
                                                                    self.tr("pers.wp.theme_dark"),
                                                                    dark_theme_label
                                                                )),
                                                        )
                                                        .child(
                                                            Button::new("btn-theme-dark")
                                                                .xsmall()
                                                                .label(self.tr("common.browse"))
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.pick_theme_file(
                                                                            false, cx,
                                                                        );
                                                                    },
                                                                )),
                                                        ),
                                                ),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(spacing::MD))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text))
                                                    .child(self.tr("pers.wp.per_monitor")),
                                            )
                                            .child(
                                                Switch::new("sw-per-monitor")
                                                    .checked(self.cfg.per_monitor_wallpapers)
                                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                        this.cfg.per_monitor_wallpapers = *v;
                                                        this.persist_and_sync();
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .when(self.cfg.per_monitor_wallpapers, |d| {
                                        if self.daemon_status.detected_monitors.is_empty() {
                                            d.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.muted))
                                                    .child(self.tr("pers.wp.per_monitor_empty")),
                                            )
                                        } else {
                                            d.children(
                                                self.daemon_status
                                                    .detected_monitors
                                                    .iter()
                                                    .enumerate()
                                                    .map(|(mi, (mon_id, mon_label))| {
                                                        let slot = self
                                                            .cfg
                                                            .monitor_wallpapers
                                                            .iter()
                                                            .find(|m| m.monitor_id == *mon_id);
                                                        let l_lbl = slot
                                                            .filter(|s| !s.light_path.is_empty())
                                                            .map(|s| {
                                                                truncate_path_left(
                                                                    &s.light_path,
                                                                    22,
                                                                )
                                                            })
                                                            .unwrap_or_else(|| {
                                                                self.tr("common.not_set")
                                                            });
                                                        let d_lbl = slot
                                                            .filter(|s| !s.dark_path.is_empty())
                                                            .map(|s| {
                                                                truncate_path_left(&s.dark_path, 22)
                                                            })
                                                            .unwrap_or_else(|| {
                                                                self.tr("common.not_set")
                                                            });
                                                        let id_l = mon_id.clone();
                                                        let lbl_l = mon_label.clone();
                                                        let id_d = mon_id.clone();
                                                        let lbl_d = mon_label.clone();
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(px(spacing::MD))
                                                            .min_w_0()
                                                            .py(px(spacing::XS))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(rgb(pal.text))
                                                                    .min_w_0()
                                                                    .overflow_hidden()
                                                                    .whitespace_nowrap()
                                                                    .child(truncate_text_end(
                                                                        mon_label, 28,
                                                                    )),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(spacing::SM))
                                                                    .flex_shrink_0()
                                                                    .child(
                                                                        Button::new((
                                                                            "mon-wp-l", mi,
                                                                        ))
                                                                        .xsmall()
                                                                        .label(format!(
                                                                            "{}: {l_lbl}",
                                                                            self.tr("common.light")
                                                                        ))
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.pick_monitor_wallpaper(
                                                                                    id_l.clone(),
                                                                                    lbl_l.clone(),
                                                                                    true,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        )),
                                                                    )
                                                                    .child(
                                                                        Button::new((
                                                                            "mon-wp-d", mi,
                                                                        ))
                                                                        .xsmall()
                                                                        .label(format!(
                                                                            "{}: {d_lbl}",
                                                                            self.tr("common.dark")
                                                                        ))
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.pick_monitor_wallpaper(
                                                                                    id_d.clone(),
                                                                                    lbl_d.clone(),
                                                                                    false,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        )),
                                                                    ),
                                                            )
                                                    }),
                                            )
                                        }
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XL))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(spacing::XXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::XL))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::XL))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        Icon::new(IconName::MousePointer)
                                            .size(px(sizes::ICON_XL))
                                            .text_color(rgb(pal.muted))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(spacing::XXS))
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(pal.text))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("pers.cur.title")),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.muted))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("pers.cur.desc")),
                                            ),
                                    ),
                            )
                            .child(
                                Switch::new("sw-cursors")
                                    .checked(self.cfg.switch_cursors)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.switch_cursors = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(spacing::XXXL))
                            .w_full()
                            .min_w_0()
                            .opacity(cur_dim)
                            .child(self.render_cursor_panel(true, pal, cx))
                            .child(self.render_cursor_panel(false, pal, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::LG))
                    .p(px(spacing::XXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::LG))
                                    .child(
                                        Icon::new(IconName::Palette)
                                            .size(px(sizes::ICON_XL))
                                            .text_color(rgb(pal.muted)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(pal.text))
                                            .child(self.tr("pers.accent.title")),
                                    ),
                            )
                            .child(
                                Switch::new("sw-accent")
                                    .checked(self.cfg.switch_accent_color)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.switch_accent_color = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(spacing::SM))
                            .child(
                                Button::new("accent-tab-light")
                                    .small()
                                    .when(!edit_dark, |b| b.primary())
                                    .label(self.tr("pers.accent.light_tab"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.accent_edit_dark = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("accent-tab-dark")
                                    .small()
                                    .when(edit_dark, |b| b.primary())
                                    .label(self.tr("pers.accent.dark_tab"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.accent_edit_dark = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .ml(px(spacing::SM))
                                    .child(format!(
                                        "{}: {}",
                                        self.tr("pers.accent.selected"),
                                        active_hex
                                    )),
                            )
                            .child(Self::render_wheel_popover(
                                if edit_dark {
                                    "accent-wheel-pop-d"
                                } else {
                                    "accent-wheel-pop-l"
                                },
                                self.tr("pers.accent.picker"),
                                active_hex,
                                active_accent_wheel,
                                pal,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::LG))
                            .py(px(spacing::SM))
                            .px(px(spacing::LG))
                            .rounded_md()
                            .bg(rgb(pal.surface_alt))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.text))
                                            .child(if edit_dark {
                                                self.tr("pers.accent.auto_dark")
                                            } else {
                                                self.tr("pers.accent.auto_light")
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(self.tr("pers.accent.auto_desc")),
                                    ),
                            )
                            .child(
                                Switch::new("sw-auto-accent")
                                    .checked(active_auto_accent)
                                    .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                        if edit_dark {
                                            this.cfg.dark_auto_accent = *v;
                                        } else {
                                            this.cfg.light_auto_accent = *v;
                                        }
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(spacing::MD))
                            .children(swatches::ACCENT.iter().enumerate().map(|(idx, hex)| {
                                let hex_s = (*hex).to_string();
                                let selected = active_hex.eq_ignore_ascii_case(hex);
                                div()
                                    .id(("swatch", idx))
                                    .size(px(sizes::SWATCH_MD))
                                    .rounded_md()
                                    .bg(rgb(hex_to_u32(hex)))
                                    .border_2()
                                    .border_color(rgb(if selected { pal.text } else { pal.border }))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.accent_edit_dark {
                                            this.cfg.dark_accent_hex = hex_s.clone();
                                            this.cfg.dark_auto_accent = false;
                                        } else {
                                            this.cfg.light_accent_hex = hex_s.clone();
                                            this.cfg.light_auto_accent = false;
                                        }
                                        this.persist_and_sync();
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::MD))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(self.tr("pers.section.areas")),
                    )
                    .child(self.setting_card(
                        pal,
                        IconName::Monitor,
                        self.tr("pers.win_mode.title"),
                        self.tr("pers.win_mode.desc"),
                        Self::dropdown_select(
                            "dd-win-mode",
                            self.tr(self.cfg.windows_mode.i18n_key()),
                            win_mode_opts,
                            170.0,
                            pal,
                            cx,
                            |this, idx, _| {
                                this.cfg.windows_mode = AreaBehavior::ALL[idx];
                                this.persist_and_sync();
                            },
                        ),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::Layers,
                        self.tr("pers.app_mode.title"),
                        self.tr("pers.app_mode.desc"),
                        Self::dropdown_select(
                            "dd-app-mode",
                            self.tr(self.cfg.apps_mode.i18n_key()),
                            app_mode_opts,
                            170.0,
                            pal,
                            cx,
                            |this, idx, _| {
                                this.cfg.apps_mode = AreaBehavior::ALL[idx];
                                this.persist_and_sync();
                            },
                        ),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::PanelTop,
                        self.tr("pers.title_accent.title"),
                        self.tr("pers.title_accent.desc"),
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::MD))
                            .child(Self::dropdown_select(
                                "dd-title-accent-scope",
                                if self.cfg.accent_titlebar_dark_only {
                                    dark_only_label.clone()
                                } else {
                                    light_only_label.clone()
                                },
                                titlebar_scope_opts,
                                130.0,
                                pal,
                                cx,
                                |this, idx, _| {
                                    this.cfg.accent_titlebar_dark_only = idx == 0;
                                    this.persist_and_sync();
                                },
                            ))
                            .child(
                                Switch::new("sw-title-accent")
                                    .checked(self.cfg.accent_titlebar)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.accent_titlebar = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::PanelBottom,
                        self.tr("pers.taskbar_accent.title"),
                        self.tr("pers.taskbar_accent.desc"),
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::MD))
                            .child(Self::dropdown_select(
                                "dd-taskbar-accent-scope",
                                if self.cfg.accent_taskbar_dark_only {
                                    dark_only_label
                                } else {
                                    light_only_label
                                },
                                taskbar_scope_opts,
                                130.0,
                                pal,
                                cx,
                                |this, idx, _| {
                                    this.cfg.accent_taskbar_dark_only = idx == 0;
                                    this.persist_and_sync();
                                },
                            ))
                            .child(
                                Switch::new("sw-taskbar-accent")
                                    .checked(self.cfg.accent_taskbar)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.accent_taskbar = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::Timer,
                        self.tr("pers.taskbar_delay.title"),
                        self.tr("pers.taskbar_delay.desc"),
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::SM))
                            .child(
                                Button::new("taskbar-delay-m")
                                    .xsmall()
                                    .label("-100ms")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.taskbar_switch_delay_ms =
                                            this.cfg.taskbar_switch_delay_ms.saturating_sub(100);
                                        let v = this.cfg.taskbar_switch_delay_ms.to_string();
                                        this.inputs
                                            .taskbar_delay_ms
                                            .update(cx, |s, cx| s.set_value(v, window, cx));
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            )
                            .child(self.clickable_numeric(
                                "edit-taskbar-delay",
                                EditField::TaskbarDelayMs,
                                format!(
                                    "{}{}",
                                    self.cfg.taskbar_switch_delay_ms,
                                    self.tr("common.ms_short")
                                ),
                                &self.inputs.taskbar_delay_ms,
                                sizes::INPUT_DELAY_W,
                                pal,
                                cx,
                            ))
                            .child(
                                Button::new("taskbar-delay-p")
                                    .xsmall()
                                    .label("+100ms")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cfg.taskbar_switch_delay_ms =
                                            (this.cfg.taskbar_switch_delay_ms + 100).min(10_000);
                                        let v = this.cfg.taskbar_switch_delay_ms.to_string();
                                        this.inputs
                                            .taskbar_delay_ms
                                            .update(cx, |s, cx| s.set_value(v, window, cx));
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::Keyboard,
                        self.tr("pers.touch_kb.title"),
                        self.tr("pers.touch_kb.desc"),
                        Switch::new("sw-touch-kb")
                            .checked(self.cfg.switch_touch_keyboard)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.switch_touch_keyboard = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::Lock,
                        self.tr("pers.lockscreen.title"),
                        self.tr("pers.lockscreen.desc"),
                        Switch::new("sw-lockscreen")
                            .checked(self.cfg.switch_lockscreen)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.switch_lockscreen = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::Contrast,
                        self.tr("pers.color_filter.title"),
                        self.tr("pers.color_filter.desc"),
                        Switch::new("sw-color-filter")
                            .checked(self.cfg.dark_color_filter)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.dark_color_filter = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )),
            )
    }

    fn render_conditions(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::LG))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Gamepad2,
                self.tr("cond.games.title"),
                self.tr("cond.games.desc"),
                Checkbox::new("chk-games")
                    .checked(self.cfg.skip_on_games)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.skip_on_games = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::LG))
                    .w_full()
                    .min_w_0()
                    .p(px(spacing::XXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::XL))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::XL))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        Icon::new(IconName::Gauge)
                                            .size(px(sizes::ICON_XL))
                                            .text_color(rgb(pal.muted))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(spacing::XXS))
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(pal.text))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("cond.gpu.title")),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.muted))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("cond.gpu.desc")),
                                            ),
                                    ),
                            )
                            .child(
                                Checkbox::new("chk-gpu-gaming")
                                    .checked(self.cfg.gpu_gaming_enabled)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.gpu_gaming_enabled = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(self.cfg.gpu_gaming_enabled, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(spacing::XXXL))
                                .pt(px(spacing::MD))
                                .border_t_1()
                                .border_color(rgb(pal.border))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child(self.tr("cond.gpu.threshold")),
                                        )
                                        .child(
                                            Button::new("gpu-thr-m")
                                                .xsmall()
                                                .label("-5%")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.gpu_threshold_percent = this
                                                        .cfg
                                                        .gpu_threshold_percent
                                                        .saturating_sub(5)
                                                        .max(1);
                                                    let v =
                                                        this.cfg.gpu_threshold_percent.to_string();
                                                    this.inputs.gpu_threshold_percent.update(
                                                        cx,
                                                        |s, cx| s.set_value(v, window, cx),
                                                    );
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            "edit-gpu-thr",
                                            EditField::GpuThreshold,
                                            format!("{}%", self.cfg.gpu_threshold_percent),
                                            &self.inputs.gpu_threshold_percent,
                                            sizes::INPUT_NUM_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new("gpu-thr-p")
                                                .xsmall()
                                                .label("+5%")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.gpu_threshold_percent =
                                                        (this.cfg.gpu_threshold_percent + 5)
                                                            .min(100);
                                                    let v =
                                                        this.cfg.gpu_threshold_percent.to_string();
                                                    this.inputs.gpu_threshold_percent.update(
                                                        cx,
                                                        |s, cx| s.set_value(v, window, cx),
                                                    );
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child(self.tr("cond.gpu.sample")),
                                        )
                                        .child(
                                            Button::new("gpu-smp-m")
                                                .xsmall()
                                                .label("-1s")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.gpu_sample_secs = this
                                                        .cfg
                                                        .gpu_sample_secs
                                                        .saturating_sub(1)
                                                        .max(1);
                                                    let v = this.cfg.gpu_sample_secs.to_string();
                                                    this.inputs
                                                        .gpu_sample_secs
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            "edit-gpu-smp",
                                            EditField::GpuSampleSecs,
                                            format!(
                                                "{}{}",
                                                self.cfg.gpu_sample_secs,
                                                self.tr("common.seconds_short")
                                            ),
                                            &self.inputs.gpu_sample_secs,
                                            sizes::INPUT_NUM_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new("gpu-smp-p")
                                                .xsmall()
                                                .label("+1s")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.gpu_sample_secs =
                                                        (this.cfg.gpu_sample_secs + 1).min(60);
                                                    let v = this.cfg.gpu_sample_secs.to_string();
                                                    this.inputs
                                                        .gpu_sample_secs
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                    }),
            )
            .child(self.setting_card(
                pal,
                IconName::Monitor,
                self.tr("cond.procs.title"),
                self.tr("cond.procs.desc"),
                Checkbox::new("chk-procs")
                    .checked(self.cfg.skip_on_processes)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.skip_on_processes = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::LG))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(spacing::XXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::MD))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .child(self.tr("cond.procs.presets")),
                            )
                            .child(
                                Button::new("btn-add-proc-exe")
                                    .xsmall()
                                    .primary()
                                    .icon(Icon::new(IconName::Plus))
                                    .label(self.tr("cond.procs.add_exe"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pick_blocked_process(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(spacing::SM))
                            .children(PROCESS_PRESETS.iter().enumerate().map(|(i, exe)| {
                                let active = self
                                    .cfg
                                    .process_block_list
                                    .iter()
                                    .any(|p| p.eq_ignore_ascii_case(exe));
                                let exe_s = (*exe).to_string();
                                div()
                                    .id(("proc-preset", i))
                                    .px(px(spacing::MD))
                                    .py(px(spacing::XS))
                                    .rounded_md()
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(rgb(if active {
                                        pal.accent
                                    } else {
                                        pal.surface_alt
                                    }))
                                    .border_1()
                                    .border_color(rgb(if active {
                                        pal.accent
                                    } else {
                                        pal.border
                                    }))
                                    .text_color(rgb(if active {
                                        pal.accent_fg
                                    } else {
                                        pal.text
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_blocked_process(&exe_s);
                                        cx.notify();
                                    }))
                                    .child(*exe)
                            })),
                    )
                    .when(self.cfg.process_block_list.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child(self.tr("cond.procs.empty")),
                        )
                    })
                    .when(!self.cfg.process_block_list.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(spacing::XS))
                                .w_full()
                                .min_w_0()
                                .children(self.cfg.process_block_list.iter().enumerate().map(
                                    |(i, proc_name)| {
                                        let name = truncate_text_end(proc_name, 46);
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(spacing::MD))
                                            .w_full()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .px(px(spacing::LG))
                                            .py(px(spacing::SM))
                                            .rounded_md()
                                            .bg(rgb(pal.surface_alt))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text))
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(name),
                                            )
                                            .child(
                                                Button::new(("proc-rm", i))
                                                    .xsmall()
                                                    .icon(Icon::new(IconName::X))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if i < this.cfg.process_block_list.len() {
                                                            this.cfg.process_block_list.remove(i);
                                                            this.persist_and_sync();
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                    },
                                )),
                        )
                    }),
            )
            .child(self.setting_card(
                pal,
                IconName::Shield,
                self.tr("cond.rdp.title"),
                self.tr("cond.rdp.desc"),
                Checkbox::new("chk-rdp")
                    .checked(self.cfg.pause_on_rdp)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.pause_on_rdp = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Moon,
                self.tr("cond.idle.title"),
                self.tr("cond.idle.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Button::new("idle-minus")
                            .xsmall()
                            .label("-1m")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.idle_threshold_min =
                                    this.cfg.idle_threshold_min.saturating_sub(1).max(1);
                                let v = this.cfg.idle_threshold_min.to_string();
                                this.inputs
                                    .idle_threshold_min
                                    .update(cx, |s, cx| s.set_value(v, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(self.clickable_numeric(
                        "edit-idle-min",
                        EditField::IdleMin,
                        format!(
                            "{}{}",
                            self.cfg.idle_threshold_min,
                            self.tr("common.minutes_short")
                        ),
                        &self.inputs.idle_threshold_min,
                        sizes::INPUT_NUM_W,
                        pal,
                        cx,
                    ))
                    .child(
                        Button::new("idle-plus")
                            .xsmall()
                            .label("+1m")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.idle_threshold_min =
                                    (this.cfg.idle_threshold_min + 1).min(120);
                                let v = this.cfg.idle_threshold_min.to_string();
                                this.inputs
                                    .idle_threshold_min
                                    .update(cx, |s, cx| s.set_value(v, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("chk-idle")
                            .checked(self.cfg.require_idle)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.require_idle = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
            .child(self.setting_card(
                pal,
                IconName::Bell,
                self.tr("cond.notify.title"),
                self.tr("cond.notify.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Button::new("notify-minus")
                            .xsmall()
                            .label("-1m")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.notify_grace_min =
                                    this.cfg.notify_grace_min.saturating_sub(1).max(1);
                                let v = this.cfg.notify_grace_min.to_string();
                                this.inputs
                                    .notify_grace_min
                                    .update(cx, |s, cx| s.set_value(v, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(self.clickable_numeric(
                        "edit-notify-min",
                        EditField::NotifyGraceMin,
                        format!(
                            "{}{}",
                            self.cfg.notify_grace_min,
                            self.tr("common.minutes_short")
                        ),
                        &self.inputs.notify_grace_min,
                        sizes::INPUT_NUM_W,
                        pal,
                        cx,
                    ))
                    .child(
                        Button::new("notify-plus")
                            .xsmall()
                            .label("+1m")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.notify_grace_min = (this.cfg.notify_grace_min + 1).min(60);
                                let v = this.cfg.notify_grace_min.to_string();
                                this.inputs
                                    .notify_grace_min
                                    .update(cx, |s, cx| s.set_value(v, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("chk-notify")
                            .checked(self.cfg.notify_before_switch)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.notify_before_switch = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
            .child(self.setting_card(
                pal,
                IconName::Zap,
                self.tr("cond.saver.title"),
                self.tr("cond.saver.desc"),
                Checkbox::new("chk-saver")
                    .checked(self.cfg.dark_on_energy_saver)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.dark_on_energy_saver = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .pt(px(spacing::MD))
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(self.tr("cond.section.battery")),
            )
            .child(self.setting_card(
                pal,
                IconName::Battery,
                self.tr("cond.battery.title"),
                self.tr("cond.battery.desc"),
                Checkbox::new("chk-battery")
                    .checked(self.cfg.dark_on_battery)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.dark_on_battery = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Timer,
                self.tr("cond.ac_delay.title"),
                self.tr("cond.ac_delay.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Button::new("ac-delay-m")
                            .xsmall()
                            .label("-5s")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.ac_resume_delay_secs =
                                    this.cfg.ac_resume_delay_secs.saturating_sub(5);
                                let v = this.cfg.ac_resume_delay_secs.to_string();
                                this.inputs
                                    .ac_resume_delay_secs
                                    .update(cx, |s, cx| s.set_value(v, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(self.clickable_numeric(
                        "edit-ac-delay",
                        EditField::AcResumeDelay,
                        format!(
                            "{}{}",
                            self.cfg.ac_resume_delay_secs,
                            self.tr("common.seconds_short")
                        ),
                        &self.inputs.ac_resume_delay_secs,
                        sizes::INPUT_NUM_W,
                        pal,
                        cx,
                    ))
                    .child(
                        Button::new("ac-delay-p")
                            .xsmall()
                            .label("+5s")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.ac_resume_delay_secs =
                                    (this.cfg.ac_resume_delay_secs + 5).min(300);
                                let v = this.cfg.ac_resume_delay_secs.to_string();
                                this.inputs
                                    .ac_resume_delay_secs
                                    .update(cx, |s, cx| s.set_value(v, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
    }

    fn render_time_pair_slot(
        &self,
        light: bool,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (icon, label, hour, minute, h_field, m_field, h_in, m_in, btn_m, btn_p, id_h, id_m) =
            if light {
                (
                    IconName::Sun,
                    self.tr("common.light"),
                    self.cfg.light_hour,
                    self.cfg.light_minute,
                    EditField::LightHour,
                    EditField::LightMinute,
                    &self.inputs.light_hour,
                    &self.inputs.light_minute,
                    "t-light-m",
                    "t-light-p",
                    "edit-light-h",
                    "edit-light-m",
                )
            } else {
                (
                    IconName::Moon,
                    self.tr("common.dark"),
                    self.cfg.dark_hour,
                    self.cfg.dark_minute,
                    EditField::DarkHour,
                    EditField::DarkMinute,
                    &self.inputs.dark_hour,
                    &self.inputs.dark_minute,
                    "t-dark-m",
                    "t-dark-p",
                    "edit-dark-h",
                    "edit-dark-m",
                )
            };

        div()
            .flex()
            .items_center()
            .gap(px(spacing::MD))
            .child(
                Icon::new(icon)
                    .size(px(sizes::ICON_BASE))
                    .text_color(rgb(pal.accent)),
            )
            .child(div().text_sm().text_color(rgb(pal.text)).child(label))
            .child(
                Button::new(btn_m)
                    .xsmall()
                    .label("-15m")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if light {
                            Self::step_time(
                                &mut this.cfg.light_hour,
                                &mut this.cfg.light_minute,
                                -15,
                            );
                            let hh = format!("{:02}", this.cfg.light_hour);
                            let mm = format!("{:02}", this.cfg.light_minute);
                            this.inputs
                                .light_hour
                                .update(cx, |s, cx| s.set_value(hh, window, cx));
                            this.inputs
                                .light_minute
                                .update(cx, |s, cx| s.set_value(mm, window, cx));
                        } else {
                            Self::step_time(
                                &mut this.cfg.dark_hour,
                                &mut this.cfg.dark_minute,
                                -15,
                            );
                            let hh = format!("{:02}", this.cfg.dark_hour);
                            let mm = format!("{:02}", this.cfg.dark_minute);
                            this.inputs
                                .dark_hour
                                .update(cx, |s, cx| s.set_value(hh, window, cx));
                            this.inputs
                                .dark_minute
                                .update(cx, |s, cx| s.set_value(mm, window, cx));
                        }
                        this.persist_and_sync();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::XXS))
                    .child(self.clickable_numeric(
                        id_h,
                        h_field,
                        format!("{hour:02}"),
                        h_in,
                        sizes::INPUT_TIME_W,
                        pal,
                        cx,
                    ))
                    .child(div().text_sm().text_color(rgb(pal.muted)).child(":"))
                    .child(self.clickable_numeric(
                        id_m,
                        m_field,
                        format!("{minute:02}"),
                        m_in,
                        sizes::INPUT_TIME_W,
                        pal,
                        cx,
                    )),
            )
            .child(
                Button::new(btn_p)
                    .xsmall()
                    .label("+15m")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if light {
                            Self::step_time(
                                &mut this.cfg.light_hour,
                                &mut this.cfg.light_minute,
                                15,
                            );
                            let hh = format!("{:02}", this.cfg.light_hour);
                            let mm = format!("{:02}", this.cfg.light_minute);
                            this.inputs
                                .light_hour
                                .update(cx, |s, cx| s.set_value(hh, window, cx));
                            this.inputs
                                .light_minute
                                .update(cx, |s, cx| s.set_value(mm, window, cx));
                        } else {
                            Self::step_time(
                                &mut this.cfg.dark_hour,
                                &mut this.cfg.dark_minute,
                                15,
                            );
                            let hh = format!("{:02}", this.cfg.dark_hour);
                            let mm = format!("{:02}", this.cfg.dark_minute);
                            this.inputs
                                .dark_hour
                                .update(cx, |s, cx| s.set_value(hh, window, cx));
                            this.inputs
                                .dark_minute
                                .update(cx, |s, cx| s.set_value(mm, window, cx));
                        }
                        this.persist_and_sync();
                        cx.notify();
                    })),
            )
    }

    fn render_schedule(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let now_s = Self::now_epoch_secs();
        let is_postponed = self.cfg.postponed_until_epoch > now_s;
        let postpone_subtitle = if is_postponed {
            let rem = self.cfg.postponed_until_epoch - now_s;
            format!(
                "{} — {} {}",
                self.tr("sched.postpone.active"),
                Self::format_countdown(rem),
                self.tr("common.remaining")
            )
        } else {
            self.tr("sched.postpone.inactive")
        };
        let force_opts: Vec<(String, bool, Option<PathBuf>)> = ForceMode::ALL
            .iter()
            .map(|f| (self.tr(f.i18n_key()), *f == self.cfg.force_mode, None))
            .collect();
        let show_coords = self.cfg.schedule_mode == ScheduleMode::Coordinates;
        let show_als = self.cfg.schedule_mode == ScheduleMode::AmbientSensor;

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Clock,
                self.tr("sched.auto.title"),
                self.tr("sched.auto.desc"),
                Switch::new("sw-auto-switch")
                    .checked(self.cfg.schedule_enabled)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.schedule_enabled = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::SlidersHorizontal,
                self.tr("sched.force.title"),
                self.tr("sched.force.desc"),
                Self::dropdown_select(
                    "dd-force-mode",
                    self.tr(self.cfg.force_mode.i18n_key()),
                    force_opts,
                    160.0,
                    pal,
                    cx,
                    |this, idx, _| {
                        this.cfg.force_mode = ForceMode::ALL[idx];
                        this.persist_and_sync();
                    },
                ),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::MD))
                    .w_full()
                    .min_w_0()
                    .p(px(spacing::XXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(self.tr("sched.section.mode")),
                    )
                    .children(ScheduleMode::ALL.into_iter().enumerate().map(|(i, m)| {
                        let active = self.cfg.schedule_mode == m;
                        div()
                            .id(("sched-mode", i))
                            .flex()
                            .items_center()
                            .gap(px(spacing::LG))
                            .px(px(spacing::LG))
                            .py(px(7.0))
                            .rounded_md()
                            .cursor_pointer()
                            .bg(rgb(if active {
                                pal.surface_alt
                            } else {
                                pal.card_bg
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cfg.schedule_mode = m;
                                this.persist_and_sync();
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size(px(sizes::RADIO_OUTER))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(rgb(if active {
                                        pal.accent
                                    } else {
                                        pal.border
                                    }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(active, |d| {
                                        d.child(
                                            div()
                                                .size(px(sizes::RADIO_INNER))
                                                .rounded_full()
                                                .bg(rgb(pal.accent)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(pal.text))
                                    .child(self.tr(m.i18n_key())),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(spacing::MD))
                            .pt(px(spacing::LG))
                            .mt(px(spacing::XS))
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .child(self.render_time_pair_slot(true, pal, cx))
                            .child(self.render_time_pair_slot(false, pal, cx)),
                    ),
            )
            .when(show_coords, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(spacing::LG))
                        .w_full()
                        .min_w_0()
                        .p(px(spacing::XXL))
                        .rounded_lg()
                        .bg(rgb(pal.card_bg))
                        .border_1()
                        .border_color(rgb(pal.border))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(spacing::MD))
                                .child(
                                    Icon::new(IconName::MapPin)
                                        .size(px(sizes::ICON_BASE))
                                        .text_color(rgb(pal.accent)),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(pal.text))
                                        .child(self.tr("sched.coords.title")),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(spacing::MD))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child(self.tr("sched.coords.lat")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            Button::new("lat-m")
                                                .xsmall()
                                                .label("-0.5°")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.latitude =
                                                        (this.cfg.latitude - 0.5).clamp(-90.0, 90.0);
                                                    let v = format!("{:.2}", this.cfg.latitude);
                                                    this.inputs
                                                        .latitude
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            "edit-lat",
                                            EditField::Latitude,
                                            format!("{:.2}°", self.cfg.latitude),
                                            &self.inputs.latitude,
                                            sizes::INPUT_COORD_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new("lat-p")
                                                .xsmall()
                                                .label("+0.5°")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.latitude =
                                                        (this.cfg.latitude + 0.5).clamp(-90.0, 90.0);
                                                    let v = format!("{:.2}", this.cfg.latitude);
                                                    this.inputs
                                                        .latitude
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(spacing::MD))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child(self.tr("sched.coords.lon")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            Button::new("lon-m")
                                                .xsmall()
                                                .label("-0.5°")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.longitude = (this.cfg.longitude - 0.5)
                                                        .clamp(-180.0, 180.0);
                                                    let v = format!("{:.2}", this.cfg.longitude);
                                                    this.inputs
                                                        .longitude
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            "edit-lon",
                                            EditField::Longitude,
                                            format!("{:.2}°", self.cfg.longitude),
                                            &self.inputs.longitude,
                                            sizes::INPUT_COORD_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new("lon-p")
                                                .xsmall()
                                                .label("+0.5°")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.longitude = (this.cfg.longitude + 0.5)
                                                        .clamp(-180.0, 180.0);
                                                    let v = format!("{:.2}", this.cfg.longitude);
                                                    this.inputs
                                                        .longitude
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(spacing::MD))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child(self.tr("sched.coords.sunrise_off")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            Button::new("rise-off-m")
                                                .xsmall()
                                                .label("-5m")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.sunrise_offset_min =
                                                        (this.cfg.sunrise_offset_min - 5)
                                                            .clamp(-120, 120);
                                                    let v = this.cfg.sunrise_offset_min.to_string();
                                                    this.inputs.sunrise_offset_min.update(
                                                        cx,
                                                        |s, cx| s.set_value(v, window, cx),
                                                    );
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            "edit-rise-off",
                                            EditField::SunriseOffset,
                                            format!(
                                                "{}{}",
                                                self.cfg.sunrise_offset_min,
                                                self.tr("common.minutes_short")
                                            ),
                                            &self.inputs.sunrise_offset_min,
                                            sizes::INPUT_NUM_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new("rise-off-p")
                                                .xsmall()
                                                .label("+5m")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.sunrise_offset_min =
                                                        (this.cfg.sunrise_offset_min + 5)
                                                            .clamp(-120, 120);
                                                    let v = this.cfg.sunrise_offset_min.to_string();
                                                    this.inputs.sunrise_offset_min.update(
                                                        cx,
                                                        |s, cx| s.set_value(v, window, cx),
                                                    );
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(spacing::MD))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child(self.tr("sched.coords.sunset_off")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            Button::new("set-off-m")
                                                .xsmall()
                                                .label("-5m")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.sunset_offset_min =
                                                        (this.cfg.sunset_offset_min - 5)
                                                            .clamp(-120, 120);
                                                    let v = this.cfg.sunset_offset_min.to_string();
                                                    this.inputs.sunset_offset_min.update(
                                                        cx,
                                                        |s, cx| s.set_value(v, window, cx),
                                                    );
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            "edit-set-off",
                                            EditField::SunsetOffset,
                                            format!(
                                                "{}{}",
                                                self.cfg.sunset_offset_min,
                                                self.tr("common.minutes_short")
                                            ),
                                            &self.inputs.sunset_offset_min,
                                            sizes::INPUT_NUM_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new("set-off-p")
                                                .xsmall()
                                                .label("+5m")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.sunset_offset_min =
                                                        (this.cfg.sunset_offset_min + 5)
                                                            .clamp(-120, 120);
                                                    let v = this.cfg.sunset_offset_min.to_string();
                                                    this.inputs.sunset_offset_min.update(
                                                        cx,
                                                        |s, cx| s.set_value(v, window, cx),
                                                    );
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            .when(show_als, |d| {
                d.child(self.setting_card(
                    pal,
                    IconName::Sun,
                    self.tr("sched.als.title"),
                    self.tr("sched.als.desc"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing::SM))
                        .child(
                            Button::new("als-lux-m")
                                .xsmall()
                                .label("-25")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cfg.als_lux_threshold =
                                        this.cfg.als_lux_threshold.saturating_sub(25).max(1);
                                    let v = this.cfg.als_lux_threshold.to_string();
                                    this.inputs
                                        .als_lux_threshold
                                        .update(cx, |s, cx| s.set_value(v, window, cx));
                                    this.persist_and_sync();
                                    cx.notify();
                                })),
                        )
                        .child(self.clickable_numeric(
                            "edit-als-lux",
                            EditField::AlsLux,
                            format!(
                                "{} {}",
                                self.cfg.als_lux_threshold,
                                self.tr("sched.als.lux")
                            ),
                            &self.inputs.als_lux_threshold,
                            sizes::INPUT_NUM_W,
                            pal,
                            cx,
                        ))
                        .child(
                            Button::new("als-lux-p")
                                .xsmall()
                                .label("+25")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cfg.als_lux_threshold =
                                        (this.cfg.als_lux_threshold + 25).min(2000);
                                    let v = this.cfg.als_lux_threshold.to_string();
                                    this.inputs
                                        .als_lux_threshold
                                        .update(cx, |s, cx| s.set_value(v, window, cx));
                                    this.persist_and_sync();
                                    cx.notify();
                                })),
                        ),
                ))
            })
            .child(self.setting_card(
                pal,
                IconName::Pause,
                self.tr("sched.postpone.title"),
                postpone_subtitle,
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(
                        Button::new("postpone-m")
                            .xsmall()
                            .label("-15m")
                            .on_click(cx.listener(|this, _, window, cx| {
                                Self::step_postpone(
                                    &mut this.cfg.postpone_hours,
                                    &mut this.cfg.postpone_minutes,
                                    -15,
                                );
                                let h = this.cfg.postpone_hours.to_string();
                                let m = this.cfg.postpone_minutes.to_string();
                                this.inputs
                                    .postpone_hours
                                    .update(cx, |s, cx| s.set_value(h, window, cx));
                                this.inputs
                                    .postpone_minutes
                                    .update(cx, |s, cx| s.set_value(m, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::XXS))
                            .child(self.clickable_numeric(
                                "edit-postpone-h",
                                EditField::PostponeHours,
                                format!(
                                    "{}{}",
                                    self.cfg.postpone_hours,
                                    self.tr("common.hours_short")
                                ),
                                &self.inputs.postpone_hours,
                                sizes::INPUT_TIME_W,
                                pal,
                                cx,
                            ))
                            .child(self.clickable_numeric(
                                "edit-postpone-m",
                                EditField::PostponeMinutes,
                                format!(
                                    "{:02}{}",
                                    self.cfg.postpone_minutes,
                                    self.tr("common.minutes_short")
                                ),
                                &self.inputs.postpone_minutes,
                                sizes::INPUT_TIME_W,
                                pal,
                                cx,
                            )),
                    )
                    .child(
                        Button::new("postpone-p")
                            .xsmall()
                            .label("+15m")
                            .on_click(cx.listener(|this, _, window, cx| {
                                Self::step_postpone(
                                    &mut this.cfg.postpone_hours,
                                    &mut this.cfg.postpone_minutes,
                                    15,
                                );
                                let h = this.cfg.postpone_hours.to_string();
                                let m = this.cfg.postpone_minutes.to_string();
                                this.inputs
                                    .postpone_hours
                                    .update(cx, |s, cx| s.set_value(h, window, cx));
                                this.inputs
                                    .postpone_minutes
                                    .update(cx, |s, cx| s.set_value(m, window, cx));
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new("sw-postpone")
                            .checked(is_postponed)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                if *v {
                                    let secs = (this.cfg.postpone_hours as u64) * 3600
                                        + (this.cfg.postpone_minutes as u64) * 60;
                                    this.cfg.postponed_until_epoch =
                                        Self::now_epoch_secs() + secs.max(60);
                                } else {
                                    this.cfg.postponed_until_epoch = 0;
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
    }

    fn render_hotkey_row(
        &self,
        action: HotkeyAction,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bindings = self.hotkeys(action).to_vec();
        let hovered = self.hovered_hotkey_row == Some(action);
        let is_recording_row = self.recording_target.is_some_and(|t| t.action == action);
        let is_adding = self
            .recording_target
            .is_some_and(|t| t.action == action && t.slot_index.is_none());
        let hover_bg = pal.surface_alt;
        let accent = pal.accent;
        let text_color = pal.text;
        let muted = pal.muted;
        let border = pal.border;
        let card_bg = pal.card_bg;
        let row_id = action.row_id();
        let not_set = self.tr("common.not_set");
        let label = self.tr(action.i18n_key());

        let mut right_items = div()
            .flex()
            .items_center()
            .gap(px(spacing::SM))
            .flex_shrink_0();

        if hovered && !is_recording_row {
            right_items = right_items.child(
                div()
                    .id(SharedString::from(format!("{row_id}-add")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(sizes::HK_ACTION_BTN))
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(rgb(muted))
                    .hover(move |s| s.bg(rgb(hover_bg)).text_color(rgb(text_color)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_recording(
                            RecordingTarget {
                                action,
                                slot_index: None,
                            },
                            window,
                            cx,
                        );
                    }))
                    .child(Icon::new(IconName::Plus).size(px(sizes::ICON_SM))),
            );
        }

        if bindings.is_empty() && !is_adding {
            right_items = right_items.child(
                div()
                    .id(SharedString::from(format!("{row_id}-empty")))
                    .px(px(spacing::MD))
                    .py(px(3.0))
                    .rounded_md()
                    .text_xs()
                    .text_color(rgb(muted))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover_bg)).text_color(rgb(text_color)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_recording(
                            RecordingTarget {
                                action,
                                slot_index: Some(0),
                            },
                            window,
                            cx,
                        );
                    }))
                    .child(not_set),
            );
        } else {
            for (idx, binding) in bindings.iter().enumerate() {
                let is_rec_slot = self
                    .recording_target
                    .is_some_and(|t| t.action == action && t.slot_index == Some(idx));
                let pill_text = if is_rec_slot {
                    modifiers_preview_label(self.recording_modifiers)
                } else {
                    hotkey_binding_label(*binding)
                };
                right_items = right_items.child(
                    div()
                        .id(SharedString::from(format!("{row_id}-pill-{idx}")))
                        .px(px(spacing::MD))
                        .py(px(3.0))
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .bg(rgb(hover_bg))
                        .border_1()
                        .border_color(rgb(if is_rec_slot { accent } else { border }))
                        .text_color(rgb(if is_rec_slot { accent } else { text_color }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_recording(
                                RecordingTarget {
                                    action,
                                    slot_index: Some(idx),
                                },
                                window,
                                cx,
                            );
                        }))
                        .child(pill_text),
                );
            }
            if is_adding {
                right_items = right_items.child(
                    div()
                        .px(px(spacing::MD))
                        .py(px(3.0))
                        .rounded_md()
                        .text_xs()
                        .bg(rgb(hover_bg))
                        .border_1()
                        .border_color(rgb(accent))
                        .text_color(rgb(accent))
                        .child(modifiers_preview_label(self.recording_modifiers)),
                );
            }
            if hovered && !is_recording_row {
                right_items = right_items.child(
                    div()
                        .id(SharedString::from(format!("{row_id}-clear")))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(sizes::HK_ACTION_BTN))
                        .rounded_sm()
                        .cursor_pointer()
                        .text_color(rgb(muted))
                        .hover(move |s| s.bg(rgb(hover_bg)).text_color(rgb(text_color)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.hotkeys_mut(action).clear();
                            this.persist_and_sync();
                            cx.notify();
                        }))
                        .child(Icon::new(IconName::X).size(px(sizes::ICON_SM))),
                );
            }
        }

        div()
            .id(row_id)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px(px(spacing::XXL))
            .py(px(11.0))
            .bg(rgb(if hovered { hover_bg } else { card_bg }))
            .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                if *is_hovered {
                    this.hovered_hotkey_row = Some(action);
                } else if this.hovered_hotkey_row == Some(action) {
                    this.hovered_hotkey_row = None;
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::LG))
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        Icon::new(action.icon())
                            .size(px(sizes::ICON_LG))
                            .flex_shrink_0()
                            .text_color(rgb(muted)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(text_color))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(label),
                    ),
            )
            .child(right_items)
    }

    fn render_hotkeys(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = if self.recording_target.is_some() {
            self.tr("hk.hint.recording")
        } else {
            self.tr("hk.hint.idle")
        };

        let mut list = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(rgb(pal.border))
            .bg(rgb(pal.card_bg));

        for (i, action) in HotkeyAction::ALL.into_iter().enumerate() {
            if i > 0 {
                list = list.child(div().w_full().h(px(1.0)).bg(rgb(pal.border)));
            }
            list = list.child(self.render_hotkey_row(action, pal, cx));
        }

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Keyboard,
                self.tr("hk.enable.title"),
                self.tr("hk.enable.desc"),
                Switch::new("sw-hotkeys")
                    .checked(self.cfg.hotkey_enabled)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.hotkey_enabled = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .when(!self.daemon_status.hotkey_conflicts.is_empty(), |d| {
                d.child(self.render_banner(
                    pal,
                    pal.warn,
                    format!(
                        "{} ({})",
                        self.tr("hk.conflict.title"),
                        self.daemon_status.hotkey_conflicts.len()
                    ),
                    &self.daemon_status.hotkey_conflicts,
                ))
            })
            .child(list)
            .child(div().text_xs().text_color(rgb(pal.muted)).child(hint))
    }

    fn render_scripts(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Terminal,
                self.tr("scripts.enable.title"),
                self.tr("scripts.enable.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::MD))
                    .child(
                        Button::new("btn-add-script")
                            .small()
                            .primary()
                            .icon(Icon::new(IconName::Plus))
                            .label(self.tr("scripts.add"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.scripts.push(CustomScript::default());
                                this.rebuild_script_timeout_inputs(window, cx);
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new("sw-scripts")
                            .checked(self.cfg.scripts_enabled)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.scripts_enabled = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
            .when(!self.daemon_status.last_script_errors.is_empty(), |d| {
                d.child(self.render_banner(
                    pal,
                    pal.danger,
                    format!(
                        "{} ({})",
                        self.tr("scripts.errors.title"),
                        self.daemon_status.last_script_errors.len()
                    ),
                    &self.daemon_status.last_script_errors,
                ))
            })
            .when(self.cfg.scripts.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(spacing::XL))
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .p(px(spacing::XXXL))
                        .rounded_lg()
                        .bg(rgb(pal.card_bg))
                        .border_1()
                        .border_color(rgb(pal.border))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .min_w_0()
                                .overflow_hidden()
                                .child(self.tr("scripts.empty")),
                        )
                        .child(
                            Button::new("btn-scripts-cfg")
                                .small()
                                .label(self.tr("common.open_folder"))
                                .on_click(|_, _, _| ipc::open_config_folder()),
                        ),
                )
            })
            .children(self.cfg.scripts.iter().enumerate().map(|(i, s)| {
                let enabled = s.enabled;
                let name = truncate_text_end(&s.name, 42);
                let cmd_display = if s.command.trim().is_empty() {
                    self.tr("scripts.no_cmd")
                } else {
                    truncate_path_left(&s.command, 46)
                };
                let dir_display = if s.working_directory.trim().is_empty() {
                    String::new()
                } else {
                    truncate_path_left(&s.working_directory, 42)
                };
                let allowed = s.allowed_sources.clone();
                let all_sources_active = allowed.is_empty();
                let script_clone = s.clone();
                let timeout_input = self.inputs.script_timeouts.get(i).cloned();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::LG))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(spacing::XL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::XL))
                            .w_full()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XXS))
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(pal.text))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(cmd_display),
                                    )
                                    .when(!dir_display.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .child(dir_display),
                                        )
                                    }),
                            )
                            .child(
                                Switch::new(("sw-script-item", i))
                                    .checked(enabled)
                                    .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                        if let Some(item) = this.cfg.scripts.get_mut(i) {
                                            item.enabled = *v;
                                        }
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(spacing::SM))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .child(self.tr("scripts.sources")),
                            )
                            .children(SwitchSource::ALL.into_iter().enumerate().map(|(si, src)| {
                                let is_on = allowed.contains(&src);
                                div()
                                    .id(SharedString::from(format!("scr-src-{i}-{si}")))
                                    .px(px(7.0))
                                    .py(px(3.0))
                                    .rounded_md()
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(rgb(if is_on {
                                        pal.accent
                                    } else {
                                        pal.surface_alt
                                    }))
                                    .border_1()
                                    .border_color(rgb(if is_on {
                                        pal.accent
                                    } else {
                                        pal.border
                                    }))
                                    .text_color(rgb(if is_on {
                                        pal.accent_fg
                                    } else {
                                        pal.text
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(item) = this.cfg.scripts.get_mut(i) {
                                            if let Some(pos) =
                                                item.allowed_sources.iter().position(|x| *x == src)
                                            {
                                                item.allowed_sources.remove(pos);
                                            } else {
                                                item.allowed_sources.push(src);
                                            }
                                        }
                                        this.persist_and_sync();
                                        cx.notify();
                                    }))
                                    .child(self.tr(src.i18n_key()))
                            }))
                            .when(all_sources_active, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child(format!("({})", self.tr("scripts.sources.all"))),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::MD))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(spacing::SM))
                                    .child(
                                        Button::new(("scr-cmd", i))
                                            .xsmall()
                                            .icon(Icon::new(IconName::FileCode))
                                            .label(self.tr("scripts.pick_cmd"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pick_script_command(i, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(("scr-dir", i))
                                            .xsmall()
                                            .icon(Icon::new(IconName::FolderOpen))
                                            .label(self.tr("scripts.pick_dir"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pick_script_folder(i, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(("scr-test", i))
                                            .xsmall()
                                            .icon(Icon::new(IconName::Play))
                                            .label(self.tr("scripts.test_run"))
                                            .on_click(cx.listener(move |this, _, _, _| {
                                                ipc::run_script_test(
                                                    &script_clone,
                                                    this.mode == ThemeMode::Light,
                                                );
                                            })),
                                    )
                                    .child(
                                        Button::new(("scr-del", i))
                                            .xsmall()
                                            .icon(Icon::new(IconName::Trash))
                                            .label(self.tr("common.delete"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if i < this.cfg.scripts.len() {
                                                    this.cfg.scripts.remove(i);
                                                    this.rebuild_script_timeout_inputs(window, cx);
                                                    this.persist_and_sync();
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .when_some(timeout_input, |d, input_ent| {
                                let timeout_secs = s.timeout_secs;
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child(self.tr("scripts.timeout")),
                                        )
                                        .child(
                                            Button::new(("script-to-m", i))
                                                .xsmall()
                                                .label("-5s")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if let Some(item) = this.cfg.scripts.get_mut(i) {
                                                        item.timeout_secs = item
                                                            .timeout_secs
                                                            .saturating_sub(5)
                                                            .max(1);
                                                        let v = item.timeout_secs.to_string();
                                                        if let Some(ent) =
                                                            this.inputs.script_timeouts.get(i)
                                                        {
                                                            ent.update(cx, |st, cx| {
                                                                st.set_value(v, window, cx)
                                                            });
                                                        }
                                                        this.persist_and_sync();
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                        .child(self.clickable_numeric(
                                            ("edit-script-to", i),
                                            EditField::ScriptTimeout(i),
                                            format!(
                                                "{}{}",
                                                timeout_secs,
                                                self.tr("common.seconds_short")
                                            ),
                                            &input_ent,
                                            sizes::INPUT_NUM_W,
                                            pal,
                                            cx,
                                        ))
                                        .child(
                                            Button::new(("script-to-p", i))
                                                .xsmall()
                                                .label("+5s")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if let Some(item) = this.cfg.scripts.get_mut(i) {
                                                        item.timeout_secs =
                                                            (item.timeout_secs + 5).min(600);
                                                        let v = item.timeout_secs.to_string();
                                                        if let Some(ent) =
                                                            this.inputs.script_timeouts.get(i)
                                                        {
                                                            ent.update(cx, |st, cx| {
                                                                st.set_value(v, window, cx)
                                                            });
                                                        }
                                                        this.persist_and_sync();
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                )
                            }),
                    )
            }))
    }

    fn render_about(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot_color, status_label) = match self.service_state {
            ServiceState::Active => (pal.ok, self.tr("about.status.active")),
            ServiceState::Paused => (pal.warn, self.tr("about.status.paused")),
            ServiceState::Starting => (pal.warn, self.tr("about.status.starting")),
            ServiceState::Stopped => (pal.danger, self.tr("about.status.stopped")),
        };

        let ram_text = match (self.service_state, self.service_ram_mb) {
            (ServiceState::Active, Some(mb)) => {
                format!("{} ~{mb:.1} MB RAM", self.tr("about.ram_prefix"))
            }
            _ => format!("{} 0.0 MB RAM", self.tr("about.ram_prefix")),
        };

        let version_label = if self.daemon_status.version.trim().is_empty() {
            format!("v{}", env!("OCASUM_VERSION"))
        } else {
            let v = self.daemon_status.version.trim();
            if v.starts_with('v') {
                v.to_string()
            } else {
                format!("v{v}")
            }
        };

        let last_source_label = if self.daemon_status.last_switch_source.trim().is_empty() {
            self.tr("about.last_source.none")
        } else {
            truncate_text_end(self.daemon_status.last_switch_source.trim(), 32)
        };

        let (update_desc, update_btn) = match &self.update_status {
            UpdateStatus::Idle => (
                self.tr("about.update.idle"),
                Button::new("btn-check-updates")
                    .small()
                    .icon(Icon::new(IconName::RefreshCw))
                    .label(self.tr("about.update.check_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_status = UpdateStatus::Checking;
                        this.update_rx = Some(updater::spawn_check());
                        this.poll_updater(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            UpdateStatus::Checking => (
                self.tr("about.update.checking"),
                Button::new("btn-checking-updates")
                    .small()
                    .disabled(true)
                    .label(self.tr("about.update.checking"))
                    .into_any_element(),
            ),
            UpdateStatus::UpToDate(ver) => (
                format!("{} ({ver})", self.tr("about.update.up_to_date")),
                Button::new("btn-recheck-updates")
                    .small()
                    .icon(Icon::new(IconName::RefreshCw))
                    .label(self.tr("about.update.check_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_status = UpdateStatus::Checking;
                        this.update_rx = Some(updater::spawn_check());
                        this.poll_updater(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            UpdateStatus::Available {
                version,
                download_url,
                asset_name,
                minisig_url,
                sha256_url,
            } => {
                let ver_c = version.clone();
                let url_c = download_url.clone();
                let asset_c = asset_name.clone();
                let sig_c = minisig_url.clone();
                let sha_c = sha256_url.clone();
                (
                    format!("{}: {version} ({asset_name})", self.tr("about.update.available")),
                    Button::new("btn-install-update")
                        .small()
                        .primary()
                        .icon(Icon::new(IconName::Download))
                        .label(self.tr("about.update.install_btn"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_status = UpdateStatus::Installing(ver_c.clone());
                            this.update_rx = Some(updater::spawn_install(
                                ver_c.clone(),
                                url_c.clone(),
                                asset_c.clone(),
                                sig_c.clone(),
                                sha_c.clone(),
                            ));
                            this.poll_updater(cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                )
            }
            UpdateStatus::Installing(ver) => (
                format!("{} ({ver})", self.tr("about.update.installing")),
                Button::new("btn-installing-update")
                    .small()
                    .disabled(true)
                    .label(self.tr("about.update.installing"))
                    .into_any_element(),
            ),
            UpdateStatus::Installed(ver) => (
                format!("{} ({ver})", self.tr("about.update.installed")),
                div()
                    .text_xs()
                    .text_color(rgb(pal.ok))
                    .child(ver.clone())
                    .into_any_element(),
            ),
            UpdateStatus::Error(err) => (
                truncate_text_end(err, 72),
                Button::new("btn-retry-update")
                    .small()
                    .icon(Icon::new(IconName::RefreshCw))
                    .label(self.tr("about.update.check_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_status = UpdateStatus::Checking;
                        this.update_rx = Some(updater::spawn_check());
                        this.poll_updater(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
        };

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::XL))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(spacing::XXXL))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::XL))
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(sizes::STATUS_DOT))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(rgb(dot_color)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XXS))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(pal.text))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(status_label),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(ram_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::MD))
                            .flex_shrink_0()
                            .child({
                                let (btn_icon, btn_label, is_disabled) = match self.service_state {
                                    ServiceState::Active => {
                                        (IconName::Pause, self.tr("about.pause"), false)
                                    }
                                    ServiceState::Paused => {
                                        (IconName::Play, self.tr("about.resume"), false)
                                    }
                                    ServiceState::Stopped => {
                                        (IconName::Play, self.tr("about.start"), false)
                                    }
                                    ServiceState::Starting => {
                                        (IconName::RefreshCw, self.tr("about.starting"), true)
                                    }
                                };
                                Button::new("btn-pause-resume")
                                    .small()
                                    .primary()
                                    .disabled(is_disabled)
                                    .icon(Icon::new(btn_icon))
                                    .label(btn_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.service_state {
                                            ServiceState::Active => {
                                                this.cfg.paused = true;
                                                this.persist_and_sync();
                                            }
                                            ServiceState::Paused | ServiceState::Stopped => {
                                                this.cfg.paused = false;
                                                this.persist_and_sync();
                                                this.ensure_daemon_async(cx);
                                            }
                                            ServiceState::Starting => {}
                                        }
                                        cx.notify();
                                    }))
                            })
                            .child(
                                Button::new("btn-restart-service")
                                    .small()
                                    .disabled(self.service_state == ServiceState::Starting)
                                    .icon(Icon::new(IconName::RefreshCw))
                                    .label(self.tr("about.restart"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cfg.paused = false;
                                        let _ = save_config(&this.cfg);
                                        this.service_state = ServiceState::Starting;
                                        this.service_ram_mb = None;
                                        cx.spawn(async move |this, cx| {
                                            let (running, ram) = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    if ipc::is_daemon_running() {
                                                        ipc::send_ipc("OCASUM_QUIT");
                                                        for _ in 0..15 {
                                                            if !ipc::is_daemon_running() {
                                                                break;
                                                            }
                                                            std::thread::sleep(Duration::from_millis(
                                                                80,
                                                            ));
                                                        }
                                                    }
                                                    let _ = ipc::start_daemon();
                                                    for _ in 0..25 {
                                                        if ipc::is_daemon_running() {
                                                            break;
                                                        }
                                                        std::thread::sleep(Duration::from_millis(
                                                            100,
                                                        ));
                                                    }
                                                    let up = ipc::is_daemon_running();
                                                    let ram = if up {
                                                        ipc::daemon_ram_mb()
                                                    } else {
                                                        None
                                                    };
                                                    (up, ram)
                                                })
                                                .await;
                                            let _ = this.update(cx, |app, cx| {
                                                app.service_state = ServiceState::derive(
                                                    app.cfg.paused,
                                                    running,
                                                    false,
                                                );
                                                app.service_ram_mb = ram;
                                                app.daemon_status = load_daemon_status();
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(self.setting_card(
                pal,
                IconName::Download,
                self.tr("about.update.title"),
                update_desc,
                update_btn,
            ))
            .child(self.setting_card(
                pal,
                IconName::Clock,
                self.tr("about.last_source.title"),
                self.tr("about.last_source.desc"),
                div()
                    .text_xs()
                    .text_color(rgb(pal.text))
                    .child(last_source_label),
            ))
            .child(self.setting_card(
                pal,
                IconName::Info,
                self.tr("about.arch.title"),
                self.tr("about.arch.desc"),
                div()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(version_label),
            ))
    }

    fn render_settings(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang_opts: Vec<(String, bool, Option<PathBuf>)> = LANGUAGES
            .iter()
            .map(|(code, label)| {
                let display = if *code == "auto" {
                    self.tr(label)
                } else {
                    (*label).to_string()
                };
                (display, self.cfg.language == *code, None)
            })
            .collect();
        let diag_desc = self
            .diag_notice
            .clone()
            .unwrap_or_else(|| self.tr("set.diag.desc"));

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(self.tr("set.section.general")),
            )
            .child(self.setting_card(
                pal,
                IconName::Languages,
                self.tr("set.lang.title"),
                self.tr("set.lang.desc"),
                Self::dropdown_select(
                    "dd-language",
                    language_display_label(&self.cfg.language),
                    lang_opts,
                    170.0,
                    pal,
                    cx,
                    |this, idx, _| {
                        let code = LANGUAGES[idx].0.to_string();
                        this.cfg.language = code.clone();
                        rust_i18n::set_locale(resolve_locale(&code));
                        this.persist_and_sync();
                    },
                ),
            ))
            .child(self.setting_card(
                pal,
                IconName::Play,
                self.tr("set.autostart.title"),
                self.tr("set.autostart.desc"),
                Switch::new("sw-autostart")
                    .checked(self.cfg.autostart)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.autostart = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Layers,
                self.tr("set.tray.title"),
                self.tr("set.tray.desc"),
                Switch::new("sw-tray")
                    .checked(self.cfg.show_tray_icon)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.show_tray_icon = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .pt(px(spacing::MD))
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(self.tr("set.section.diagnostics")),
            )
            .child(self.setting_card(
                pal,
                IconName::Bug,
                self.tr("set.log.title"),
                self.tr("set.log.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::MD))
                    .child(
                        Button::new("btn-open-log")
                            .small()
                            .icon(Icon::new(IconName::FileText))
                            .label(self.tr("set.log.open"))
                            .on_click(|_, _, _| ipc::open_file_location(&log_path())),
                    )
                    .child(
                        Switch::new("sw-logging")
                            .checked(self.cfg.logging_enabled)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.logging_enabled = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
            .child(self.setting_card(
                pal,
                IconName::Download,
                self.tr("set.diag.title"),
                diag_desc,
                Button::new("btn-export-diag")
                    .small()
                    .icon(Icon::new(IconName::Download))
                    .label(self.tr("set.diag.export"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let status = load_daemon_status();
                        this.daemon_status = status.clone();
                        match export_anonymized_diagnostics(&this.cfg, &status) {
                            Ok(path) => {
                                this.diag_notice = Some(this.tr("set.diag.exported"));
                                ipc::open_file_location(&path);
                            }
                            Err(err) => {
                                this.diag_notice = Some(truncate_text_end(&err, 64));
                            }
                        }
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::FolderOpen,
                self.tr("set.cfg.title"),
                self.tr("set.cfg.desc"),
                Button::new("btn-open-cfg")
                    .small()
                    .label(self.tr("common.open_folder"))
                    .on_click(|_, _, _| ipc::open_config_folder()),
            ))
            .child(self.setting_card(
                pal,
                IconName::RotateCcw,
                self.tr("set.reset.title"),
                self.tr("set.reset.desc"),
                Button::new("btn-reset-cfg")
                    .small()
                    .icon(Icon::new(IconName::RotateCcw))
                    .label(self.tr("set.reset.btn"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cfg = Config::default();
                        rust_i18n::set_locale(resolve_locale(&this.cfg.language));
                        this.diag_notice = None;
                        this.sync_all_inputs_from_config(window, cx);
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .pt(px(spacing::MD))
                    .text_xs()
                    .text_color(rgb(pal.danger))
                    .child(self.tr("set.section.danger")),
            )
            .child(self.setting_card(
                pal,
                IconName::Trash,
                self.tr("set.uninstall.title"),
                self.tr("set.uninstall.desc"),
                Button::new("btn-open-uninstall-modal")
                    .small()
                    .danger()
                    .icon(Icon::new(IconName::Trash))
                    .label(self.tr("set.uninstall.btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_uninstall_modal = true;
                        cx.notify();
                    })),
            ))
    }

    fn render_uninstall_modal(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("uninstall-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000099))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_uninstall_modal = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("uninstall-dialog")
                    .w(px(400.0))
                    .p(px(spacing::XXXL))
                    .rounded_xl()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XL))
                    .on_click(|_, _, _| {})
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::MD))
                            .child(
                                Icon::new(IconName::Trash)
                                    .size(px(sizes::ICON_BASE))
                                    .text_color(rgb(pal.danger)),
                            )
                            .child(
                                div()
                                    .text_base()
                                    .text_color(rgb(pal.text))
                                    .child(self.tr("set.uninstall.confirm_title")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(self.tr("set.uninstall.confirm_desc")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing::MD))
                            .child(
                                Button::new("btn-cancel-uninstall")
                                    .small()
                                    .label(self.tr("common.cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_uninstall_modal = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-confirm-uninstall")
                                    .small()
                                    .danger()
                                    .icon(Icon::new(IconName::Trash))
                                    .label(self.tr("set.uninstall.confirm_btn"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_uninstall_modal = false;
                                        sync_daemon_autostart(false, None);
                                        ipc::start_uninstall();
                                        cx.quit();
                                    })),
                            ),
                    ),
            )
    }

    #[cfg(debug_assertions)]
    fn render_dev_overlay(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .right(px(spacing::XXXL))
            .bottom(px(spacing::XXXL))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(spacing::MD))
            .when(self.dev_menu_open, |d| {
                d.child(
                    div()
                        .w(px(layout::DEV_PANEL_WIDTH))
                        .p(px(spacing::XXL))
                        .rounded_xl()
                        .bg(rgb(pal.card_bg))
                        .border_1()
                        .border_color(rgb(pal.border))
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(spacing::SM))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::SM))
                                        .child(
                                            Icon::new(IconName::FlaskConical)
                                                .size(px(sizes::ICON_MD))
                                                .text_color(rgb(pal.accent)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child("DEV"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child("debug only"),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child("No active experiments."),
                        ),
                )
            })
            .child(
                div()
                    .id("dev-float-btn")
                    .flex()
                    .items_center()
                    .gap(px(spacing::SM))
                    .px(px(spacing::XL))
                    .py(px(7.0))
                    .rounded_full()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .opacity(0.75)
                    .hover(|s| s.opacity(1.0).border_color(rgb(pal.accent)))
                    .cursor_pointer()
                    .shadow_md()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dev_menu_open = !this.dev_menu_open;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(IconName::FlaskConical)
                            .size(px(sizes::ICON_MD))
                            .text_color(rgb(pal.accent)),
                    )
                    .child(div().text_xs().text_color(rgb(pal.text)).child("Dev")),
            )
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

        root_div.when(self.show_uninstall_modal, |d| {
            d.child(self.render_uninstall_modal(&pal, cx))
        })
    }
}

struct SingleInstanceGuard(*mut std::ffi::c_void);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe extern "system" {
                fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
            }
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn focus_existing_ui_window() {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
        ShowWindow,
    };

    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            process: *mut c_void,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        let current_pid = lparam as u32;
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == 0 || pid == current_pid {
            return 1;
        }
        let proc_h = unsafe { OpenProcess(0x1000, 0, pid) };
        if proc_h.is_null() {
            return 1;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(proc_h, 0, buf.as_mut_ptr(), &mut len) };
        unsafe {
            CloseHandle(proc_h);
        }
        if ok != 0 {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            if path.to_ascii_lowercase().ends_with(brand::UI_EXE) {
                unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
                return 0;
            }
        }
        1
    }

    let current_pid = unsafe { GetCurrentProcessId() };
    unsafe {
        EnumWindows(Some(enum_proc), current_pid as LPARAM);
    }
}

fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    const ERROR_ALREADY_EXISTS: u32 = 183;
    unsafe extern "system" {
        fn CreateMutexW(
            attrs: *const std::ffi::c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> *mut std::ffi::c_void;
        fn GetLastError() -> u32;
    }
    let name = config::to_wide("Local\\OcasumUIInstanceMutex");
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if !handle.is_null() {
            unsafe extern "system" {
                fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
            }
            unsafe {
                CloseHandle(handle);
            }
        }
        focus_existing_ui_window();
        return None;
    }
    Some(SingleInstanceGuard(handle))
}

fn install_crash_logger() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("[ocasum-ui PANIC] {info}\n");
        eprint!("{msg}");
        if let Some(dir) = config::config_path().parent() {
            let _ = std::fs::create_dir_all(dir);
            use std::io::Write as _;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("crash.log"))
            {
                let _ = f.write_all(msg.as_bytes());
            }
        }
    }));
}

fn main() {
    let _instance_guard = match acquire_single_instance() {
        Some(g) => g,
        None => return,
    };
    install_crash_logger();
    application()
        .with_assets(OcasumAssets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            hot_bridge::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(
                None,
                size(px(layout::WINDOW_WIDTH), px(layout::WINDOW_HEIGHT)),
                cx,
            );
            let options = WindowOptions {
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(SharedString::from(brand::APP_NAME)),
                    ..TitleBar::title_bar_options()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(
                    px(layout::WINDOW_MIN_WIDTH),
                    px(layout::WINDOW_MIN_HEIGHT),
                )),
                ..TitleBar::window_options()
            };
            cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| {
                    let app = OcasumApp::new(window, cx);
                    app.start_live_ticker(cx);
                    app
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
