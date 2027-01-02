use crate::app::{ColorWheelView, EditField, NavPage, OcasumApp};
use crate::palettes::UiPalette;
use crate::tokens::{brand, layout, radii, sizes, spacing};
use gpui::{
    Context, ElementId, Entity, Focusable, ObjectFit, SharedString, Window, WindowControlArea, div,
    img, linear_color_stop, linear_gradient, prelude::*, px, rgb,
};
use gpui_component::Icon;
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState};
use gpui_component::popover::Popover;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName;
use ocasum_core::config::{ThemeMode, hex_to_u32, load_daemon_status, truncate_text_end};
use std::path::PathBuf;
use std::rc::Rc;

fn luminance_u32(color: u32) -> f32 {
    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
    let b = (color & 0xFF) as f32 / 255.0;
    0.299 * r + 0.587 * g + 0.114 * b
}

pub fn eclipse_logo_mark(size_px: f32) -> impl IntoElement {
    let scale = size_px / sizes::TITLEBAR_ICON;
    div()
        .relative()
        .size(px(size_px))
        .flex_shrink_0()
        .child(
            div()
                .absolute()
                .left(px(1.8 * scale))
                .top(px(1.8 * scale))
                .size(px(15.2 * scale))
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
                .left(px(4.9 * scale))
                .top(px(4.9 * scale))
                .size(px(13.8 * scale))
                .rounded_full()
                .bg(linear_gradient(
                    135.0,
                    linear_color_stop(rgb(brand::ECLIPSE_BODY_START), 0.0),
                    linear_color_stop(rgb(brand::ECLIPSE_BODY_END), 1.0),
                )),
        )
}

impl OcasumApp {
    pub(crate) fn render_wheel_popover(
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

    pub(crate) fn render_wheel_plus_button(
        id: impl Into<ElementId> + Clone,
        hex: &str,
        is_custom: bool,
        disabled: bool,
        wheel: Entity<ColorWheelView>,
        pal: &UiPalette,
    ) -> impl IntoElement {
        let card_bg = pal.card_bg;
        let border = pal.border;
        let text_c = pal.text;
        let surface_alt = pal.surface_alt;
        let pop_id = id.clone().into();
        let preview_u32 = hex_to_u32(hex);

        if disabled {
            return div()
                .id(id)
                .size(px(sizes::SWATCH_MD))
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(surface_alt))
                .border_1()
                .border_color(rgb(border))
                .child(
                    Icon::new(IconName::Plus)
                        .size(px(sizes::ICON_MD))
                        .text_color(rgb(pal.muted)),
                )
                .into_any_element();
        }

        let trigger = Button::new(id)
            .xsmall()
            .w(px(sizes::SWATCH_MD))
            .h(px(sizes::SWATCH_MD))
            .p_0()
            .rounded_md()
            .bg(rgb(if is_custom { preview_u32 } else { surface_alt }))
            .border_2()
            .border_color(rgb(if is_custom { text_c } else { border }))
            .child(
                Icon::new(IconName::Plus)
                    .size(px(sizes::ICON_MD))
                    .text_color(rgb(if is_custom {
                        if luminance_u32(preview_u32) > 0.55 {
                            0x18181B
                        } else {
                            0xFFFFFF
                        }
                    } else {
                        text_c
                    })),
            );

        Popover::new(SharedString::from(format!("cpplus:{pop_id:?}")))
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
            .into_any_element()
    }

    pub(crate) fn dropdown_select(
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
            .content(move |pop_state, _window, cx| {
                let weak_inner = weak.clone();
                let pop_entity = cx.entity().clone();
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
                            pop_item.update(cx, |p, cx| {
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
                                    if let Some(path) = preview.clone() {
                                        d.child(
                                            img(path)
                                                .size(px(sizes::CURSOR_THUMB))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                    } else {
                                        d
                                    }
                                }),
                        );
                    list = list.child(item);
                }
                let _ = pop_state;
                list
            })
    }

    pub(crate) fn render_custom_titlebar(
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
                    .child(eclipse_logo_mark(sizes::TITLEBAR_ICON))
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

    pub(crate) fn nav_item(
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
                this.daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
                if page == NavPage::About {
                    this.refresh_service_status();
                } else if page == NavPage::Settings && !this.adm.detected_once {
                    this.refresh_adm_detection_async(cx);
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

    pub(crate) fn render_sidebar(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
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

    pub(crate) fn setting_card(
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

    pub(crate) fn render_banner(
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

    pub(crate) fn step_time(hour: &mut u8, minute: &mut u8, delta_min: i32) {
        let total = ((*hour as i32) * 60 + (*minute as i32) + delta_min).rem_euclid(1440);
        *hour = (total / 60) as u8;
        *minute = (total % 60) as u8;
    }

    pub(crate) fn step_postpone(hours: &mut u32, minutes: &mut u32, delta_min: i32) {
        let cur = (*hours as i32) * 60 + (*minutes as i32);
        let next = (cur + delta_min).clamp(1, 23 * 60 + 59);
        *hours = (next / 60) as u32;
        *minutes = (next % 60) as u32;
    }

    pub(crate) fn neutral_checkbox(
        id: impl Into<ElementId>,
        checked: bool,
        disabled: bool,
        label: Option<String>,
        pal: &UiPalette,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let box_bg = if checked { pal.text } else { pal.card_bg };
        let box_border = if checked { pal.text } else { pal.muted };
        let check_fg = pal.card_bg;
        let text_c = pal.text;

        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(spacing::MD))
            .when(disabled, |d| d.opacity(layout::DIMMED_OPACITY))
            .when(!disabled, |d| d.cursor_pointer())
            .when(!disabled, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    on_toggle(this, !checked, window, cx);
                    cx.notify();
                }))
            })
            .child(
                div()
                    .size(px(16.0))
                    .rounded(px(radii::SM))
                    .bg(rgb(box_bg))
                    .border_1()
                    .border_color(rgb(box_border))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(checked, |d| {
                        d.child(
                            Icon::new(IconName::Check)
                                .size(px(11.0))
                                .text_color(rgb(check_fg)),
                        )
                    }),
            )
            .when_some(label, |d, txt| {
                d.child(div().text_sm().text_color(rgb(text_c)).child(txt))
            })
    }

    pub(crate) fn clickable_numeric(
        &self,
        id: impl Into<ElementId>,
        field: EditField,
        display: String,
        state: &Entity<InputState>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.editing_field == Some(field) {
            div()
                .w(px(width))
                .flex_shrink_0()
                .child(Input::new(state).small())
                .into_any_element()
        } else {
            let pal = UiPalette::resolve(self.mode);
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

    #[cfg(debug_assertions)]
    pub(crate) fn render_dev_overlay(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                            Button::new("dev-open-welcome")
                                .xsmall()
                                .label("Preview Welcome Modal")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cfg.onboarding_completed = false;
                                    this.refresh_adm_detection_async(cx);
                                    this.dev_menu_open = false;
                                    cx.notify();
                                })),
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
