use crate::app::{EditField, OcasumApp};
use crate::numeric_input::DurationUnit;
use crate::palettes::UiPalette;
use crate::tokens::{layout, radii, sizes, spacing};
use gpui::{Context, div, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Sizable as _};
use gpui_kit_assets::IconName;
use ocasum_core::config::{PROCESS_PRESETS, truncate_text_end};

impl OcasumApp {
    pub(crate) fn render_conditions(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                Self::neutral_checkbox(
                    "chk-games",
                    self.cfg.skip_on_games,
                    false,
                    None,
                    pal,
                    cx,
                    |this, v, _, _| {
                        this.cfg.skip_on_games = v;
                        this.persist_and_sync();
                    },
                ),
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
                            .child(Self::neutral_checkbox(
                                "chk-gpu-gaming",
                                self.cfg.gpu_gaming_enabled,
                                false,
                                None,
                                pal,
                                cx,
                                |this, v, _, _| {
                                    this.cfg.gpu_gaming_enabled = v;
                                    this.persist_and_sync();
                                },
                            )),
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
                Self::neutral_checkbox(
                    "chk-procs",
                    self.cfg.skip_on_processes,
                    false,
                    None,
                    pal,
                    cx,
                    |this, v, _, _| {
                        this.cfg.skip_on_processes = v;
                        this.persist_and_sync();
                    },
                ),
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
                Self::neutral_checkbox(
                    "chk-rdp",
                    self.cfg.pause_on_rdp,
                    false,
                    None,
                    pal,
                    cx,
                    |this, v, _, _| {
                        this.cfg.pause_on_rdp = v;
                        this.persist_and_sync();
                    },
                ),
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
                    .child(Self::neutral_checkbox(
                        "chk-idle",
                        self.cfg.require_idle,
                        false,
                        None,
                        pal,
                        cx,
                        |this, v, _, _| {
                            this.cfg.require_idle = v;
                            this.persist_and_sync();
                        },
                    )),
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
                    .child(Self::neutral_checkbox(
                        "chk-notify",
                        self.cfg.notify_before_switch,
                        false,
                        None,
                        pal,
                        cx,
                        |this, v, _, _| {
                            this.cfg.notify_before_switch = v;
                            this.persist_and_sync();
                        },
                    )),
            ))
            .child(self.setting_card(
                pal,
                IconName::Zap,
                self.tr("cond.saver.title"),
                self.tr("cond.saver.desc"),
                Self::neutral_checkbox(
                    "chk-saver",
                    self.cfg.dark_on_energy_saver,
                    false,
                    None,
                    pal,
                    cx,
                    |this, v, _, _| {
                        this.cfg.dark_on_energy_saver = v;
                        this.persist_and_sync();
                    },
                ),
            ))
            .when(self.daemon_status.has_battery || cfg!(debug_assertions), |d| {
                d.child(
                    div()
                        .pt(px(spacing::MD))
                        .text_xs()
                        .text_color(rgb(pal.muted))
                        .child(self.tr("cond.section.battery")),
                )
                .child({
                    let has_battery = self.daemon_status.has_battery;
                    let desc = if has_battery {
                        self.tr("cond.battery.desc")
                    } else {
                        self.tr("cond.battery.unavailable")
                    };
                    div()
                        .w_full()
                        .when(!has_battery, |d| d.opacity(layout::DIMMED_OPACITY))
                        .child(self.setting_card(
                            pal,
                            IconName::Battery,
                            self.tr("cond.battery.title"),
                            desc,
                            Self::neutral_checkbox(
                                "chk-battery",
                                self.cfg.dark_on_battery,
                                !has_battery,
                                None,
                                pal,
                                cx,
                                |this, v, _, _| {
                                    this.cfg.dark_on_battery = v;
                                    this.persist_and_sync();
                                },
                            ),
                        ))
                })
                .child({
                    let has_battery = self.daemon_status.has_battery;
                    let unit = self.ac_delay_unit;
                    let step = unit.step_amount();
                    let suffix = self.tr(unit.suffix_key());
                    let minus_lbl = format!("-{step}{suffix}");
                    let plus_lbl = format!("+{step}{suffix}");
                    let disp_val = unit.display_value(self.cfg.ac_resume_delay_secs);
                    let step_secs = match unit {
                        DurationUnit::Seconds => 5u32,
                        DurationUnit::Minutes => 60u32,
                    };
                    let hover_bg = pal.surface_alt;
                    div()
                        .w_full()
                        .when(!has_battery, |d| d.opacity(layout::DIMMED_OPACITY))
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
                                        .label(minus_lbl)
                                        .disabled(!has_battery)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.ac_resume_delay_secs =
                                                this.cfg.ac_resume_delay_secs.saturating_sub(step_secs);
                                            let v = this
                                                .ac_delay_unit
                                                .display_value(this.cfg.ac_resume_delay_secs)
                                                .to_string();
                                            this.inputs
                                                .ac_resume_delay_secs
                                                .update(cx, |s, cx| s.set_value(v, window, cx));
                                            this.persist_and_sync();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(2.0))
                                        .child(self.clickable_numeric(
                                            "edit-ac-delay",
                                            EditField::AcResumeDelay,
                                            disp_val.to_string(),
                                            &self.inputs.ac_resume_delay_secs,
                                            sizes::INPUT_NUM_W,
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .id("ac-delay-unit-toggle")
                                                .px(px(3.0))
                                                .py(px(1.0))
                                                .rounded(px(radii::SM))
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(rgb(hover_bg)))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let next = this.ac_delay_unit.toggle();
                                                    this.ac_delay_unit = next;
                                                    let v = next
                                                        .display_value(this.cfg.ac_resume_delay_secs)
                                                        .to_string();
                                                    this.inputs
                                                        .ac_resume_delay_secs
                                                        .update(cx, |s, cx| {
                                                            s.set_value(v, window, cx)
                                                        });
                                                    cx.notify();
                                                }))
                                                .child(suffix),
                                        ),
                                )
                                .child(
                                    Button::new("ac-delay-p")
                                        .xsmall()
                                        .label(plus_lbl)
                                        .disabled(!has_battery)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.cfg.ac_resume_delay_secs = (this
                                                .cfg
                                                .ac_resume_delay_secs
                                                .saturating_add(step_secs))
                                            .min(300);
                                            let v = this
                                                .ac_delay_unit
                                                .display_value(this.cfg.ac_resume_delay_secs)
                                                .to_string();
                                            this.inputs
                                                .ac_resume_delay_secs
                                                .update(cx, |s, cx| s.set_value(v, window, cx));
                                            this.persist_and_sync();
                                            cx.notify();
                                        })),
                                ),
                        ))
                })
            })
    }
}
