use crate::app::OcasumApp;
use crate::chrome::eclipse_logo_mark;
use crate::palettes::UiPalette;
use crate::tokens::{sizes, spacing};
use gpui::{Context, ObjectFit, div, img, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName;
use ocasum_core::config::{truncate_path_left, truncate_text_end};

impl OcasumApp {
    pub(crate) fn render_welcome_modal(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_config = self.adm.detection.config_file.is_some();
        let adm_icon = self
            .adm
            .detection
            .icon_preview_bmp
            .as_ref()
            .filter(|p| p.exists())
            .cloned();
        let source_path = self
            .adm
            .detection
            .config_file
            .as_ref()
            .map(|p| truncate_path_left(&p.to_string_lossy(), 54))
            .unwrap_or_else(|| self.tr("welcome.source_none"));
        let preview_counts = self.adm.preview.as_ref().map(|sum| {
            rust_i18n::t!(
                "set.import_adm.preview_counts",
                hotkeys = sum.hotkey_count,
                scripts = sum.script_count
            )
            .into_owned()
        });
        let primary_label = if has_config {
            self.tr("welcome.import_and_start")
        } else {
            self.tr("welcome.get_started")
        };

        div()
            .id("welcome-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(spacing::XXXL))
            .bg(gpui::rgba(0x000000BA))
            .child(
                div()
                    .id("welcome-dialog")
                    .w(px(580.0))
                    .max_w_full()
                    .p(px(28.0))
                    .rounded_xl()
                    .bg(rgb(pal.card_bg))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XXL))
                    .on_click(|_, _, _| {})
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(spacing::LG))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(spacing::XL))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(62.0))
                                            .rounded_xl()
                                            .bg(rgb(pal.surface_alt))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .when_some(adm_icon, |d, p| {
                                                d.child(
                                                    img(p)
                                                        .size(px(40.0))
                                                        .object_fit(ObjectFit::Contain),
                                                )
                                            })
                                            .when(
                                                self.adm
                                                    .detection
                                                    .icon_preview_bmp
                                                    .as_ref()
                                                    .is_none_or(|p| !p.exists()),
                                                |d| {
                                                    d.child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(spacing::XXS))
                                                            .child(
                                                                Icon::new(IconName::Sun)
                                                                    .size(px(18.0))
                                                                    .text_color(rgb(pal.warn)),
                                                            )
                                                            .child(
                                                                Icon::new(IconName::Moon)
                                                                    .size(px(18.0))
                                                                    .text_color(rgb(pal.muted)),
                                                            ),
                                                    )
                                                },
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(32.0))
                                            .rounded_full()
                                            .bg(rgb(pal.surface_alt))
                                            .border_1()
                                            .border_color(rgb(pal.accent))
                                            .child(
                                                Icon::new(IconName::Plus)
                                                    .size(px(sizes::ICON_BASE))
                                                    .text_color(rgb(pal.accent)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(62.0))
                                            .rounded_xl()
                                            .bg(rgb(pal.chrome_bg))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .child(eclipse_logo_mark(36.0)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(spacing::XS))
                                    .child(
                                        div()
                                            .text_xl()
                                            .text_color(rgb(pal.text))
                                            .child(self.tr("welcome.title")),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(pal.accent))
                                            .child(self.tr("welcome.import_question")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .text_center()
                                            .child(if has_config {
                                                self.tr("welcome.subtitle_found")
                                            } else {
                                                self.tr("welcome.subtitle_missing")
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::MD))
                            .p(px(spacing::XL))
                            .rounded_lg()
                            .bg(rgb(pal.surface_alt))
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
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_xs()
                                            .text_color(rgb(if has_config {
                                                pal.ok
                                            } else {
                                                pal.muted
                                            }))
                                            .child(if has_config {
                                                format!(
                                                    "{}: {}",
                                                    self.tr("welcome.source_detected"),
                                                    source_path
                                                )
                                            } else {
                                                source_path
                                            }),
                                    )
                                    .when_some(preview_counts, |d, lbl| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(pal.text))
                                                .child(lbl),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(spacing::SM))
                                    .child(
                                        Button::new("wel-adm-redetect")
                                            .xsmall()
                                            .icon(Icon::new(IconName::RefreshCw))
                                            .label(self.tr("set.import_adm.redetect"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_adm_detection_async(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("wel-adm-file")
                                            .xsmall()
                                            .icon(Icon::new(IconName::FileCode))
                                            .label(self.tr("welcome.browse_file"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pick_adm_config_file(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("wel-adm-folder")
                                            .xsmall()
                                            .icon(Icon::new(IconName::FolderOpen))
                                            .label(self.tr("welcome.browse_folder"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pick_adm_folder(cx);
                                            })),
                                    ),
                            ),
                    )
                    .when(has_config, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(spacing::SM))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(spacing::MD))
                                        .child(
                                            Checkbox::new("wel-cat-sched")
                                                .label(self.tr("welcome.cat.schedule"))
                                                .checked(self.adm.selection.schedule_and_location)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.schedule_and_location = *v;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Checkbox::new("wel-cat-areas")
                                                .label(self.tr("welcome.cat.areas"))
                                                .checked(self.adm.selection.system_areas)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.system_areas = *v;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Checkbox::new("wel-cat-wp")
                                                .label(self.tr("welcome.cat.wallpapers"))
                                                .checked(self.adm.selection.wallpapers_and_cursors)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.wallpapers_and_cursors = *v;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Checkbox::new("wel-cat-accent")
                                                .label(self.tr("welcome.cat.accent"))
                                                .checked(self.adm.selection.accent_colors)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.accent_colors = *v;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Checkbox::new("wel-cat-cond")
                                                .label(self.tr("welcome.cat.conditions"))
                                                .checked(self.adm.selection.conditions)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.conditions = *v;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Checkbox::new("wel-cat-hk")
                                                .label(self.tr("welcome.cat.hotkeys"))
                                                .checked(self.adm.selection.hotkeys)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.hotkeys = *v;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Checkbox::new("wel-cat-scr")
                                                .label(self.tr("welcome.cat.scripts"))
                                                .checked(self.adm.selection.scripts)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.scripts = *v;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .pt(px(spacing::XS))
                                        .border_t_1()
                                        .border_color(rgb(pal.border))
                                        .child(
                                            Checkbox::new("wel-cat-disable-adm")
                                                .label(self.tr("welcome.cat.disable_adm"))
                                                .checked(self.adm.selection.disable_adm_autostart)
                                                .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                    this.adm.selection.disable_adm_autostart = *v;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                    })
                    .when_some(self.adm.notice.clone(), |d, notice| {
                        let tone = if self.adm.notice_is_error {
                            pal.danger
                        } else {
                            pal.ok
                        };
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(tone))
                                .child(truncate_text_end(&notice, 96)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt(px(spacing::SM))
                            .child(
                                Button::new("btn-welcome-skip")
                                    .small()
                                    .label(self.tr("welcome.skip"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.finish_welcome_without_import();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-welcome-start")
                                    .small()
                                    .primary()
                                    .label(primary_label)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if has_config {
                                            this.apply_adm_import(true, window, cx);
                                        } else {
                                            this.finish_welcome_without_import();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    ),
            )
    }
}
