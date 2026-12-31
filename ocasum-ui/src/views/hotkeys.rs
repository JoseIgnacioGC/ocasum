use crate::app::{HotkeyAction, OcasumApp, RecordingTarget};
use crate::palettes::UiPalette;
use crate::tokens::{sizes, spacing};
use gpui::{Context, SharedString, div, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use ocasum_core::config::{
    HotkeyBinding, hotkey_binding_label, modifiers_preview_label, truncate_text_end,
};
use std::collections::BTreeMap;

impl OcasumApp {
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
                            .child(truncate_text_end(&label, 38)),
                    ),
            )
            .child(right_items)
    }

    fn compute_internal_conflicts(&self) -> Vec<String> {
        let mut by_key: BTreeMap<(u32, u32), Vec<(HotkeyBinding, String)>> = BTreeMap::new();
        for action in HotkeyAction::ALL {
            let action_label = self.tr(action.i18n_key());
            for binding in self.hotkeys(action) {
                if binding.vk == 0 {
                    continue;
                }
                by_key
                    .entry((binding.modifiers, binding.vk))
                    .or_default()
                    .push((*binding, action_label.clone()));
            }
        }
        let mut out = Vec::new();
        for entries in by_key.into_values() {
            if entries.len() > 1 {
                let key_lbl = hotkey_binding_label(entries[0].0);
                let names: Vec<String> = entries.into_iter().map(|(_, n)| n).collect();
                out.push(format!("{key_lbl} — {}", names.join(", ")));
            }
        }
        out
    }

    pub(crate) fn render_hotkeys(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = if self.recording_target.is_some() {
            self.tr("hk.hint.recording")
        } else {
            self.tr("hk.hint.idle")
        };
        let internal_conflicts = self.compute_internal_conflicts();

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
                    pal.danger,
                    format!(
                        "{} ({})",
                        self.tr("hk.conflict.external_title"),
                        self.daemon_status.hotkey_conflicts.len()
                    ),
                    &self.daemon_status.hotkey_conflicts,
                ))
            })
            .when(!internal_conflicts.is_empty(), |d| {
                d.child(self.render_banner(
                    pal,
                    pal.warn,
                    format!(
                        "{} ({})",
                        self.tr("hk.conflict.internal_title"),
                        internal_conflicts.len()
                    ),
                    &internal_conflicts,
                ))
            })
            .child(list)
            .child(div().text_xs().text_color(rgb(pal.muted)).child(hint))
    }
}
