use crate::app::{EditField, OcasumApp};
use crate::ipc;
use crate::numeric_input::DurationUnit;
use crate::palettes::UiPalette;
use crate::tokens::{radii, sizes, spacing};
use gpui::{Context, SharedString, div, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName;
use ocasum_core::config::{
    CustomScript, SwitchSource, ThemeMode, truncate_path_left, truncate_text_end,
};

impl OcasumApp {
    pub(crate) fn render_scripts(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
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
                                                .label({
                                                    let u = self
                                                        .script_timeout_units
                                                        .get(&i)
                                                        .copied()
                                                        .unwrap_or(DurationUnit::Seconds);
                                                    format!(
                                                        "-{}{}",
                                                        u.step_amount(),
                                                        self.tr(u.suffix_key())
                                                    )
                                                })
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let u = this
                                                        .script_timeout_units
                                                        .get(&i)
                                                        .copied()
                                                        .unwrap_or(DurationUnit::Seconds);
                                                    let step_secs = match u {
                                                        DurationUnit::Seconds => 5u32,
                                                        DurationUnit::Minutes => 60u32,
                                                    };
                                                    if let Some(item) = this.cfg.scripts.get_mut(i) {
                                                        item.timeout_secs = item
                                                            .timeout_secs
                                                            .saturating_sub(step_secs)
                                                            .max(1);
                                                        let v = u
                                                            .display_value(item.timeout_secs)
                                                            .to_string();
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
                                        .child({
                                            let u = self
                                                .script_timeout_units
                                                .get(&i)
                                                .copied()
                                                .unwrap_or(DurationUnit::Seconds);
                                            let suffix = self.tr(u.suffix_key());
                                            let disp = u.display_value(timeout_secs).to_string();
                                            let hover_bg = pal.surface_alt;
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(2.0))
                                                .child(self.clickable_numeric(
                                                    ("edit-script-to", i),
                                                    EditField::ScriptTimeout(i),
                                                    disp,
                                                    &input_ent,
                                                    sizes::INPUT_NUM_W,
                                                    cx,
                                                ))
                                                .child(
                                                    div()
                                                        .id(("script-to-unit", i))
                                                        .px(px(3.0))
                                                        .py(px(1.0))
                                                        .rounded(px(radii::SM))
                                                        .text_xs()
                                                        .text_color(rgb(pal.muted))
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(rgb(hover_bg)))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                let cur = this
                                                                    .script_timeout_units
                                                                    .get(&i)
                                                                    .copied()
                                                                    .unwrap_or(
                                                                        DurationUnit::Seconds,
                                                                    );
                                                                let next = cur.toggle();
                                                                this.script_timeout_units
                                                                    .insert(i, next);
                                                                if let Some(item) =
                                                                    this.cfg.scripts.get(i)
                                                                    && let Some(ent) = this
                                                                        .inputs
                                                                        .script_timeouts
                                                                        .get(i)
                                                                {
                                                                    let v = next
                                                                        .display_value(
                                                                            item.timeout_secs,
                                                                        )
                                                                        .to_string();
                                                                    ent.update(cx, |st, cx| {
                                                                        st.set_value(v, window, cx)
                                                                    });
                                                                }
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(suffix),
                                                )
                                        })
                                        .child(
                                            Button::new(("script-to-p", i))
                                                .xsmall()
                                                .label({
                                                    let u = self
                                                        .script_timeout_units
                                                        .get(&i)
                                                        .copied()
                                                        .unwrap_or(DurationUnit::Seconds);
                                                    format!(
                                                        "+{}{}",
                                                        u.step_amount(),
                                                        self.tr(u.suffix_key())
                                                    )
                                                })
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let u = this
                                                        .script_timeout_units
                                                        .get(&i)
                                                        .copied()
                                                        .unwrap_or(DurationUnit::Seconds);
                                                    let step_secs = match u {
                                                        DurationUnit::Seconds => 5u32,
                                                        DurationUnit::Minutes => 60u32,
                                                    };
                                                    if let Some(item) = this.cfg.scripts.get_mut(i) {
                                                        item.timeout_secs = (item
                                                            .timeout_secs
                                                            .saturating_add(step_secs))
                                                        .min(600);
                                                        let v = u
                                                            .display_value(item.timeout_secs)
                                                            .to_string();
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
}
