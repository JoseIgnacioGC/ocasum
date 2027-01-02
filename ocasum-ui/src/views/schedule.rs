use crate::app::{EditField, OcasumApp};
use crate::numeric_input::{Meridiem, TimeClockMode, format_hour_for_input};
use crate::palettes::UiPalette;
use crate::tokens::{layout, radii, sizes, spacing};
use gpui::{Context, div, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::button::Button;
use gpui_component::switch::Switch;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName;
use ocasum_core::config::ScheduleMode;

impl OcasumApp {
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
                            let hh = format_hour_for_input(
                                this.cfg.light_hour,
                                TimeClockMode::from_bool(this.use_24h_time),
                            );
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
                            let hh = format_hour_for_input(
                                this.cfg.dark_hour,
                                TimeClockMode::from_bool(this.use_24h_time),
                            );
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
                        format_hour_for_input(hour, TimeClockMode::from_bool(self.use_24h_time)),
                        h_in,
                        sizes::INPUT_TIME_W,
                        cx,
                    ))
                    .child(div().text_sm().text_color(rgb(pal.muted)).child(":"))
                    .child(self.clickable_numeric(
                        id_m,
                        m_field,
                        format!("{minute:02}"),
                        m_in,
                        sizes::INPUT_TIME_W,
                        cx,
                    ))
                    .when(!self.use_24h_time, |d| {
                        let mer = Meridiem::from_24h(hour).1;
                        let toggle_id = if light {
                            "ampm-light-toggle"
                        } else {
                            "ampm-dark-toggle"
                        };
                        let hover_bg = pal.surface_alt;
                        d.child(
                            div()
                                .id(toggle_id)
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .px(px(3.0))
                                .py(px(1.0))
                                .rounded(px(radii::SM))
                                .cursor_pointer()
                                .hover(move |s| s.bg(rgb(hover_bg)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let mode = TimeClockMode::from_bool(this.use_24h_time);
                                    if light {
                                        this.cfg.light_hour =
                                            Meridiem::flip_hour_24(this.cfg.light_hour);
                                        let hh =
                                            format_hour_for_input(this.cfg.light_hour, mode);
                                        this.inputs
                                            .light_hour
                                            .update(cx, |s, cx| s.set_value(hh, window, cx));
                                    } else {
                                        this.cfg.dark_hour =
                                            Meridiem::flip_hour_24(this.cfg.dark_hour);
                                        let hh =
                                            format_hour_for_input(this.cfg.dark_hour, mode);
                                        this.inputs
                                            .dark_hour
                                            .update(cx, |s, cx| s.set_value(hh, window, cx));
                                    }
                                    this.persist_and_sync();
                                    cx.notify();
                                }))
                                .child(mer.label()),
                        )
                    }),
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
                            let hh = format_hour_for_input(
                                this.cfg.light_hour,
                                TimeClockMode::from_bool(this.use_24h_time),
                            );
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
                            let hh = format_hour_for_input(
                                this.cfg.dark_hour,
                                TimeClockMode::from_bool(this.use_24h_time),
                            );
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

    pub(crate) fn render_schedule(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
        let show_coords = self.cfg.schedule_mode == ScheduleMode::Coordinates;
        let show_als = self.cfg.schedule_mode == ScheduleMode::AmbientSensor;
        let als_supported = self.daemon_status.als_supported;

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
                    .children(ScheduleMode::ALL.into_iter().enumerate().filter_map(|(i, m)| {
                        let active = self.cfg.schedule_mode == m;
                        let is_als = m == ScheduleMode::AmbientSensor;
                        let unavailable = is_als && !als_supported;
                        if unavailable && !cfg!(debug_assertions) && !active {
                            return None;
                        }
                        let disabled = unavailable;
                        Some(div()
                            .id(("sched-mode", i))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::LG))
                            .px(px(spacing::LG))
                            .py(px(7.0))
                            .rounded_md()
                            .when(disabled, |d| d.opacity(layout::DIMMED_OPACITY))
                            .when(!disabled, |d| d.cursor_pointer())
                            .bg(rgb(if active {
                                pal.surface_alt
                            } else {
                                pal.card_bg
                            }))
                            .when(!disabled, |d| {
                                d.on_click(cx.listener(move |this, _, _, cx| {
                                    this.cfg.schedule_mode = m;
                                    this.persist_and_sync();
                                    cx.notify();
                                }))
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::LG))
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
                                    ),
                            )
                            .when(disabled, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .child(self.tr("sched.als.unavailable")),
                                )
                            }))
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
}
