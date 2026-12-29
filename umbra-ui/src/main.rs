#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod config;
mod cursor_preview;
mod hot_bridge;
mod hot_views;
mod hotkey_recorder;
mod ipc;
mod palettes;

use assets::UmbraAssets;
use config::{
    current_windows_mode, hex_to_u32, hotkey_binding_label, list_cursor_schemes, load_config,
    modifiers_preview_label, save_config, sync_daemon_autostart, truncate_path_left,
    truncate_text_end, AreaBehavior, Config, HotkeyBinding, ThemeMode, WallpaperMode,
    WallpaperPosition, ACCENT_SWATCHES, POSTPONE_OPTIONS,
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
use palettes::{sync_gpui_component_theme, UiPalette};
use rfd::FileDialog;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
}

impl HotkeyAction {
    fn row_id(self) -> &'static str {
        match self {
            HotkeyAction::Toggle => "hk-row-toggle",
            HotkeyAction::ForceLight => "hk-row-light",
            HotkeyAction::ForceDark => "hk-row-dark",
        }
    }

    fn label(self) -> &'static str {
        match self {
            HotkeyAction::Toggle => "Toggle theme",
            HotkeyAction::ForceLight => "Force Light theme",
            HotkeyAction::ForceDark => "Force Dark theme",
        }
    }

    fn icon(self) -> IconName {
        match self {
            HotkeyAction::Toggle => IconName::Contrast,
            HotkeyAction::ForceLight => IconName::Sun,
            HotkeyAction::ForceDark => IconName::Moon,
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
    cursor_schemes: Vec<String>,
    cursor_strip_cache: HashMap<(String, bool), PathBuf>,
    cursor_arrow_cache: HashMap<String, PathBuf>,
    accent_edit_dark: bool,
    hovered_hotkey_row: Option<HotkeyAction>,
    recording_target: Option<RecordingTarget>,
    recording_modifiers: u32,
    recorder: Option<HotkeyRecorder>,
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
            cursor_schemes,
            cursor_strip_cache,
            cursor_arrow_cache,
            accent_edit_dark: mode == ThemeMode::Dark,
            hovered_hotkey_row: None,
            recording_target: None,
            recording_modifiers: 0,
            recorder: None,
            #[cfg(debug_assertions)]
            dev_menu_open: false,
        }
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

    fn hotkeys_mut(&mut self, action: HotkeyAction) -> &mut Vec<HotkeyBinding> {
        match action {
            HotkeyAction::Toggle => &mut self.cfg.toggle_hotkeys,
            HotkeyAction::ForceLight => &mut self.cfg.force_light_hotkeys,
            HotkeyAction::ForceDark => &mut self.cfg.force_dark_hotkeys,
        }
    }

    fn hotkeys(&self, action: HotkeyAction) -> &[HotkeyBinding] {
        match action {
            HotkeyAction::Toggle => &self.cfg.toggle_hotkeys,
            HotkeyAction::ForceLight => &self.cfg.force_light_hotkeys,
            HotkeyAction::ForceDark => &self.cfg.force_dark_hotkeys,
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
                if page == NavPage::About {
                    this.refresh_service_status();
                }
                cx.notify();
            }))
            .child(
                Icon::new(icon)
                    .size(px(16.0))
                    .text_color(rgb(if active { pal.accent } else { pal.muted })),
            )
            .child(div().text_sm().child(label))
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
                        "Personalization",
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-conditions",
                        NavPage::Conditions,
                        IconName::SlidersHorizontal,
                        "Conditions",
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-schedule",
                        NavPage::Schedule,
                        IconName::Clock,
                        "Schedule",
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-hotkeys",
                        NavPage::Hotkeys,
                        IconName::Keyboard,
                        "Hotkeys",
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-scripts",
                        NavPage::Scripts,
                        IconName::FileCode,
                        "Scripts",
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
                        "About",
                        pal,
                        cx,
                    ))
                    .child(self.nav_item(
                        "nav-settings",
                        NavPage::Settings,
                        IconName::Settings,
                        "Settings",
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
        let label = if light { "Light Mode" } else { "Dark Mode" };
        let mockup_bg = if light { 0xF4F4F6 } else { 0x16181E };
        let mockup_line = if light { 0xCBD5E1 } else { 0x334155 };
        let path_exists = !slot.path.is_empty() && PathBuf::from(&slot.path).exists();
        let solid_u32 = hex_to_u32(&slot.solid_color);
        let display_path = if slot.path.is_empty() {
            String::from("No path selected")
        } else {
            truncate_path_left(&slot.path, 38)
        };

        let mode_opts: Vec<(String, bool, Option<PathBuf>)> = WallpaperMode::ALL
            .iter()
            .map(|m| (m.label().to_string(), *m == slot.mode, None))
            .collect();
        let pos_opts: Vec<(String, bool, Option<PathBuf>)> = WallpaperPosition::ALL
            .iter()
            .map(|p| (p.label().to_string(), *p == slot.position, None))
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
                    .when(slot.mode == WallpaperMode::Picture && path_exists, |d| {
                        d.child(
                            img(PathBuf::from(&slot.path))
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .when(slot.mode == WallpaperMode::Spotlight, |d| {
                        d.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child("Windows Spotlight"),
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
                            .label("Browse")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pick_wallpaper(light);
                                cx.notify();
                            })),
                    )
                    .child(Self::dropdown_select(
                        mode_id,
                        slot.mode.label(),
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
                        slot.position.label(),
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
            "Light Cursors"
        } else {
            "Dark Cursors"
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
            String::from("Select scheme")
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
        let active_hex = if self.accent_edit_dark {
            &self.cfg.dark_accent_hex
        } else {
            &self.cfg.light_accent_hex
        };
        let win_mode_opts: Vec<(String, bool, Option<PathBuf>)> = AreaBehavior::ALL
            .iter()
            .map(|b| (b.label().to_string(), *b == self.cfg.windows_mode, None))
            .collect();
        let app_mode_opts: Vec<(String, bool, Option<PathBuf>)> = AreaBehavior::ALL
            .iter()
            .map(|b| (b.label().to_string(), *b == self.cfg.apps_mode, None))
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Image,
                "Switch desktop background",
                "Independent Light and Dark wallpapers, fit modes, and previews",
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
                "Mouse pointers",
                "Switch Windows cursor schemes automatically",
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
                                            .child("Windows accent color"),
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
                                    .label("Light Accent")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.accent_edit_dark = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("accent-tab-dark")
                                    .small()
                                    .label("Dark Accent")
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
                                    .child(format!("Selected: {}", active_hex)),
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
                                        } else {
                                            this.cfg.light_accent_hex = hex_s.clone();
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
                            .child("SYSTEM AREAS"),
                    )
                    .child(self.setting_card(
                        pal,
                        IconName::Monitor,
                        "Windows mode",
                        "Taskbar, Start menu, and shell surfaces",
                        Self::dropdown_select(
                            "dd-win-mode",
                            self.cfg.windows_mode.label(),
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
                        "App mode",
                        "Default theme for Windows applications",
                        Self::dropdown_select(
                            "dd-app-mode",
                            self.cfg.apps_mode.label(),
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
                        "Accent color for title bars and window borders",
                        "Apply system accent color to window chrome",
                        Switch::new("sw-title-accent")
                            .checked(self.cfg.accent_titlebar)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.accent_titlebar = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::PanelBottom,
                        "Accent color for the taskbar",
                        "Apply accent color to taskbar during dark mode",
                        Switch::new("sw-taskbar-accent")
                            .checked(self.cfg.accent_taskbar)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.accent_taskbar = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ))
                    .child(self.setting_card(
                        pal,
                        IconName::Contrast,
                        "Enable grayscale color filter during dark mode",
                        "Activates Windows accessibility grayscale filter at night",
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
            .child(self.setting_card(
                pal,
                IconName::Gamepad2,
                "Don't switch while playing games",
                "Detects Direct3D fullscreen and active gaming sessions",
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
                "Don't switch while certain apps are running",
                "Checks running processes against process_block_list in config.toml",
                Checkbox::new("chk-procs")
                    .checked(self.cfg.skip_on_processes)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.skip_on_processes = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Moon,
                "Don't switch themes unless the system is idle",
                "Waits until no keyboard or mouse input is detected",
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
                "Notify before automatically switching themes",
                "Show grace period warning before scheduled transition",
                Checkbox::new("chk-notify")
                    .checked(self.cfg.notify_before_switch)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.notify_before_switch = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Zap,
                "Switch to dark mode when Energy Saver is enabled",
                "Overrides light schedule while Windows Energy Saver is active",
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
                    .child("BATTERY POWERED DEVICES"),
            )
            .child(self.setting_card(
                pal,
                IconName::Battery,
                "Switch to dark mode when device is unplugged",
                "Automatically switches to Dark mode on battery power",
                Checkbox::new("chk-battery")
                    .checked(self.cfg.dark_on_battery)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.dark_on_battery = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
    }

    fn render_schedule(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let light_str = format!("{:02}:{:02}", self.cfg.light_hour, self.cfg.light_minute);
        let dark_str = format!("{:02}:{:02}", self.cfg.dark_hour, self.cfg.dark_minute);
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let is_postponed = self.cfg.postponed_until_epoch > now_s;
        let postpone_opts: Vec<(String, bool, Option<PathBuf>)> = POSTPONE_OPTIONS
            .iter()
            .map(|m| (format!("{m} min"), *m == self.cfg.postpone_minutes, None))
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.setting_card(
                pal,
                IconName::Clock,
                "Automatically switch themes",
                "Run scheduled transitions in the background service",
                Switch::new("sw-auto-switch")
                    .checked(self.cfg.schedule_enabled)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.schedule_enabled = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(14.0))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child("SWITCH MODE"),
                    )
                    .children(
                        config::ScheduleMode::ALL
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
                                            .child(m.label()),
                                    )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt(px(10.0))
                            .mt(px(4.0))
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        Icon::new(IconName::Sun)
                                            .size(px(15.0))
                                            .text_color(rgb(pal.accent)),
                                    )
                                    .child(div().text_sm().child("Light"))
                                    .child(
                                        Button::new("t-light-m")
                                            .xsmall()
                                            .label("-15m")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                Self::step_time(
                                                    &mut this.cfg.light_hour,
                                                    &mut this.cfg.light_minute,
                                                    -15,
                                                );
                                                this.persist_and_sync();
                                                cx.notify();
                                            })),
                                    )
                                    .child(div().text_sm().child(light_str))
                                    .child(
                                        Button::new("t-light-p")
                                            .xsmall()
                                            .label("+15m")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                Self::step_time(
                                                    &mut this.cfg.light_hour,
                                                    &mut this.cfg.light_minute,
                                                    15,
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
                                    .gap(px(8.0))
                                    .child(
                                        Icon::new(IconName::Moon)
                                            .size(px(15.0))
                                            .text_color(rgb(pal.accent)),
                                    )
                                    .child(div().text_sm().child("Dark"))
                                    .child(
                                        Button::new("t-dark-m")
                                            .xsmall()
                                            .label("-15m")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                Self::step_time(
                                                    &mut this.cfg.dark_hour,
                                                    &mut this.cfg.dark_minute,
                                                    -15,
                                                );
                                                this.persist_and_sync();
                                                cx.notify();
                                            })),
                                    )
                                    .child(div().text_sm().child(dark_str))
                                    .child(
                                        Button::new("t-dark-p")
                                            .xsmall()
                                            .label("+15m")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                Self::step_time(
                                                    &mut this.cfg.dark_hour,
                                                    &mut this.cfg.dark_minute,
                                                    15,
                                                );
                                                this.persist_and_sync();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(self.setting_card(
                pal,
                IconName::Pause,
                "Postpone control",
                if is_postponed {
                    "Delay is currently active"
                } else {
                    "Temporarily delay the next scheduled switch"
                },
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(Self::dropdown_select(
                        "dd-postpone-dur",
                        format!("{} min", self.cfg.postpone_minutes),
                        postpone_opts,
                        130.0,
                        pal,
                        cx,
                        |this, idx, _| {
                            this.cfg.postpone_minutes = POSTPONE_OPTIONS[idx];
                            this.persist_and_sync();
                        },
                    ))
                    .child(
                        Switch::new("sw-postpone")
                            .checked(is_postponed)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                if *v {
                                    let now = SystemTime::now()
                                        .duration_since(UNIX_EPOCH)
                                        .map(|d| d.as_secs())
                                        .unwrap_or(0);
                                    this.cfg.postponed_until_epoch =
                                        now + (this.cfg.postpone_minutes as u64) * 60;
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
                    .child("Not set"),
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
                    .child(Icon::new(action.icon()).size(px(16.0)).text_color(rgb(muted)))
                    .child(div().text_sm().text_color(rgb(text_color)).child(action.label())),
            )
            .child(right_items)
    }

    fn render_hotkeys(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = if self.recording_target.is_some() {
            "Recording shortcut — press Esc to cancel, Backspace to clear. Windows key is captured safely."
        } else {
            "Hover a row to add (+) or clear (×) shortcuts. Click a shortcut to record a new key combination."
        };

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.setting_card(
                pal,
                IconName::Keyboard,
                "Enable global hotkeys",
                "Disabled by default until you assign shortcuts",
                Switch::new("sw-hotkeys")
                    .checked(self.cfg.hotkey_enabled)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.hotkey_enabled = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .rounded_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .bg(rgb(pal.card_bg))
                    .child(self.render_hotkey_row(HotkeyAction::Toggle, pal, cx))
                    .child(div().w_full().h(px(1.0)).bg(rgb(pal.border)))
                    .child(self.render_hotkey_row(HotkeyAction::ForceLight, pal, cx))
                    .child(div().w_full().h(px(1.0)).bg(rgb(pal.border)))
                    .child(self.render_hotkey_row(HotkeyAction::ForceDark, pal, cx)),
            )
            .child(div().text_xs().text_color(rgb(pal.muted)).child(hint))
    }

    fn render_scripts(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.setting_card(
                pal,
                IconName::Terminal,
                "Run custom scripts on theme switch",
                "Executes user commands silently on Light/Dark transitions",
                Switch::new("sw-scripts")
                    .checked(self.cfg.scripts_enabled)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.scripts_enabled = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .when(self.cfg.scripts.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .p(px(16.0))
                        .rounded_lg()
                        .bg(rgb(pal.card_bg))
                        .border_1()
                        .border_color(rgb(pal.border))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child("No scripts configured. Add [[scripts]] entries in config.toml."),
                        )
                        .child(
                            Button::new("btn-scripts-cfg")
                                .small()
                                .label("Open Folder")
                                .on_click(|_, _, _| ipc::open_config_folder()),
                        ),
                )
            })
            .children(self.cfg.scripts.iter().enumerate().map(|(i, s)| {
                let enabled = s.enabled;
                let name = truncate_text_end(&s.name, 42);
                let dir_display = truncate_path_left(&s.working_directory, 42);
                let desc = if s.working_directory.is_empty() {
                    s.command.clone()
                } else {
                    format!("{} ({})", s.command, dir_display)
                };
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .w_full()
                    .min_w_0()
                    .p(px(12.0))
                    .rounded_lg()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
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
                                    .child(desc),
                            ),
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
                    )
            }))
    }

    fn render_about(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot_color, status_label) = if self.cfg.paused {
            (pal.warn, "Background Service Paused")
        } else if self.service_running {
            (pal.ok, "Background Service Active")
        } else {
            (pal.danger, "Background Service Stopped")
        };

        let ram_text = match (self.service_running, self.service_ram_mb) {
            (true, Some(mb)) => format!("Estimated memory usage: ~{mb:.1} MB RAM"),
            _ => String::from("Estimated memory usage: 0.0 MB RAM"),
        };

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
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
                            .child(div().size(px(10.0)).rounded_full().bg(rgb(dot_color)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(pal.text))
                                            .child(status_label),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(ram_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Button::new("btn-pause-resume")
                                    .small()
                                    .primary()
                                    .icon(Icon::new(if self.cfg.paused {
                                        IconName::Play
                                    } else {
                                        IconName::Pause
                                    }))
                                    .label(if self.cfg.paused { "Resume" } else { "Pause" })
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
                                    .label("Restart")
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
                IconName::Info,
                "Architecture & Stack",
                "Rust + GPUI 0.3 + GPUI Component + Win32 Background Service",
                div().text_xs().text_color(rgb(pal.muted)).child("v0.4.0"),
            ))
    }

    fn render_settings(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.setting_card(
                pal,
                IconName::Play,
                "Start background service with Windows",
                "Launches automatically when you sign in to Windows",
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
                "Show taskbar tray icon",
                "Optional background indicator (disabled by default)",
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
                IconName::FolderOpen,
                "Configuration file",
                "Stored in %APPDATA%\\Umbra\\config.toml",
                Button::new("btn-open-cfg")
                    .small()
                    .label("Open Folder")
                    .on_click(|_, _, _| ipc::open_config_folder()),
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
            NavPage::Personalization => "Personalization",
            NavPage::Conditions => "Conditions",
            NavPage::Schedule => "Schedule",
            NavPage::Hotkeys => "Hotkeys",
            NavPage::Scripts => "Scripts",
            NavPage::About => "About",
            NavPage::Settings => "Settings",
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
                let view = cx.new(|cx| UmbraApp::new(cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
