use crate::app::{EditField, OcasumApp};
use crate::palettes::UiPalette;
use crate::tokens::{colors, layout, radii, sizes, spacing, swatches};
use gpui::{Context, ObjectFit, div, img, prelude::*, px, rgb, rgba};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::slider::Slider;
use gpui_component::switch::Switch;
use gpui_component::tooltip::Tooltip;
use gpui_component::{Disableable as _, Sizable as _};
use gpui_kit_assets::IconName;
use ocasum_core::config::{
    AreaBehavior, WallpaperMode, WallpaperPosition, hex_to_u32, kelvin_to_preview_rgb,
    relative_night_light_overlay_rgba, truncate_path_left, truncate_text_end,
};
use std::path::PathBuf;

impl OcasumApp {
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
                    .aspect_ratio(16.0 / 9.0)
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

    fn render_display_panel(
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
        let (label, nl_on, kelvin, br_on, brightness, temp_slider, br_slider) = if light {
            (
                self.tr("pers.wp.light_mode"),
                self.cfg.light_night_light_on,
                self.cfg.light_night_light_kelvin.clamp(1200, 6500),
                self.cfg.light_brightness_on,
                self.cfg.light_brightness.min(100),
                &self.display_sliders.temp_light,
                &self.display_sliders.br_light,
            )
        } else {
            (
                self.tr("pers.wp.dark_mode"),
                self.cfg.dark_night_light_on,
                self.cfg.dark_night_light_kelvin.clamp(1200, 6500),
                self.cfg.dark_brightness_on,
                self.cfg.dark_brightness.min(100),
                &self.display_sliders.temp_dark,
                &self.display_sliders.br_dark,
            )
        };
        let br_supported = self.daemon_status.brightness_supported;
        let br_active = br_supported && br_on;
        let path_exists = !slot.path.is_empty() && PathBuf::from(&slot.path).exists();
        let solid_u32 = hex_to_u32(&slot.solid_color);
        let is_picture = slot.mode == WallpaperMode::Picture;
        let is_spotlight = slot.mode == WallpaperMode::Spotlight;
        let tint_rgba = relative_night_light_overlay_rgba(
            nl_on,
            kelvin,
            self.daemon_status.current_night_light_on,
            self.daemon_status.current_night_light_kelvin,
        );
        let br_dim_alpha = if br_active {
            (((100u8.saturating_sub(brightness)) as f32 / 100.0) * 115.0)
                .round()
                .clamp(0.0, 115.0) as u32
        } else {
            0
        };
        let temp_badge = if nl_on {
            format!("{kelvin}K")
        } else {
            self.tr("pers.display.nl_off")
        };
        let br_badge = if br_on {
            format!("{brightness}%")
        } else {
            self.tr("pers.display.nl_off")
        };
        let k_dim = if nl_on { 1.0 } else { layout::DIMMED_OPACITY };
        let nl_swatch = if nl_on {
            kelvin_to_preview_rgb(kelvin)
        } else {
            pal.border
        };

        let sw_nl_id = if light { "sw-nl-light" } else { "sw-nl-dark" };
        let sw_br_id = if light { "sw-br-light" } else { "sw-br-dark" };

        div()
            .flex_1()
            .min_w_0()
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
                    .aspect_ratio(16.0 / 9.0)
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
                    .when(tint_rgba != 0, |d| {
                        d.child(div().absolute().inset_0().bg(rgba(tint_rgba)))
                    })
                    .when(br_dim_alpha > 0, |d| {
                        d.child(div().absolute().inset_0().bg(rgba(br_dim_alpha)))
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(spacing::SM))
                            .left(px(spacing::SM))
                            .min_w(px(74.0))
                            .px(px(spacing::SM))
                            .py(px(spacing::XS))
                            .rounded(px(radii::SM))
                            .bg(rgba(0x0000_009E))
                            .flex()
                            .flex_col()
                            .gap(px(spacing::XXS))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::XS))
                                    .text_xs()
                                    .text_color(rgb(0xFFFFFF))
                                    .child(
                                        Icon::new(IconName::Thermometer)
                                            .size(px(sizes::ICON_XS))
                                            .text_color(rgb(if nl_on { nl_swatch } else { 0xD4D4D8 })),
                                    )
                                    .child(temp_badge),
                            )
                            .when(br_supported, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::XS))
                                        .text_xs()
                                        .text_color(rgb(0xFFFFFF))
                                        .child(
                                            Icon::new(IconName::Sun)
                                                .size(px(sizes::ICON_XS))
                                                .text_color(rgb(if br_on {
                                                    0xFDE047
                                                } else {
                                                    0xD4D4D8
                                                })),
                                        )
                                        .child(br_badge),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::SM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::SM))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text))
                                    .child(self.tr("pers.display.temperature")),
                            )
                            .child(
                                Switch::new(sw_nl_id)
                                    .checked(nl_on)
                                    .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                        if light {
                                            this.cfg.light_night_light_on = *v;
                                        } else {
                                            this.cfg.dark_night_light_on = *v;
                                        }
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(12.0))
                            .py(px(6.0))
                            .opacity(k_dim)
                            .child(Slider::new(temp_slider).horizontal().disabled(!nl_on)),
                    ),
            )
            .when(br_supported || cfg!(debug_assertions), |d| {
                let effective_on = br_supported && br_on;
                let dim = if effective_on {
                    1.0
                } else {
                    layout::DIMMED_OPACITY
                };
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(spacing::SM))
                        .when(!br_supported, |d| d.opacity(layout::DIMMED_OPACITY))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(spacing::SM))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::XS))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(self.tr("pers.display.brightness")),
                                        )
                                        .when(!br_supported, |d| {
                                            d.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.muted))
                                                    .child(self.tr("pers.display.brightness_unavailable")),
                                            )
                                        }),
                                )
                                .child(
                                    Switch::new(sw_br_id)
                                        .checked(effective_on)
                                        .disabled(!br_supported)
                                        .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                            if light {
                                                this.cfg.light_brightness_on = *v;
                                            } else {
                                                this.cfg.dark_brightness_on = *v;
                                            }
                                            this.persist_and_sync();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .px(px(12.0))
                                .py(px(6.0))
                                .opacity(dim)
                                .child(
                                    Slider::new(br_slider)
                                        .horizontal()
                                        .disabled(!effective_on),
                                ),
                        ),
                )
            })
            .children(self.daemon_status.hdr_monitors.iter().enumerate().filter_map(|(i, mon)| {
                let sl = if light {
                    self.display_sliders.hdr_light.get(&mon.path)
                } else {
                    self.display_sliders.hdr_dark.get(&mon.path)
                }?;
                let target = self
                    .cfg
                    .hdr_monitor_targets
                    .iter()
                    .find(|t| t.path == mon.path);
                let (on, nits) = match (light, target) {
                    (true, Some(t)) => (t.light_on, t.light_nits),
                    (false, Some(t)) => (t.dark_on, t.dark_nits),
                    (true, None) => (false, mon.current_nits),
                    (false, None) => (false, (mon.current_nits.saturating_sub(60)).max(80)),
                };
                let dim = if on { 1.0 } else { layout::DIMMED_OPACITY };
                let path = mon.path.clone();
                let cur_nits = mon.current_nits;
                let warn_text = self.tr("pers.display.hdr_warning");
                let sw_id = if light { ("sw-hdr-l", i) } else { ("sw-hdr-d", i) };
                let tip_id = if light { ("hdr-tip-l", i) } else { ("hdr-tip-d", i) };
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(spacing::SM))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(spacing::SM))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing::XS))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(format!(
                                                    "{} ({}) — {} nits",
                                                    self.tr("pers.display.hdr_title"),
                                                    mon.name,
                                                    nits
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(tip_id)
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .tooltip(move |window, cx| {
                                                    Tooltip::new(warn_text.clone())
                                                        .build(window, cx)
                                                })
                                                .child(
                                                    Icon::new(IconName::TriangleAlert)
                                                        .size(px(sizes::ICON_XS))
                                                        .text_color(rgb(pal.warn)),
                                                ),
                                        ),
                                )
                                .child(
                                    Switch::new(sw_id)
                                        .checked(on)
                                        .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                            let t = this.ensure_hdr_target_mut(&path, cur_nits);
                                            if light {
                                                t.light_on = *v;
                                            } else {
                                                t.dark_on = *v;
                                            }
                                            this.persist_and_sync();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .px(px(12.0))
                                .py(px(6.0))
                                .opacity(dim)
                                .child(Slider::new(sl).horizontal().disabled(!on)),
                        ),
                )
            }))
            .when(
                self.daemon_status.hdr_monitors.is_empty() && cfg!(debug_assertions),
                |d| {
                    let warn_text = self.tr("pers.display.hdr_warning");
                    let sw_id = if light {
                        "sw-hdr-preview-l"
                    } else {
                        "sw-hdr-preview-d"
                    };
                    let tip_id = if light {
                        "hdr-tip-preview-l"
                    } else {
                        "hdr-tip-preview-d"
                    };
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::SM))
                            .opacity(layout::DIMMED_OPACITY)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(spacing::SM))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing::XS))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text))
                                                    .child(self.tr("pers.display.hdr_title")),
                                            )
                                            .child(
                                                div()
                                                    .id(tip_id)
                                                    .flex()
                                                    .items_center()
                                                    .cursor_pointer()
                                                    .tooltip(move |window, cx| {
                                                        Tooltip::new(warn_text.clone())
                                                            .build(window, cx)
                                                    })
                                                    .child(
                                                        Icon::new(IconName::TriangleAlert)
                                                            .size(px(sizes::ICON_XS))
                                                            .text_color(rgb(pal.warn)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.muted))
                                                    .child(self.tr("pers.display.hdr_unavailable")),
                                            ),
                                    )
                                    .child(Switch::new(sw_id).checked(false).disabled(true)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .child(
                                        Slider::new(&self.display_sliders.hdr_preview)
                                            .horizontal()
                                            .disabled(true),
                                    ),
                            ),
                    )
                },
            )
    }

    fn render_display_three_step_switch(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let step: u8 = if !self.cfg.switch_display {
            0
        } else if !self.cfg.display_advanced_enabled {
            1
        } else {
            2
        };
        let fill_color = match step {
            0 => pal.surface_alt,
            1 => pal.text,
            _ => pal.accent,
        };
        let fill_w = match step {
            0 => 0.0,
            1 => 42.0,
            _ => 62.0,
        };
        let thumb_bg = match step {
            0 => pal.muted,
            1 => pal.card_bg,
            _ => 0xFFFFFF,
        };
        let thumb_x = match step {
            0 => 2.0,
            1 => 22.0,
            _ => 42.0,
        };

        div()
            .relative()
            .w(px(64.0))
            .h(px(24.0))
            .rounded_full()
            .bg(rgb(pal.surface_alt))
            .border_1()
            .border_color(rgb(pal.border))
            .overflow_hidden()
            .flex_shrink_0()
            .when(fill_w > 0.0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(fill_w))
                        .rounded_full()
                        .bg(rgb(fill_color)),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .ml(px(thumb_x))
                            .size(px(18.0))
                            .rounded_full()
                            .bg(rgb(thumb_bg))
                            .shadow_sm(),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .w_full()
                    .h_full()
                    .child(
                        div()
                            .id("disp-3step-off")
                            .flex_1()
                            .h_full()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.switch_display = false;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("disp-3step-normal")
                            .flex_1()
                            .h_full()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cfg.switch_display = true;
                                this.cfg.display_advanced_enabled = false;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("disp-3step-adv")
                            .flex_1()
                            .h_full()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.switch_display = true;
                                this.cfg.display_advanced_enabled = true;
                                if this.cfg.display_steps.is_empty() {
                                    this.cfg.display_steps =
                                        ocasum_core::config::default_display_steps();
                                    this.selected_display_step = Some(0);
                                }
                                this.sync_pin_controls(window, cx);
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_display_card(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let adv_on = self.cfg.display_advanced_enabled;
        let body_dim = if self.cfg.switch_display {
            1.0
        } else {
            layout::DIMMED_OPACITY
        };

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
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
                                Icon::new(IconName::Sun)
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
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing::SM))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(pal.text))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(self.tr("pers.display.title")),
                                            )
                                            .when(self.cfg.switch_display && adv_on, |d| {
                                                d.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(pal.muted))
                                                        .opacity(0.65)
                                                        .child(self.tr("pers.display.adv_badge")),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(self.tr("pers.display.desc")),
                                    ),
                            ),
                    )
                    .child(self.render_display_three_step_switch(pal, cx)),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .opacity(body_dim)
                    .when(!adv_on, |d| {
                        d.child(
                            div()
                                .flex()
                                .gap(px(spacing::XXXL))
                                .w_full()
                                .min_w_0()
                                .child(self.render_display_panel(true, pal, cx))
                                .child(self.render_display_panel(false, pal, cx)),
                        )
                    })
                    .when(adv_on, |d| {
                        d.child(self.render_display_advanced_inline(pal, cx))
                    }),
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
                    .aspect_ratio(16.0 / 9.0)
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

    fn render_accent_panel(
        &self,
        light: bool,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_hex = if light {
            &self.cfg.light_accent_hex
        } else {
            &self.cfg.dark_accent_hex
        };
        let auto_accent = if light {
            self.cfg.light_auto_accent
        } else {
            self.cfg.dark_auto_accent
        };
        let wheel = if light {
            self.accent_wheel_light.clone()
        } else {
            self.accent_wheel_dark.clone()
        };
        let label = if light {
            self.tr("pers.wp.light_mode")
        } else {
            self.tr("pers.wp.dark_mode")
        };
        let is_custom = !swatches::ACCENT
            .iter()
            .any(|hex| active_hex.eq_ignore_ascii_case(hex));
        let swatches_dim = if auto_accent {
            layout::DIMMED_OPACITY
        } else {
            1.0
        };
        let sw_id = if light {
            "sw-auto-accent-light"
        } else {
            "sw-auto-accent-dark"
        };
        let plus_id = if light {
            "accent-plus-light"
        } else {
            "accent-plus-dark"
        };
        let swatch_prefix = if light { "swatch-l" } else { "swatch-d" };
        let hex_label = active_hex.clone();

        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(spacing::LG))
            .p(px(spacing::XL))
            .rounded_md()
            .bg(rgb(pal.surface_alt))
            .border_1()
            .border_color(rgb(pal.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::SM))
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
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(hex_label),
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
                            .text_color(rgb(pal.text))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(self.tr("pers.accent.auto_short")),
                    )
                    .child(
                        Switch::new(sw_id)
                            .checked(auto_accent)
                            .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                if light {
                                    this.cfg.light_auto_accent = *v;
                                } else {
                                    this.cfg.dark_auto_accent = *v;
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
                    .opacity(swatches_dim)
                    .children(swatches::ACCENT.iter().enumerate().map(|(idx, hex)| {
                        let hex_s = (*hex).to_string();
                        let selected = active_hex.eq_ignore_ascii_case(hex);
                        let el = div()
                            .id((swatch_prefix, idx))
                            .size(px(sizes::SWATCH_MD))
                            .rounded_md()
                            .bg(rgb(hex_to_u32(hex)))
                            .border_2()
                            .border_color(rgb(if selected && !auto_accent {
                                pal.text
                            } else {
                                pal.border
                            }));
                        if auto_accent {
                            el
                        } else {
                            el.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                                if light {
                                    this.cfg.light_accent_hex = hex_s.clone();
                                    this.cfg.light_auto_accent = false;
                                } else {
                                    this.cfg.dark_accent_hex = hex_s.clone();
                                    this.cfg.dark_auto_accent = false;
                                }
                                this.persist_and_sync();
                                cx.notify();
                            }))
                        }
                    }))
                    .child(Self::render_wheel_plus_button(
                        plus_id,
                        active_hex,
                        is_custom,
                        auto_accent,
                        wheel,
                        pal,
                    )),
            )
    }

    pub(crate) fn render_personalization(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            (
                dark_only_label.clone(),
                self.cfg.accent_titlebar_dark_only,
                None,
            ),
            (
                light_only_label.clone(),
                !self.cfg.accent_titlebar_dark_only,
                None,
            ),
        ];
        let taskbar_scope_opts = vec![
            (
                dark_only_label.clone(),
                self.cfg.accent_taskbar_dark_only,
                None,
            ),
            (
                light_only_label.clone(),
                !self.cfg.accent_taskbar_dark_only,
                None,
            ),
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
        let accent_dim = if self.cfg.switch_accent_color {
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
            .child(self.render_display_card(pal, cx))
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
                            .gap(px(spacing::XXL))
                            .w_full()
                            .min_w_0()
                            .opacity(accent_dim)
                            .child(self.render_accent_panel(true, pal, cx))
                            .child(self.render_accent_panel(false, pal, cx)),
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
}
