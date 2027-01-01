use crate::app::OcasumApp;
use crate::palettes::UiPalette;
use crate::tokens::{layout, radii, sizes, spacing};
use gpui::{Context, div, prelude::*, px, rgb, rgba};
use gpui_component::Icon;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use ocasum_core::config::{
    DisplayStep, ThemeMode, default_display_steps, kelvin_to_preview_rgb, resolve_display_target,
};

fn step_time_wrap(step: &mut DisplayStep, delta_min: i32) {
    let total = (step.hour as i32) * 60 + (step.minute as i32) + delta_min;
    let wrapped = total.rem_euclid(1440);
    step.hour = (wrapped / 60) as u8;
    step.minute = (wrapped % 60) as u8;
}

impl OcasumApp {
    fn render_display_timeline(&self, pal: &UiPalette) -> impl IntoElement {
        let mut preview_cfg = self.cfg.clone();
        preview_cfg.display_advanced_enabled = true;
        let show_br = self.daemon_status.brightness_supported && self.cfg.switch_brightness;

        let segments: Vec<_> = (0..48u32)
            .map(|slot| {
                let secs = slot * 1800 + 900;
                let (nl_on, kelvin, br, _) =
                    resolve_display_target(&preview_cfg, ThemeMode::Dark, secs);
                let bg_u32 = if preview_cfg.display_steps.is_empty() {
                    pal.surface_alt
                } else if nl_on {
                    kelvin_to_preview_rgb(kelvin)
                } else {
                    0xD4E4FF
                };
                let dim_alpha = if show_br && !preview_cfg.display_steps.is_empty() {
                    (((100u8.saturating_sub(br)) as f32 / 100.0) * 160.0)
                        .round()
                        .clamp(0.0, 170.0) as u32
                } else {
                    0
                };
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .bg(rgb(bg_u32))
                    .when(dim_alpha > 0, |d| {
                        d.child(div().absolute().inset_0().bg(rgba(dim_alpha)))
                    })
            })
            .collect();

        let markers: Vec<_> = self
            .cfg
            .display_steps
            .iter()
            .map(|s| {
                let frac = (((s.hour.min(23) as f32) * 60.0 + (s.minute.min(59) as f32)) / 1440.0)
                    .clamp(0.0, 1.0);
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(gpui::relative(frac))
                    .w(px(2.0))
                    .bg(rgb(pal.text))
            })
            .collect();

        let axis_hours: [u8; 5] = [0, 6, 12, 18, 0];
        let axis_labels: Vec<_> = axis_hours
            .iter()
            .map(|h| {
                div()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(self.format_clock_time(*h, 0))
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .w_full()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(32.0))
                    .rounded(px(radii::SM))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .children(segments)
                    .children(markers),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .children(axis_labels),
            )
    }

