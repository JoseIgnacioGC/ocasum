use crate::app::{EditField, OcasumApp};
use crate::numeric_input::{Meridiem, TimeClockMode, format_hour_for_input};
use crate::palettes::UiPalette;
use crate::tokens::{layout, radii, sizes, spacing};
use gpui::{
    Context, Focusable, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, canvas, div, img,
    prelude::*, px, rgb, rgba,
};
use gpui_component::Icon;
use gpui_component::{Disableable as _, Sizable as _};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::Input;
use gpui_component::slider::Slider;
use gpui_component::switch::Switch;
use gpui_component::tooltip::Tooltip;
use gpui_kit_assets::IconName;
use ocasum_core::config::{
    DisplayStep, ThemeMode, WallpaperMode, default_display_steps, hex_to_u32,
    kelvin_to_preview_rgb, relative_night_light_overlay_rgba, resolve_display_target,
};
use std::path::PathBuf;

fn step_time_wrap(step: &mut DisplayStep, delta_min: i32) {
    let total = (step.hour as i32) * 60 + (step.minute as i32) + delta_min;
    let wrapped = total.rem_euclid(1440);
    step.hour = (wrapped / 60) as u8;
    step.minute = (wrapped % 60) as u8;
}

impl OcasumApp {
    fn render_selected_pin_preview(&self, step: &DisplayStep, pal: &UiPalette) -> impl IntoElement {
        let slot = if step.night_light_on {
            &self.cfg.dark_wallpaper_slot
        } else {
            &self.cfg.light_wallpaper_slot
        };
        let br_supported = self.daemon_status.brightness_supported;
        let br_active = br_supported && step.brightness_on;
        let kelvin = step.kelvin.clamp(1200, 6500);
        let nl_on = step.night_light_on;
        let brightness = step.brightness.min(100);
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
        let nl_swatch = if nl_on {
            kelvin_to_preview_rgb(kelvin)
        } else {
            pal.border
        };
        let temp_badge = if nl_on {
            format!("{kelvin}K")
        } else {
            self.tr("pers.display.nl_off")
        };
        let br_badge = if step.brightness_on {
            format!("{brightness}%")
        } else {
            self.tr("pers.display.nl_off")
        };
        let path_exists = !slot.path.is_empty() && PathBuf::from(&slot.path).exists();
        let solid_u32 = hex_to_u32(&slot.solid_color);
        let is_picture = slot.mode == WallpaperMode::Picture;
        let is_spotlight = slot.mode == WallpaperMode::Spotlight;

        div().w_full().flex().justify_center().child(
            div()
                .relative()
                .w(px(360.0))
                .max_w_full()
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
                                            .text_color(rgb(if step.brightness_on {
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
    }

    fn minutes_from_track_x(&self, x: gpui::Pixels) -> Option<(u8, u8)> {
        let bounds = self.timeline_bounds.get()?;
        let width = f32::from(bounds.size.width).max(1.0);
        let rel = (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0);
        let raw_mins = (rel * 1435.0).round() as i32;
        let snapped = ((raw_mins + 2) / 5) * 5;
        let clamped = snapped.clamp(0, 1435) as u32;
        Some(((clamped / 60) as u8, (clamped % 60) as u8))
    }

    fn apply_pin_drag(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(idx) = self.dragging_pin_idx else {
            return;
        };
        let Some((h, m)) = self.minutes_from_track_x(ev.position.x) else {
            return;
        };
        if let Some(step) = self.cfg.display_steps.get_mut(idx)
            && (step.hour != h || step.minute != m)
        {
            step.hour = h;
            step.minute = m;
            self.inputs
                .pin_hour
                .update(cx, |s, cx| s.set_value(format!("{h:02}"), window, cx));
            self.inputs
                .pin_minute
                .update(cx, |s, cx| s.set_value(format!("{m:02}"), window, cx));
            cx.notify();
        }
    }

    fn add_pin_at(&mut self, hour: u8, minute: u8, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let mut preview_cfg = self.cfg.clone();
        preview_cfg.display_advanced_enabled = true;
        let secs = (hour.min(23) as u32) * 3600 + (minute.min(59) as u32) * 60;
        let (nl_on, kelvin, br_on, br, _) = resolve_display_target(&preview_cfg, self.mode, secs);
        self.cfg.display_steps.push(DisplayStep {
            hour: hour.min(23),
            minute: minute.min(59),
            night_light_on: nl_on,
            kelvin,
            brightness_on: br_on,
            brightness: br,
            hdr_targets: Vec::new(),
        });
        self.selected_display_step = Some(self.cfg.display_steps.len() - 1);
        self.sync_pin_controls(window, cx);
        self.persist_and_sync();
        cx.notify();
    }

    fn delete_pin(&mut self, idx: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if idx >= self.cfg.display_steps.len() {
            return;
        }
        self.dragging_pin_idx = None;
        self.cfg.display_steps.remove(idx);
        if self.cfg.display_steps.is_empty() {
            self.selected_display_step = None;
        } else {
            self.selected_display_step = Some(
                self.selected_display_step
                    .unwrap_or(0)
                    .min(self.cfg.display_steps.len() - 1),
            );
        }
        self.sync_pin_controls(window, cx);
        self.persist_and_sync();
        cx.notify();
    }

    fn render_pin_time_digit(
        &self,
        id: &'static str,
        field: EditField,
        display_text: String,
        input: &gpui::Entity<gpui_component::input::InputState>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if self.editing_field == Some(field) {
            div()
                .w(px(36.0))
                .flex_shrink_0()
                .child(Input::new(input).xsmall())
                .into_any_element()
        } else {
            let input_c = input.clone();
            div()
                .id(id)
                .px(px(3.0))
                .py(px(1.0))
                .rounded(px(radii::SM))
                .cursor_text()
                .text_center()
                .text_sm()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.editing_field = Some(field);
                    let fh = input_c.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                }))
                .child(display_text)
                .into_any_element()
        }
    }

    fn render_pin_timeline(
        &self,
        selected_idx: Option<usize>,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut preview_cfg = self.cfg.clone();
        preview_cfg.display_advanced_enabled = true;
        let show_br = self.daemon_status.brightness_supported;

        let segments: Vec<_> = (0..48u32)
            .map(|slot| {
                let secs = slot * 1800 + 900;
                let (nl_on, kelvin, br_on, br, _) =
                    resolve_display_target(&preview_cfg, ThemeMode::Dark, secs);
                let bg_u32 = if preview_cfg.display_steps.is_empty() {
                    pal.surface_alt
                } else if nl_on {
                    kelvin_to_preview_rgb(kelvin)
                } else {
                    0xD4E4FF
                };
                let dim_alpha = if show_br && br_on && !preview_cfg.display_steps.is_empty() {
                    (((100u8.saturating_sub(br)) as f32 / 100.0) * 150.0)
                        .round()
                        .clamp(0.0, 165.0) as u32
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

        let pins: Vec<_> = self
            .cfg
            .display_steps
            .iter()
            .enumerate()
            .map(|(orig_idx, s)| {
                let frac = (((s.hour.min(23) as f32) * 60.0 + (s.minute.min(59) as f32)) / 1440.0)
                    .clamp(0.0, 1.0);
                let is_sel = selected_idx == Some(orig_idx);
                let head_bg = if is_sel {
                    pal.accent
                } else if s.night_light_on {
                    kelvin_to_preview_rgb(s.kelvin)
                } else {
                    pal.surface_alt
                };
                let head_border = if is_sel { 0xFFFFFF } else { pal.border };
                let stem_color = if is_sel { pal.accent } else { pal.text };
                let stem_h = if is_sel { 22.0 } else { 18.0 };

                div()
                    .id(("timeline-pin", orig_idx))
                    .absolute()
                    .bottom_0()
                    .left(gpui::relative(frac))
                    .ml(px(-10.0))
                    .w(px(20.0))
                    .h(px(46.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_end()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.selected_display_step = Some(orig_idx);
                            this.dragging_pin_idx = Some(orig_idx);
                            this.sync_pin_controls(window, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.delete_pin(orig_idx, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .size(px(if is_sel { 16.0 } else { 13.0 }))
                            .rounded_full()
                            .bg(rgb(head_bg))
                            .border_2()
                            .border_color(rgb(head_border)),
                    )
                    .child(
                        div()
                            .w(px(if is_sel { 3.0 } else { 2.0 }))
                            .h(px(stem_h))
                            .bg(rgb(stem_color)),
                    )
            })
            .collect();

        let bounds_slot = self.timeline_bounds.clone();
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

        let has_selected = selected_idx.is_some();

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .w_full()
            .child(
                div()
                    .id("display-pin-track")
                    .relative()
                    .w_full()
                    .h(px(48.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if ev.click_count >= 2
                                && let Some((h, m)) = this.minutes_from_track_x(ev.position.x)
                            {
                                this.add_pin_at(h, m, window, cx);
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev, window, cx| {
                        this.apply_pin_drag(ev, window, cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.dragging_pin_idx.take().is_some() {
                                this.persist_and_sync();
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.dragging_pin_idx.take().is_some() {
                                this.persist_and_sync();
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                bounds_slot.set(Some(bounds));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(px(18.0))
                            .rounded(px(radii::SM))
                            .overflow_hidden()
                            .border_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .children(segments),
                    )
                    .children(pins),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .children(axis_labels),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(spacing::SM))
                    .pt(px(spacing::XS))
                    .child(
                        Button::new("display-add-pin")
                            .xsmall()
                            .icon(Icon::new(IconName::Plus))
                            .label(self.tr("pers.display.add_pin"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.cfg.display_steps.is_empty() {
                                    this.cfg.display_steps = default_display_steps();
                                    this.selected_display_step = Some(0);
                                    this.sync_pin_controls(window, cx);
                                    this.persist_and_sync();
                                    cx.notify();
                                } else {
                                    let mut next = this
                                        .cfg
                                        .display_steps
                                        .iter()
                                        .max_by_key(|s| (s.hour, s.minute))
                                        .cloned()
                                        .unwrap_or_default();
                                    step_time_wrap(&mut next, 120);
                                    this.add_pin_at(next.hour, next.minute, window, cx);
                                }
                            })),
                    )
                    .when(has_selected, |d| {
                        d.child(
                            Button::new("display-del-pin")
                                .xsmall()
                                .ghost()
                                .icon(Icon::new(IconName::Trash))
                                .label(self.tr("pers.display.delete_pin"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(idx) = this.selected_display_step {
                                        this.delete_pin(idx, window, cx);
                                    }
                                })),
                        )
                    }),
            )
    }

    fn render_selected_pin_editor(
        &self,
        orig_idx: usize,
        step: &DisplayStep,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let br_supported = self.daemon_status.brightness_supported;
        let nl_on = step.night_light_on;
        let k_dim = if nl_on { 1.0 } else { layout::DIMMED_OPACITY };
        let mode = TimeClockMode::from_bool(self.use_24h_time);
        let hour_display = format_hour_for_input(step.hour, mode);
        let min_display = format!("{:02}", step.minute.min(59));
        let suffix = if self.use_24h_time {
            None
        } else {
            Some(Meridiem::from_24h(step.hour).1.label())
        };

        div()
            .w_full()
            .p(px(spacing::LG))
            .rounded_md()
            .bg(rgb(pal.surface_alt))
            .border_1()
            .border_color(rgb(pal.border))
            .flex()
            .items_start()
            .gap(px(spacing::XXL))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_start()
                    .gap(px(spacing::XS))
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(self.tr("pers.display.pin_time")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                Button::new("pin-t-minus")
                                    .xsmall()
                                    .label("-15m")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(s) = this.cfg.display_steps.get_mut(orig_idx) {
                                            step_time_wrap(s, -15);
                                            let hh = format_hour_for_input(
                                                s.hour,
                                                TimeClockMode::from_bool(this.use_24h_time),
                                            );
                                            let mm = format!("{:02}", s.minute);
                                            this.inputs
                                                .pin_hour
                                                .update(cx, |st, cx| st.set_value(hh, window, cx));
                                            this.inputs
                                                .pin_minute
                                                .update(cx, |st, cx| st.set_value(mm, window, cx));
                                            this.persist_and_sync();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(self.render_pin_time_digit(
                                "edit-pin-h",
                                EditField::PinHour,
                                hour_display,
                                &self.inputs.pin_hour,
                                cx,
                            ))
                            .child(div().text_sm().text_color(rgb(pal.muted)).child(":"))
                            .child(self.render_pin_time_digit(
                                "edit-pin-m",
                                EditField::PinMinute,
                                min_display,
                                &self.inputs.pin_minute,
                                cx,
                            ))
                            .when_some(suffix, |d, sfx| {
                                let hover_bg = pal.card_bg;
                                d.child(
                                    div()
                                        .id("pin-ampm-toggle")
                                        .px(px(3.0))
                                        .py(px(1.0))
                                        .rounded(px(radii::SM))
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(rgb(hover_bg)))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(s) =
                                                this.cfg.display_steps.get_mut(orig_idx)
                                            {
                                                s.hour = Meridiem::flip_hour_24(s.hour);
                                                let hh = format_hour_for_input(
                                                    s.hour,
                                                    TimeClockMode::from_bool(this.use_24h_time),
                                                );
                                                this.inputs.pin_hour.update(cx, |st, cx| {
                                                    st.set_value(hh, window, cx)
                                                });
                                                this.persist_and_sync();
                                                cx.notify();
                                            }
                                        }))
                                        .child(sfx),
                                )
                            })
                            .child(
                                div().pl(px(2.0)).child(
                                    Button::new("pin-t-plus")
                                        .xsmall()
                                        .label("+15m")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(s) = this.cfg.display_steps.get_mut(orig_idx)
                                            {
                                                step_time_wrap(s, 15);
                                                let hh = format_hour_for_input(
                                                    s.hour,
                                                    TimeClockMode::from_bool(this.use_24h_time),
                                                );
                                                let mm = format!("{:02}", s.minute);
                                                this.inputs.pin_hour.update(cx, |st, cx| {
                                                    st.set_value(hh, window, cx)
                                                });
                                                this.inputs.pin_minute.update(cx, |st, cx| {
                                                    st.set_value(mm, window, cx)
                                                });
                                                this.persist_and_sync();
                                                cx.notify();
                                            }
                                        })),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(1.0))
                    .h(px(64.0))
                    .bg(rgb(pal.border))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::MD))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::XS))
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
                                        Switch::new("sw-pin-nl")
                                            .checked(nl_on)
                                            .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                                if let Some(s) =
                                                    this.cfg.display_steps.get_mut(orig_idx)
                                                {
                                                    s.night_light_on = *v;
                                                    this.persist_and_sync();
                                                    cx.notify();
                                                }
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .opacity(k_dim)
                                    .child(
                                        Slider::new(&self.display_sliders.pin_temp)
                                            .horizontal()
                                            .disabled(!nl_on),
                                    ),
                            ),
                    )
                    .when(br_supported || cfg!(debug_assertions), |d| {
                        let effective_on = br_supported && step.brightness_on;
                        let dim = if effective_on {
                            1.0
                        } else {
                            layout::DIMMED_OPACITY
                        };
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(spacing::XS))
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
                                                            .child(self.tr(
                                                                "pers.display.brightness_unavailable",
                                                            )),
                                                    )
                                                }),
                                        )
                                        .child(
                                            Switch::new("sw-pin-br")
                                                .checked(effective_on)
                                                .disabled(!br_supported)
                                                .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                                    if let Some(s) =
                                                        this.cfg.display_steps.get_mut(orig_idx)
                                                    {
                                                        s.brightness_on = *v;
                                                        this.persist_and_sync();
                                                        cx.notify();
                                                    }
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
                                            Slider::new(&self.display_sliders.pin_br)
                                                .horizontal()
                                                .disabled(!effective_on),
                                        ),
                                ),
                        )
                    })
                    .children(self.daemon_status.hdr_monitors.iter().enumerate().filter_map(
                        |(i, mon)| {
                            let sl = self.display_sliders.hdr_pin.get(&mon.path)?;
                            let target = step.hdr_targets.iter().find(|h| h.path == mon.path);
                            let on = target.map(|t| t.on).unwrap_or(false);
                            let nits = target.map(|t| t.nits).unwrap_or(mon.current_nits);
                            let dim = if on { 1.0 } else { layout::DIMMED_OPACITY };
                            let path = mon.path.clone();
                            let cur_nits = mon.current_nits;
                            let warn_text = self.tr("pers.display.hdr_warning");
                            Some(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XS))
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
                                                            .id(("pin-hdr-tip", i))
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
                                                Switch::new(("sw-pin-hdr", i))
                                                    .checked(on)
                                                    .on_click(cx.listener(
                                                        move |this, v: &bool, _, cx| {
                                                            if let Some(s) = this
                                                                .cfg
                                                                .display_steps
                                                                .get_mut(orig_idx)
                                                            {
                                                                let t =
                                                                    Self::ensure_pin_hdr_target_mut(
                                                                        s, &path, cur_nits,
                                                                    );
                                                                t.on = *v;
                                                                this.persist_and_sync();
                                                                cx.notify();
                                                            }
                                                        },
                                                    )),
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
                        },
                    ))
                    .when(
                        self.daemon_status.hdr_monitors.is_empty() && cfg!(debug_assertions),
                        |d| {
                            let warn_text = self.tr("pers.display.hdr_warning");
                            d.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing::XS))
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
                                                            .id("pin-hdr-tip-preview")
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
                                                            .child(self.tr(
                                                                "pers.display.hdr_unavailable",
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                Switch::new("sw-pin-hdr-preview")
                                                    .checked(false)
                                                    .disabled(true),
                                            ),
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
                    ),
            )
    }

    pub(crate) fn render_display_advanced_inline(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected_idx = self
            .selected_display_step
            .filter(|i| *i < self.cfg.display_steps.len())
            .or_else(|| (!self.cfg.display_steps.is_empty()).then_some(0));
        let selected_step = selected_idx.and_then(|i| self.cfg.display_steps.get(i));

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::LG))
            .w_full()
            .min_w_0()
            .when_some(selected_step, |d, step| {
                d.child(self.render_selected_pin_preview(step, pal))
            })
            .child(self.render_pin_timeline(selected_idx, pal, cx))
            .when_some(selected_idx.zip(selected_step), |d, (orig_idx, step)| {
                d.child(self.render_selected_pin_editor(orig_idx, step, pal, cx))
            })
            .when(selected_step.is_none(), |d| {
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
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing::XS))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(pal.text))
                                                    .child(self.tr("pers.display.smooth_title")),
                                            )
                                            .child({
                                                let warn_text =
                                                    self.tr("pers.display.smooth_warning");
                                                div()
                                                    .id("display-smooth-warn-icon")
                                                    .flex()
                                                    .items_center()
                                                    .cursor_pointer()
                                                    .tooltip(move |window, cx| {
                                                        Tooltip::new(warn_text.clone())
                                                            .build(window, cx)
                                                    })
                                                    .child(
                                                        Icon::new(IconName::TriangleAlert)
                                                            .size(px(sizes::ICON_SM))
                                                            .text_color(rgb(pal.warn)),
                                                    )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(self.tr("pers.display.smooth_desc")),
                                    ),
                            )
                            .child(
                                Switch::new("sw-display-smooth")
                                    .checked(self.cfg.display_smooth_transition)
                                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                                        this.cfg.display_smooth_transition = *v;
                                        this.persist_and_sync();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }
}
