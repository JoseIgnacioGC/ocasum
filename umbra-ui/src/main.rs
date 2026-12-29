#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod config;
mod cursor_preview;
mod hot_bridge;
mod hot_views;
mod hotkey_recorder;
mod i18n;
mod ipc;
mod palettes;

use assets::UmbraAssets;
use config::{
    AreaBehavior, Config, CustomScript, DaemonStatus, ForceMode, HotkeyBinding, PROCESS_PRESETS,
    SOLID_COLOR_SWATCHES, ScheduleMode, SwitchSource, TASKBAR_DELAY_OPTIONS, ThemeMode,
    WallpaperMode, WallpaperPosition, ACCENT_SWATCHES, current_windows_mode,
    export_anonymized_diagnostics, hex_to_u32, hotkey_binding_label, list_cursor_schemes,
    load_config, load_daemon_status, log_path, modifiers_preview_label, save_config,
    sync_daemon_autostart, truncate_path_left, truncate_text_end,
};
use cursor_preview::{cursor_arrow_preview, cursor_strip_preview};
use gpui::{
    App, Bounds, Context, ElementId, ObjectFit, SharedString, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, img, linear_color_stop, linear_gradient, prelude::*,
    px, rgb, size,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::popover::Popover;
use gpui_component::switch::Switch;
use gpui_component::{Icon, Root, Sizable as _, TitleBar};
use gpui_kit_assets::IconName;
use gpui_platform::application;
use hot_views::HeaderProps;
use hotkey_recorder::{HotkeyRecorder, RecorderEvent};
use i18n::{LANGUAGES, language_label, t};
use palettes::{UiPalette, sync_gpui_component_theme};
use rfd::FileDialog;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RELEASES_URL: &str = "https://github.com/JoseIgnacioGC/umbra/releases";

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

struct UmbraApp {
    cfg: Config,
    mode: ThemeMode,
    page: NavPage,
    service_running: bool,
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
    #[cfg(debug_assertions)]
    dev_menu_open: bool,
}

impl UmbraApp {
    fn new(cx: &mut App) -> Self {
        let cfg = load_config();
        let mode = current_windows_mode();
        sync_gpui_component_theme(mode, cx);

        if !cfg.paused && !ipc::is_daemon_running() {
            let _ = ipc::start_daemon();
            std::thread::sleep(Duration::from_millis(120));
        }

        let service_running = ipc::is_daemon_running();
        let service_ram_mb = ipc::daemon_ram_mb();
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

        Self {
            cfg,
            mode,
            page: NavPage::Personalization,
            service_running,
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
            #[cfg(debug_assertions)]
            dev_menu_open: false,
        }
    }

    fn start_live_ticker(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(1))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let now = Self::now_epoch_secs();
                    match app.page {
                        NavPage::Schedule => {
                            if app.cfg.postponed_until_epoch > now {
                                cx.notify();
                            }
                        }
                        NavPage::About => {
                            app.refresh_service_status();
                            app.daemon_status = load_daemon_status();
                            cx.notify();
                        }
                        NavPage::Hotkeys | NavPage::Scripts => {
                            let next = load_daemon_status();
                            if next.hotkey_conflicts != app.daemon_status.hotkey_conflicts
                                || next.last_script_errors != app.daemon_status.last_script_errors
                            {
                                app.daemon_status = next;
                                cx.notify();
                            }
                        }
                        _ => {}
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

    fn now_epoch_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn tr(&self, key: &str) -> &'static str {
        t(&self.cfg.language, key)
    }

    fn refresh_service_status(&mut self) {
        self.service_running = ipc::is_daemon_running();
        self.service_ram_mb = ipc::daemon_ram_mb();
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
            if self.cfg.paused {
                if ipc::is_daemon_running() {
                    ipc::send_ipc("UMBRA_QUIT");
                }
                self.service_running = false;
                self.service_ram_mb = None;
            } else {
                let reloaded = ipc::reload_daemon_if_running();
                if !reloaded {
                    let _ = ipc::start_daemon();
                    std::thread::sleep(Duration::from_millis(120));
                }
                self.refresh_service_status();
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

    fn step_time(hour: &mut u8, minute: &mut u8, delta_min: i32) {
        let total = ((*hour as i32) * 60 + (*minute as i32) + delta_min).rem_euclid(1440);
        *hour = (total / 60) as u8;
        *minute = (total % 60) as u8;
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

    fn pick_wallpaper(&mut self, light: bool) {
        let picked = FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
            .pick_file();
        if let Some(path) = picked {
            let s = path.to_string_lossy().to_string();
            if light {
                self.cfg.light_wallpaper_slot.path = s;
                self.cfg.light_wallpaper_slot.mode = WallpaperMode::Picture;
            } else {
                self.cfg.dark_wallpaper_slot.path = s;
                self.cfg.dark_wallpaper_slot.mode = WallpaperMode::Picture;
            }
            self.persist_and_sync();
        }
    }

    fn pick_blocked_process(&mut self) {
        let picked = FileDialog::new()
            .add_filter("Executables", &["exe"])
            .pick_file();
        if let Some(path) = picked {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                self.add_blocked_process(name);
            }
        }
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

    fn pick_script_command(&mut self, idx: usize) {
        let picked = FileDialog::new().pick_file();
        if let Some(path) = picked {
            let s = path.to_string_lossy().to_string();
            if let Some(script) = self.cfg.scripts.get_mut(idx) {
                if let Some(stem) = path.file_stem().and_then(|n| n.to_str()) {
                    if script.name == "Custom Script" || script.name.trim().is_empty() {
                        script.name = stem.to_string();
                    }
                }
                script.command = s;
                self.persist_and_sync();
            }
        }
    }

    fn pick_script_folder(&mut self, idx: usize) {
        let picked = FileDialog::new().pick_folder();
        if let Some(path) = picked {
            let s = path.to_string_lossy().to_string();
            if let Some(script) = self.cfg.scripts.get_mut(idx) {
                script.working_directory = s;
                self.persist_and_sync();
            }
        }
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
        let on_pick = std::rc::Rc::new(on_pick);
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
                    .max_w(px(340.0))
                    .max_h(px(280.0))
                    .p(px(4.0))
                    .rounded_lg()
                    .bg(rgb(card_bg))
                    .border_1()
                    .border_color(rgb(border))
                    .shadow_lg()
                    .gap(px(2.0))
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
                        .gap(px(10.0))
                        .w_full()
                        .min_w_0()
                        .px(px(10.0))
                        .py(px(6.0))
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
                                .size(px(20.0))
                                .flex_shrink_0()
                                .when(sel, |d| {
                                    d.child(
                                        Icon::new(IconName::Check)
                                            .size(px(13.0))
                                            .text_color(rgb(accent)),
                                    )
                                })
                                .when(!sel && preview.is_some(), |d| {
                                    d.child(
                                        img(preview.unwrap())
                                            .size(px(18.0))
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
            .h(px(44.0))
            .px(px(12.0))
            .bg(rgb(pal.chrome_bg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .relative()
                            .size(px(21.0))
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
                                        linear_color_stop(rgb(0xFFE08A), 0.0),
                                        linear_color_stop(rgb(0xEA580C), 1.0),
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
                                        linear_color_stop(rgb(0x2A2A32), 0.0),
                                        linear_color_stop(rgb(0x09090C), 1.0),
                                    )),
                            ),
                    )
                    .child(div().text_sm().text_color(rgb(pal.text)).child("Umbra")),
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
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("titlebar-theme-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.0))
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
                                .size(px(15.0))
                                .text_color(rgb(pal.text)),
                            ),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(rgb(pal.border)))
                    .child(
                        div()
                            .id("win-btn-min")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.0))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(hover_bg)))
                            .on_click(|_, window, _| window.minimize_window())
                            .child(
                                Icon::new(IconName::Minus)
                                    .size(px(13.0))
                                    .text_color(rgb(pal.text)),
                            ),
                    )
                    .child(
                        div()
                            .id("win-btn-max")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.0))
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
                                .size(px(12.0))
                                .text_color(rgb(pal.text)),
                            ),
                    )
                    .child(
                        div()
                            .id("win-btn-close")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.0))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(danger_bg)))
                            .on_click(|_, window, _| window.remove_window())
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(13.0))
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
        label: &'static str,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.page == page;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(10.0))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px(px(10.0))
            .py(px(8.0))
            .rounded_md()
            .cursor_pointer()
            .bg(rgb(if active { pal.surface_alt } else { pal.chrome_bg }))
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
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(rgb(if active { pal.accent } else { pal.muted })),
            )
            .child(
                div()
                    .text_sm()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(truncate_text_end(label, 22)),
            )
    }

    fn render_sidebar(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .justify_between()
            .w(px(212.0))
            .flex_shrink_0()
            .h_full()
            .px(px(10.0))
            .py(px(10.0))
            .bg(rgb(pal.chrome_bg))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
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
                    .gap(px(4.0))
                    .pt(px(8.0))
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
            .gap(px(12.0))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .p(px(14.0))
            .rounded_lg()
            .bg(rgb(pal.card_bg))
            .border_1()
            .border_color(rgb(pal.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .flex_1()
                    .min_w_0()
                    .child(
                        Icon::new(icon)
                            .size(px(18.0))
                            .text_color(rgb(pal.muted))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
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
            .gap(px(6.0))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .p(px(12.0))
            .rounded_lg()
            .bg(rgb(pal.surface_alt))
            .border_1()
            .border_color(rgb(tone))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size(px(15.0))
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

    fn render_wallpaper_preview_card(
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
        let mockup_bg = if light { 0xF4F4F6 } else { 0x16181E };
        let mockup_line = if light { 0xCBD5E1 } else { 0x334155 };
        let path_exists = !slot.path.is_empty() && PathBuf::from(&slot.path).exists();
        let solid_hex = slot.solid_color.clone();
        let solid_u32 = hex_to_u32(&solid_hex);
        let display_path = if slot.mode == WallpaperMode::SolidColor {
            format!("{}: {}", self.tr("pers.wp.solid_color"), solid_hex)
        } else if slot.path.is_empty() {
            self.tr("pers.wp.no_path").to_string()
        } else {
            truncate_path_left(&slot.path, 38)
        };

        let mode_opts: Vec<(String, bool, Option<PathBuf>)> = WallpaperMode::ALL
            .iter()
            .map(|m| (self.tr(m.i18n_key()).to_string(), *m == slot.mode, None))
            .collect();
        let pos_opts: Vec<(String, bool, Option<PathBuf>)> = WallpaperPosition::ALL
            .iter()
            .map(|p| (self.tr(p.i18n_key()).to_string(), *p == slot.position, None))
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
        let cycle_id = if light {
            "wp-solid-cycle-light"
        } else {
            "wp-solid-cycle-dark"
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
            .gap(px(10.0))
            .p(px(12.0))
            .rounded_lg()
            .bg(rgb(pal.card_bg))
            .border_1()
            .border_color(rgb(pal.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Icon::new(if light { IconName::Sun } else { IconName::Moon })
                            .size(px(14.0))
                            .text_color(rgb(pal.accent)),
                    )
                    .child(div().text_sm().text_color(rgb(pal.text)).child(label)),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(148.0))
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
                            .right(px(10.0))
                            .bottom(px(10.0))
                            .w(px(76.0))
                            .h(px(52.0))
                            .p(px(6.0))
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
                                    .gap(px(4.0))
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
                        .gap(px(6.0))
                        .children(SOLID_COLOR_SWATCHES.iter().enumerate().map(|(i, hex)| {
                            let hex_s = (*hex).to_string();
                            let selected = current_hex.eq_ignore_ascii_case(hex);
                            let id_prefix = if light { "solid-l" } else { "solid-d" };
                            div()
                                .id((id_prefix, i))
                                .size(px(20.0))
                                .rounded_sm()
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
                        .child(
                            Button::new(cycle_id)
                                .xsmall()
                                .icon(Icon::new(IconName::RefreshCw))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let slot = if light {
                                        &mut this.cfg.light_wallpaper_slot
                                    } else {
                                        &mut this.cfg.dark_wallpaper_slot
                                    };
                                    let cur = SOLID_COLOR_SWATCHES
                                        .iter()
                                        .position(|h| h.eq_ignore_ascii_case(&slot.solid_color))
                                        .unwrap_or(0);
                                    let next = (cur + 1) % SOLID_COLOR_SWATCHES.len();
                                    slot.solid_color = SOLID_COLOR_SWATCHES[next].to_string();
                                    this.persist_and_sync();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Button::new(browse_id)
                            .small()
                            .primary()
                            .icon(Icon::new(IconName::FolderOpen))
                            .label(self.tr("common.browse"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pick_wallpaper(light);
                                cx.notify();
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

    fn render_cursor_preview_card(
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
        let preview_bg = if light { 0xF3F2EE } else { 0x16181E };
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
            self.tr("pers.cur.select").to_string()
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
            .gap(px(10.0))
            .p(px(12.0))
            .rounded_lg()
            .bg(rgb(pal.card_bg))
            .border_1()
            .border_color(rgb(pal.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Icon::new(if light { IconName::Sun } else { IconName::Moon })
                            .size(px(14.0))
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
                    .h(px(78.0))
                    .rounded_md()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .bg(rgb(preview_bg))
                    .when_some(preview_path, |d, p| {
                        d.child(img(p).h(px(68.0)).object_fit(ObjectFit::Contain))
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
        let win_mode_opts: Vec<(String, bool, Option<PathBuf>)> = AreaBehavior::ALL
            .iter()
            .map(|b| (self.tr(b.i18n_key()).to_string(), *b == self.cfg.windows_mode, None))
            .collect();
        let app_mode_opts: Vec<(String, bool, Option<PathBuf>)> = AreaBehavior::ALL
            .iter()
            .map(|b| (self.tr(b.i18n_key()).to_string(), *b == self.cfg.apps_mode, None))
            .collect();

        let dark_only_label = self.tr("common.dark_only");
        let light_only_label = self.tr("common.light_only");
        let titlebar_scope_opts = vec![
            (
                dark_only_label.to_string(),
                self.cfg.accent_titlebar_dark_only,
                None,
            ),
            (
                light_only_label.to_string(),
                !self.cfg.accent_titlebar_dark_only,
                None,
            ),
        ];
        let taskbar_scope_opts = vec![
            (
                dark_only_label.to_string(),
                self.cfg.accent_taskbar_dark_only,
                None,
            ),
            (
                light_only_label.to_string(),
                !self.cfg.accent_taskbar_dark_only,
                None,
            ),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Image,
                self.tr("pers.wp.title"),
                self.tr("pers.wp.desc"),
                Switch::new("sw-wallpaper")
                    .checked(self.cfg.switch_wallpaper)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.switch_wallpaper = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .w_full()
                    .min_w_0()
                    .child(self.render_wallpaper_preview_card(true, pal, cx))
                    .child(self.render_wallpaper_preview_card(false, pal, cx)),
            )
            .child(self.setting_card(
                pal,
                IconName::MousePointer,
                self.tr("pers.cur.title"),
                self.tr("pers.cur.desc"),
                Switch::new("sw-cursors")
                    .checked(self.cfg.switch_cursors)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.switch_cursors = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .w_full()
                    .min_w_0()
                    .child(self.render_cursor_preview_card(true, pal, cx))
                    .child(self.render_cursor_preview_card(false, pal, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .p(px(14.0))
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
                                    .gap(px(10.0))
                                    .child(
                                        Icon::new(IconName::Palette)
                                            .size(px(18.0))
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
                            .items_center()
                            .gap(px(6.0))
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
                                    .ml(px(6.0))
                                    .child(format!("{}: {}", self.tr("pers.accent.selected"), active_hex)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .py(px(6.0))
                            .px(px(10.0))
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
                            .gap(px(8.0))
                            .children(ACCENT_SWATCHES.iter().enumerate().map(|(idx, hex)| {
                                let hex_s = (*hex).to_string();
                                let selected = active_hex.eq_ignore_ascii_case(hex);
                                div()
                                    .id(("swatch", idx))
                                    .size(px(26.0))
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
                    .gap(px(8.0))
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
                            .gap(px(8.0))
                            .child(Self::dropdown_select(
                                "dd-title-accent-scope",
                                if self.cfg.accent_titlebar_dark_only {
                                    dark_only_label
                                } else {
                                    light_only_label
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
                            .gap(px(8.0))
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
                            .gap(px(6.0))
                            .child(
                                Button::new("tb-delay-minus")
                                    .xsmall()
                                    .label("-")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let pos = TASKBAR_DELAY_OPTIONS
                                            .iter()
                                            .position(|&v| v == this.cfg.taskbar_switch_delay_ms)
                                            .unwrap_or(0);
                                        let next = pos.saturating_sub(1);
                                        this.cfg.taskbar_switch_delay_ms =
                                            TASKBAR_DELAY_OPTIONS[next];
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .min_w(px(56.0))
                                    .text_center()
                                    .text_xs()
                                    .text_color(rgb(pal.text))
                                    .child(format!("{} ms", self.cfg.taskbar_switch_delay_ms)),
                            )
                            .child(
                                Button::new("tb-delay-plus")
                                    .xsmall()
                                    .label("+")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let pos = TASKBAR_DELAY_OPTIONS
                                            .iter()
                                            .position(|&v| v == this.cfg.taskbar_switch_delay_ms)
                                            .unwrap_or(0);
                                        let next =
                                            (pos + 1).min(TASKBAR_DELAY_OPTIONS.len() - 1);
                                        this.cfg.taskbar_switch_delay_ms =
                                            TASKBAR_DELAY_OPTIONS[next];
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
            .gap(px(10.0))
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
                    .gap(px(10.0))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(14.0))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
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
                                        this.pick_blocked_process();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(PROCESS_PRESETS.iter().enumerate().map(|(i, exe)| {
                                let active = self
                                    .cfg
                                    .process_block_list
                                    .iter()
                                    .any(|p| p.eq_ignore_ascii_case(exe));
                                let exe_s = (*exe).to_string();
                                div()
                                    .id(("proc-preset", i))
                                    .px(px(8.0))
                                    .py(px(4.0))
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
                                .gap(px(4.0))
                                .w_full()
                                .min_w_0()
                                .children(self.cfg.process_block_list.iter().enumerate().map(
                                    |(i, proc_name)| {
                                        let name = truncate_text_end(proc_name, 46);
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .w_full()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .px(px(10.0))
                                            .py(px(6.0))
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
                    .gap(px(8.0))
                    .child(
                        Button::new("idle-minus")
                            .xsmall()
                            .label("-")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.idle_threshold_min =
                                    this.cfg.idle_threshold_min.saturating_sub(1).max(1);
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.text))
                            .child(format!("{}m", self.cfg.idle_threshold_min)),
                    )
                    .child(
                        Button::new("idle-plus")
                            .xsmall()
                            .label("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.idle_threshold_min =
                                    (this.cfg.idle_threshold_min + 1).min(60);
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
                    .gap(px(8.0))
                    .child(
                        Button::new("grace-minus")
                            .xsmall()
                            .label("-")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.notify_grace_min =
                                    this.cfg.notify_grace_min.saturating_sub(1).max(1);
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.text))
                            .child(format!("{}m", self.cfg.notify_grace_min)),
                    )
                    .child(
                        Button::new("grace-plus")
                            .xsmall()
                            .label("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.notify_grace_min =
                                    (this.cfg.notify_grace_min + 1).min(60);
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
                    .pt(px(8.0))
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
    }

    fn render_time_stepper(
        &self,
        prefix: &'static str,
        icon: IconName,
        label: &'static str,
        value: String,
        light: bool,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(Icon::new(icon).size(px(15.0)).text_color(rgb(pal.accent)))
                    .child(div().text_sm().text_color(rgb(pal.text)).child(label)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Button::new(SharedString::from(format!("{prefix}-mh")))
                            .xsmall()
                            .label("-1h")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    Self::step_time(
                                        &mut this.cfg.light_hour,
                                        &mut this.cfg.light_minute,
                                        -60,
                                    );
                                } else {
                                    Self::step_time(
                                        &mut this.cfg.dark_hour,
                                        &mut this.cfg.dark_minute,
                                        -60,
                                    );
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{prefix}-m15")))
                            .xsmall()
                            .label("-15m")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    Self::step_time(
                                        &mut this.cfg.light_hour,
                                        &mut this.cfg.light_minute,
                                        -15,
                                    );
                                } else {
                                    Self::step_time(
                                        &mut this.cfg.dark_hour,
                                        &mut this.cfg.dark_minute,
                                        -15,
                                    );
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{prefix}-m1")))
                            .xsmall()
                            .label("-1m")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    Self::step_time(
                                        &mut this.cfg.light_hour,
                                        &mut this.cfg.light_minute,
                                        -1,
                                    );
                                } else {
                                    Self::step_time(
                                        &mut this.cfg.dark_hour,
                                        &mut this.cfg.dark_minute,
                                        -1,
                                    );
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .min_w(px(52.0))
                            .text_center()
                            .text_sm()
                            .text_color(rgb(pal.text))
                            .child(value),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{prefix}-p1")))
                            .xsmall()
                            .label("+1m")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    Self::step_time(
                                        &mut this.cfg.light_hour,
                                        &mut this.cfg.light_minute,
                                        1,
                                    );
                                } else {
                                    Self::step_time(
                                        &mut this.cfg.dark_hour,
                                        &mut this.cfg.dark_minute,
                                        1,
                                    );
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{prefix}-p15")))
                            .xsmall()
                            .label("+15m")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    Self::step_time(
                                        &mut this.cfg.light_hour,
                                        &mut this.cfg.light_minute,
                                        15,
                                    );
                                } else {
                                    Self::step_time(
                                        &mut this.cfg.dark_hour,
                                        &mut this.cfg.dark_minute,
                                        15,
                                    );
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{prefix}-ph")))
                            .xsmall()
                            .label("+1h")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    Self::step_time(
                                        &mut this.cfg.light_hour,
                                        &mut this.cfg.light_minute,
                                        60,
                                    );
                                } else {
                                    Self::step_time(
                                        &mut this.cfg.dark_hour,
                                        &mut this.cfg.dark_minute,
                                        60,
                                    );
                                }
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_schedule(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let light_str = format!("{:02}:{:02}", self.cfg.light_hour, self.cfg.light_minute);
        let dark_str = format!("{:02}:{:02}", self.cfg.dark_hour, self.cfg.dark_minute);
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
            self.tr("sched.postpone.inactive").to_string()
        };
        let force_opts: Vec<(String, bool, Option<PathBuf>)> = ForceMode::ALL
            .iter()
            .map(|f| (self.tr(f.i18n_key()).to_string(), *f == self.cfg.force_mode, None))
            .collect();
        let show_coords = self.cfg.schedule_mode == ScheduleMode::Coordinates;

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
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
                    .gap(px(8.0))
                    .w_full()
                    .min_w_0()
                    .p(px(14.0))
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
                    .children(
                        ScheduleMode::ALL
                            .into_iter()
                            .enumerate()
                            .map(|(i, m)| {
                                let active = self.cfg.schedule_mode == m;
                                div()
                                    .id(("sched-mode", i))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .px(px(10.0))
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
                                            .size(px(14.0))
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
                                                        .size(px(6.0))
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
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .pt(px(10.0))
                            .mt(px(4.0))
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .child(self.render_time_stepper(
                                "t-light",
                                IconName::Sun,
                                self.tr("common.light"),
                                light_str,
                                true,
                                pal,
                                cx,
                            ))
                            .child(self.render_time_stepper(
                                "t-dark",
                                IconName::Moon,
                                self.tr("common.dark"),
                                dark_str,
                                false,
                                pal,
                                cx,
                            )),
                    ),
            )
            .when(show_coords, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .w_full()
                        .min_w_0()
                        .p(px(14.0))
                        .rounded_lg()
                        .bg(rgb(pal.card_bg))
                        .border_1()
                        .border_color(rgb(pal.border))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Icon::new(IconName::MapPin)
                                        .size(px(15.0))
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
                                .gap(px(8.0))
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
                                        .gap(px(4.0))
                                        .child(
                                            Button::new("lat-m1")
                                                .xsmall()
                                                .label("-1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.latitude =
                                                        (this.cfg.latitude - 1.0).clamp(-90.0, 90.0);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("lat-m01")
                                                .xsmall()
                                                .label("-0.1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.latitude =
                                                        (this.cfg.latitude - 0.1).clamp(-90.0, 90.0);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .min_w(px(64.0))
                                                .text_center()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(format!("{:.2}°", self.cfg.latitude)),
                                        )
                                        .child(
                                            Button::new("lat-p01")
                                                .xsmall()
                                                .label("+0.1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.latitude =
                                                        (this.cfg.latitude + 0.1).clamp(-90.0, 90.0);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("lat-p1")
                                                .xsmall()
                                                .label("+1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.latitude =
                                                        (this.cfg.latitude + 1.0).clamp(-90.0, 90.0);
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
                                .gap(px(8.0))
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
                                        .gap(px(4.0))
                                        .child(
                                            Button::new("lon-m1")
                                                .xsmall()
                                                .label("-1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.longitude = (this.cfg.longitude - 1.0)
                                                        .clamp(-180.0, 180.0);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("lon-m01")
                                                .xsmall()
                                                .label("-0.1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.longitude = (this.cfg.longitude - 0.1)
                                                        .clamp(-180.0, 180.0);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .min_w(px(64.0))
                                                .text_center()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(format!("{:.2}°", self.cfg.longitude)),
                                        )
                                        .child(
                                            Button::new("lon-p01")
                                                .xsmall()
                                                .label("+0.1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.longitude = (this.cfg.longitude + 0.1)
                                                        .clamp(-180.0, 180.0);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("lon-p1")
                                                .xsmall()
                                                .label("+1")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.longitude = (this.cfg.longitude + 1.0)
                                                        .clamp(-180.0, 180.0);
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
                                .gap(px(8.0))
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
                                        .gap(px(4.0))
                                        .child(
                                            Button::new("sr-off-m")
                                                .xsmall()
                                                .label("-5m")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.sunrise_offset_min =
                                                        (this.cfg.sunrise_offset_min - 5)
                                                            .clamp(-180, 180);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .min_w(px(64.0))
                                                .text_center()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(format!("{:+}m", self.cfg.sunrise_offset_min)),
                                        )
                                        .child(
                                            Button::new("sr-off-p")
                                                .xsmall()
                                                .label("+5m")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.sunrise_offset_min =
                                                        (this.cfg.sunrise_offset_min + 5)
                                                            .clamp(-180, 180);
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
                                .gap(px(8.0))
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
                                        .gap(px(4.0))
                                        .child(
                                            Button::new("ss-off-m")
                                                .xsmall()
                                                .label("-5m")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.sunset_offset_min =
                                                        (this.cfg.sunset_offset_min - 5)
                                                            .clamp(-180, 180);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .min_w(px(64.0))
                                                .text_center()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(format!("{:+}m", self.cfg.sunset_offset_min)),
                                        )
                                        .child(
                                            Button::new("ss-off-p")
                                                .xsmall()
                                                .label("+5m")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cfg.sunset_offset_min =
                                                        (this.cfg.sunset_offset_min + 5)
                                                            .clamp(-180, 180);
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            .child(self.setting_card(
                pal,
                IconName::Pause,
                self.tr("sched.postpone.title"),
                postpone_subtitle,
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Button::new("postpone-m5")
                            .xsmall()
                            .label("-5m")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.postpone_minutes =
                                    this.cfg.postpone_minutes.saturating_sub(5).max(5);
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .min_w(px(48.0))
                            .text_center()
                            .text_xs()
                            .text_color(rgb(pal.text))
                            .child(format!("{}m", self.cfg.postpone_minutes)),
                    )
                    .child(
                        Button::new("postpone-p5")
                            .xsmall()
                            .label("+5m")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.postpone_minutes =
                                    (this.cfg.postpone_minutes + 5).min(240);
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new("sw-postpone")
                            .checked(is_postponed)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                if *v {
                                    this.cfg.postponed_until_epoch =
                                        Self::now_epoch_secs() + (this.cfg.postpone_minutes as u64) * 60;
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
        let is_recording_row = self
            .recording_target
            .is_some_and(|t| t.action == action);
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

        let mut right_items = div().flex().items_center().gap(px(6.0)).flex_shrink_0();

        if hovered && !is_recording_row {
            right_items = right_items.child(
                div()
                    .id(SharedString::from(format!("{row_id}-add")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(22.0))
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
                    .child(Icon::new(IconName::Plus).size(px(13.0))),
            );
        }

        if bindings.is_empty() && !is_adding {
            right_items = right_items.child(
                div()
                    .id(SharedString::from(format!("{row_id}-empty")))
                    .px(px(8.0))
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
                        .px(px(8.0))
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
                        .px(px(8.0))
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
                        .size(px(22.0))
                        .rounded_sm()
                        .cursor_pointer()
                        .text_color(rgb(muted))
                        .hover(move |s| s.bg(rgb(hover_bg)).text_color(rgb(text_color)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.hotkeys_mut(action).clear();
                            this.persist_and_sync();
                            cx.notify();
                        }))
                        .child(Icon::new(IconName::X).size(px(13.0))),
                );
            }
        }

        div()
            .id(row_id)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px(px(14.0))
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
                    .gap(px(10.0))
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        Icon::new(action.icon())
                            .size(px(16.0))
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
            .gap(px(12.0))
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
            .gap(px(12.0))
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
                    .gap(px(8.0))
                    .child(
                        Button::new("btn-add-script")
                            .small()
                            .primary()
                            .icon(Icon::new(IconName::Plus))
                            .label(self.tr("scripts.add"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.scripts.push(CustomScript::default());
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
                        .gap(px(12.0))
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .p(px(16.0))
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
                    self.tr("scripts.no_cmd").to_string()
                } else {
                    truncate_path_left(&s.command, 46)
                };
                let dir_display = if s.working_directory.trim().is_empty() {
                    String::new()
                } else {
                    truncate_path_left(&s.working_directory, 42)
                };
                let timeout = s.timeout_secs;
                let allowed = s.allowed_sources.clone();
                let all_sources_active = allowed.is_empty();
                let script_clone = s.clone();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(12.0))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .w_full()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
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
                            .gap(px(6.0))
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
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        Button::new(("scr-cmd", i))
                                            .xsmall()
                                            .icon(Icon::new(IconName::FileCode))
                                            .label(self.tr("scripts.pick_cmd"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pick_script_command(i);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new(("scr-dir", i))
                                            .xsmall()
                                            .icon(Icon::new(IconName::FolderOpen))
                                            .label(self.tr("scripts.pick_dir"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pick_script_folder(i);
                                                cx.notify();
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
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if i < this.cfg.scripts.len() {
                                                    this.cfg.scripts.remove(i);
                                                    this.persist_and_sync();
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(self.tr("scripts.timeout")),
                                    )
                                    .child(
                                        Button::new(("scr-to-m", i))
                                            .xsmall()
                                            .label("-5")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(item) = this.cfg.scripts.get_mut(i) {
                                                    item.timeout_secs =
                                                        item.timeout_secs.saturating_sub(5).max(5);
                                                }
                                                this.persist_and_sync();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .min_w(px(34.0))
                                            .text_center()
                                            .text_xs()
                                            .text_color(rgb(pal.text))
                                            .child(format!("{timeout}s")),
                                    )
                                    .child(
                                        Button::new(("scr-to-p", i))
                                            .xsmall()
                                            .label("+5")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(item) = this.cfg.scripts.get_mut(i) {
                                                    item.timeout_secs =
                                                        (item.timeout_secs + 5).min(300);
                                                }
                                                this.persist_and_sync();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
            }))
    }

    fn render_about(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot_color, status_label) = if self.cfg.paused {
            (pal.warn, self.tr("about.status.paused"))
        } else if self.service_running {
            (pal.ok, self.tr("about.status.active"))
        } else {
            (pal.danger, self.tr("about.status.stopped"))
        };

        let ram_text = match (self.service_running, self.service_ram_mb) {
            (true, Some(mb)) => format!("{} ~{mb:.1} MB RAM", self.tr("about.ram_prefix")),
            _ => format!("{} 0.0 MB RAM", self.tr("about.ram_prefix")),
        };

        let version_label = if self.daemon_status.version.trim().is_empty() {
            format!("v{}", env!("CARGO_PKG_VERSION"))
        } else {
            let v = self.daemon_status.version.trim();
            if v.starts_with('v') {
                v.to_string()
            } else {
                format!("v{v}")
            }
        };

        let last_source_label = if self.daemon_status.last_switch_source.trim().is_empty() {
            self.tr("about.last_source.none").to_string()
        } else {
            truncate_text_end(self.daemon_status.last_switch_source.trim(), 32)
        };

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p(px(16.0))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(10.0))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(rgb(dot_color)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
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
                            .gap(px(8.0))
                            .flex_shrink_0()
                            .child(
                                Button::new("btn-pause-resume")
                                    .small()
                                    .primary()
                                    .icon(Icon::new(if self.cfg.paused {
                                        IconName::Play
                                    } else {
                                        IconName::Pause
                                    }))
                                    .label(if self.cfg.paused {
                                        self.tr("about.resume")
                                    } else {
                                        self.tr("about.pause")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cfg.paused = !this.cfg.paused;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-restart-service")
                                    .small()
                                    .icon(Icon::new(IconName::RefreshCw))
                                    .label(self.tr("about.restart"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cfg.paused = false;
                                        ipc::send_ipc("UMBRA_QUIT");
                                        std::thread::sleep(Duration::from_millis(120));
                                        let _ = ipc::start_daemon();
                                        std::thread::sleep(Duration::from_millis(150));
                                        this.refresh_service_status();
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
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
            .map(|(code, label)| ((*label).to_string(), self.cfg.language == *code, None))
            .collect();
        let diag_desc = self
            .diag_notice
            .clone()
            .unwrap_or_else(|| self.tr("set.diag.desc").to_string());

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Languages,
                self.tr("set.lang.title"),
                self.tr("set.lang.desc"),
                Self::dropdown_select(
                    "dd-language",
                    language_label(&self.cfg.language),
                    lang_opts,
                    160.0,
                    pal,
                    cx,
                    |this, idx, _| {
                        this.cfg.language = LANGUAGES[idx].0.to_string();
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
            .child(self.setting_card(
                pal,
                IconName::Bug,
                self.tr("set.log.title"),
                self.tr("set.log.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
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
                                this.diag_notice =
                                    Some(this.tr("set.diag.exported").to_string());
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
                IconName::ExternalLink,
                self.tr("set.update.title"),
                self.tr("set.update.desc"),
                Button::new("btn-check-updates")
                    .small()
                    .icon(Icon::new(IconName::ExternalLink))
                    .label(self.tr("set.update.btn"))
                    .on_click(|_, _, _| ipc::open_url(RELEASES_URL)),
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
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cfg = Config::default();
                        this.diag_notice = None;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
    }

    #[cfg(debug_assertions)]
    fn render_dev_overlay(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .right(px(16.0))
            .bottom(px(16.0))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(8.0))
            .when(self.dev_menu_open, |d| {
                d.child(
                    div()
                        .w(px(240.0))
                        .p(px(14.0))
                        .rounded_xl()
                        .bg(rgb(pal.card_bg))
                        .border_1()
                        .border_color(rgb(pal.border))
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            Icon::new(IconName::FlaskConical)
                                                .size(px(14.0))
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
                    .gap(px(6.0))
                    .px(px(12.0))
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
                            .size(px(14.0))
                            .text_color(rgb(pal.accent)),
                    )
                    .child(div().text_xs().text_color(rgb(pal.text)).child("Dev")),
            )
    }
}

impl Drop for UmbraApp {
    fn drop(&mut self) {
        self.stop_recording();
    }
}

impl Render for UmbraApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.recording_target.is_some() && !window.is_window_active() {
            self.stop_recording();
        }

        let pal = UiPalette::resolve(self.mode);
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
            title: page_title.to_string(),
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
                            .rounded_tl(px(12.0))
                            .bg(rgb(pal.body_bg))
                            .border_t_1()
                            .border_l_1()
                            .border_color(rgb(pal.border))
                            .p(px(22.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.0))
                                    .w_full()
                                    .min_w_0()
                                    .pb(px(48.0))
                                    .child(header_el)
                                    .child(content_el),
                            ),
                    ),
            );

        #[cfg(debug_assertions)]
        let root_div = root_div.child(self.render_dev_overlay(&pal, cx));

        root_div
    }
}

fn install_crash_logger() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("[umbra-ui PANIC] {info}\n");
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
    install_crash_logger();
    application()
        .with_assets(UmbraAssets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            hot_bridge::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(940.0), px(680.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(760.0), px(540.0))),
                ..TitleBar::window_options()
            };
            cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| {
                    let app = UmbraApp::new(cx);
                    app.start_live_ticker(cx);
                    app
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