    pub(crate) fn render_display_advanced_modal(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let br_supported = self.daemon_status.brightness_supported;
        let adv_enabled = self.cfg.display_advanced_enabled;
        let content_dim = if adv_enabled {
            1.0
        } else {
            layout::DIMMED_OPACITY
        };

        let mut sorted: Vec<(usize, &DisplayStep)> =
            self.cfg.display_steps.iter().enumerate().collect();
        sorted.sort_by_key(|(_, s)| (s.hour, s.minute));

        div()
            .id("display-adv-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(spacing::XXXL))
            .bg(rgba(0x0000_00A8))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_display_advanced_modal = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("display-adv-dialog")
                    .w(px(660.0))
                    .max_w_full()
                    .max_h(px(600.0))
                    .p(px(22.0))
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
                            .justify_between()
                            .gap(px(spacing::MD))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::MD))
                                    .child(
                                        Icon::new(IconName::SlidersHorizontal)
                                            .size(px(sizes::ICON_LG))
                                            .text_color(rgb(pal.accent)),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .text_color(rgb(pal.text))
                                            .child(self.tr("pers.display.adv_title")),
                                    ),
                            )
                            .child(
                                Button::new("display-adv-x")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::new(IconName::X))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_display_advanced_modal = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::LG))
                            .p(px(spacing::LG))
                            .rounded_md()
                            .bg(rgb(pal.surface_alt))
                            .border_1()
                            .border_color(rgb(pal.border))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XXS))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(pal.text))
                                            .child(self.tr("pers.display.adv_enable_title")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(self.tr("pers.display.adv_enable_desc")),
                                    ),
                            )
                            .child(
                                Switch::new("sw-display-adv")
                                    .checked(adv_enabled)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.display_advanced_enabled = *v;
                                        if *v && this.cfg.display_steps.is_empty() {
                                            this.cfg.display_steps = default_display_steps();
                                        }
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::LG))
                            .opacity(content_dim)
                            .child(self.render_display_timeline(pal))
                            .child(
                                div()
                                    .id("display-steps-scroll")
                                    .max_h(px(230.0))
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::SM))
                                    .when(sorted.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .p(px(spacing::LG))
                                                .rounded_md()
                                                .bg(rgb(pal.surface_alt))
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child(self.tr("pers.display.steps_empty")),
                                        )
                                    })
                                    .children(sorted.into_iter().map(|(orig_idx, step)| {
                                        let time_str =
                                            self.format_clock_time(step.hour, step.minute);
                                        let nl_on = step.night_light_on;
                                        let kelvin = step.kelvin.clamp(1200, 6500);
                                        let br = step.brightness.min(100);
                                        let k_dim = if nl_on {
                                            1.0
                                        } else {
                                            layout::DIMMED_OPACITY
                                        };
                                        let swatch = if nl_on {
                                            kelvin_to_preview_rgb(kelvin)
                                        } else {
                                            pal.border
                                        };

                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(spacing::SM))
                                            .p(px(spacing::MD))
                                            .rounded_md()
                                            .bg(rgb(pal.surface_alt))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(spacing::XS))
                                                    .flex_shrink_0()
                                                    .child(
                                                        Button::new(("step-tm", orig_idx))
                                                            .xsmall()
                                                            .label("-15m")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(s) = this
                                                                        .cfg
                                                                        .display_steps
                                                                        .get_mut(orig_idx)
                                                                    {
                                                                        step_time_wrap(s, -15);
                                                                        this.persist_and_sync();
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .min_w(px(64.0))
                                                            .text_center()
                                                            .text_xs()
                                                            .text_color(rgb(pal.text))
                                                            .child(time_str),
                                                    )
                                                    .child(
                                                        Button::new(("step-tp", orig_idx))
                                                            .xsmall()
                                                            .label("+15m")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(s) = this
                                                                        .cfg
                                                                        .display_steps
                                                                        .get_mut(orig_idx)
                                                                    {
                                                                        step_time_wrap(s, 15);
                                                                        this.persist_and_sync();
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(spacing::XS))
                                                    .child(
                                                        div()
                                                            .size(px(10.0))
                                                            .rounded_full()
                                                            .bg(rgb(swatch)),
                                                    )
                                                    .child(
                                                        Switch::new(("step-nl", orig_idx))
                                                            .checked(nl_on)
                                                            .on_click(cx.listener(
                                                                move |this, v: &bool, _, cx| {
                                                                    if let Some(s) = this
                                                                        .cfg
                                                                        .display_steps
                                                                        .get_mut(orig_idx)
                                                                    {
                                                                        s.night_light_on = *v;
                                                                        this.persist_and_sync();
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(spacing::XS))
                                                    .opacity(k_dim)
                                                    .child(
                                                        Button::new(("step-km", orig_idx))
                                                            .xsmall()
                                                            .label("-")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(s) = this
                                                                        .cfg
                                                                        .display_steps
                                                                        .get_mut(orig_idx)
                                                                    {
                                                                        s.kelvin = s
                                                                            .kelvin
                                                                            .saturating_sub(200)
                                                                            .max(1200);
                                                                        this.persist_and_sync();
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .min_w(px(46.0))
                                                            .text_center()
                                                            .text_xs()
                                                            .text_color(rgb(pal.text))
                                                            .child(format!("{kelvin}K")),
                                                    )
                                                    .child(
                                                        Button::new(("step-kp", orig_idx))
                                                            .xsmall()
                                                            .label("+")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(s) = this
                                                                        .cfg
                                                                        .display_steps
                                                                        .get_mut(orig_idx)
                                                                    {
                                                                        s.kelvin = s
                                                                            .kelvin
                                                                            .saturating_add(200)
                                                                            .min(6500);
                                                                        this.persist_and_sync();
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .when(br_supported, |d| {
                                                d.child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(spacing::XS))
                                                        .child(
                                                            Button::new(("step-bm", orig_idx))
                                                                .xsmall()
                                                                .label("-")
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        if let Some(s) = this
                                                                            .cfg
                                                                            .display_steps
                                                                            .get_mut(orig_idx)
                                                                        {
                                                                            s.brightness = s
                                                                                .brightness
                                                                                .saturating_sub(5);
                                                                            this.persist_and_sync();
                                                                            cx.notify();
                                                                        }
                                                                    },
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .min_w(px(34.0))
                                                                .text_center()
                                                                .text_xs()
                                                                .text_color(rgb(pal.text))
                                                                .child(format!("{br}%")),
                                                        )
                                                        .child(
                                                            Button::new(("step-bp", orig_idx))
                                                                .xsmall()
                                                                .label("+")
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        if let Some(s) = this
                                                                            .cfg
                                                                            .display_steps
                                                                            .get_mut(orig_idx)
                                                                        {
                                                                            s.brightness = s
                                                                                .brightness
                                                                                .saturating_add(5)
                                                                                .min(100);
                                                                            this.persist_and_sync();
                                                                            cx.notify();
                                                                        }
                                                                    },
                                                                )),
                                                        ),
                                                )
                                            })
                                            .child(
                                                Button::new(("step-del", orig_idx))
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(Icon::new(IconName::Trash))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if orig_idx
                                                                < this.cfg.display_steps.len()
                                                            {
                                                                this.cfg
                                                                    .display_steps
                                                                    .remove(orig_idx);
                                                                this.persist_and_sync();
                                                                cx.notify();
                                                            }
                                                        },
                                                    )),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(spacing::MD))
                                    .child(
                                        Button::new("display-add-step")
                                            .small()
                                            .icon(Icon::new(IconName::Plus))
                                            .label(self.tr("pers.display.add_step"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.cfg.display_steps.is_empty() {
                                                    this.cfg.display_steps =
                                                        default_display_steps();
                                                } else {
                                                    let last = this
                                                        .cfg
                                                        .display_steps
                                                        .iter()
                                                        .max_by_key(|s| (s.hour, s.minute))
                                                        .cloned()
                                                        .unwrap_or_default();
                                                    let mut next = last;
                                                    step_time_wrap(&mut next, 120);
                                                    this.cfg.display_steps.push(next);
                                                }
                                                this.persist_and_sync();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::SM))
                                    .pt(px(spacing::MD))
                                    .border_t_1()
                                    .border_color(rgb(pal.border))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(spacing::LG))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(spacing::XXS))
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(rgb(pal.text))
                                                            .child(
                                                                self.tr("pers.display.smooth_title"),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(
                                                                self.tr("pers.display.smooth_desc"),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                Switch::new("sw-display-smooth")
                                                    .checked(self.cfg.display_smooth_transition)
                                                    .on_click(cx.listener(
                                                        |this, v: &bool, _, cx| {
                                                            this.cfg.display_smooth_transition = *v;
                                                            this.persist_and_sync();
                                                            cx.notify();
                                                        },
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_start()
                                            .gap(px(spacing::MD))
                                            .p(px(spacing::MD))
                                            .rounded_md()
                                            .bg(rgba(0xF59E_0B18))
                                            .border_1()
                                            .border_color(rgb(pal.warn))
                                            .child(
                                                Icon::new(IconName::TriangleAlert)
                                                    .size(px(sizes::ICON_BASE))
                                                    .text_color(rgb(pal.warn))
                                                    .flex_shrink_0(),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text))
                                                    .child(self.tr("pers.display.smooth_warning")),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .pt(px(spacing::XS))
                            .child(
                                Button::new("display-adv-done")
                                    .small()
                                    .primary()
                                    .label(self.tr("pers.display.done"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_display_advanced_modal = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }
}
