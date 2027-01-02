use crate::app::OcasumApp;
use crate::palettes::UiPalette;
use crate::tokens::spacing;
use gpui::{Context, ObjectFit, div, img, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Sizable as _};
use gpui_kit_assets::IconName;
use ocasum_core::config::{truncate_path_left, truncate_text_end};
use std::path::PathBuf;

impl OcasumApp {
    fn render_adm_icon_box(&self, pal: &UiPalette) -> impl IntoElement {
        let adm_icon = self
            .adm
            .detection
            .icon_preview_bmp
            .as_ref()
            .filter(|p| p.exists())
            .cloned();
        let has_icon = adm_icon.is_some();

        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(48.0))
            .flex_shrink_0()
            .rounded_lg()
            .bg(rgb(pal.surface_alt))
            .border_1()
            .border_color(rgb(pal.border))
            .when_some(adm_icon, |d, p| {
                d.child(img(p).size(px(30.0)).object_fit(ObjectFit::Contain))
            })
            .when(!has_icon, |d| {
                d.child(
                    Icon::new(IconName::Contrast)
                        .size(px(24.0))
                        .text_color(rgb(pal.muted)),
                )
            })
    }

    fn render_adm_import_dialog(
        &self,
        is_welcome: bool,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_config = self.adm.detection.config_file.is_some();
        let file_short = self
            .adm
            .detection
            .config_file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let source_trigger = if has_config {
            truncate_text_end(
                &rust_i18n::t!("set.import_adm.source_detected_short", file = file_short),
                28,
            )
        } else {
            self.tr("set.import_adm.source_none_short")
        };

        let mut source_opts: Vec<(String, bool, Option<PathBuf>)> = Vec::new();
        if let Some(cfg_file) = self.adm.detection.config_file.as_ref() {
            source_opts.push((
                truncate_path_left(&cfg_file.to_string_lossy(), 36),
                true,
                None,
            ));
        }
        let detected_count = source_opts.len();
        source_opts.push((self.tr("welcome.browse_file"), false, None));
        source_opts.push((self.tr("welcome.browse_folder"), false, None));

        let title = if is_welcome {
            self.tr("welcome.title")
        } else {
            self.tr("set.import_adm.title")
        };
        let subtitle = if is_welcome {
            self.tr("welcome.import_question")
        } else {
            self.tr("set.import_adm.desc")
        };
        let show_secondary_btn = has_config || !is_welcome;
        let secondary_label = if is_welcome {
            self.tr("welcome.start_clean")
        } else {
            self.tr("common.cancel")
        };
        let primary_label = if is_welcome && !has_config {
            self.tr("welcome.just_start")
        } else {
            self.tr("set.import_adm.import_confirm")
        };
        let id_pfx = if is_welcome { "wel" } else { "imp" };

        let backdrop_id = if is_welcome {
            "welcome-backdrop"
        } else {
            "adm-import-backdrop"
        };
        let dialog_id = if is_welcome {
            "welcome-dialog"
        } else {
            "adm-import-dialog"
        };

        div()
            .id(backdrop_id)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(spacing::XXXL))
            .bg(gpui::rgba(0x000000A8))
            .when(!is_welcome, |d| {
                d.on_click(cx.listener(|this, _, _, cx| {
                    this.show_adm_import_modal = false;
                    cx.notify();
                }))
            })
            .child(
                div()
                    .id(dialog_id)
                    .w(px(540.0))
                    .max_w_full()
                    .p(px(24.0))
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
                            .gap(px(spacing::MD))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(spacing::XXS))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_lg()
                                            .text_center()
                                            .text_color(rgb(pal.text))
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_center()
                                            .text_color(rgb(pal.muted))
                                            .child(subtitle),
                                    ),
                            )
                            .child(self.render_adm_icon_box(pal)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::MD))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text))
                                    .child(self.tr("set.import_adm.what_to_import")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(spacing::MD))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 1usize),
                                        self.adm.selection.schedule_and_location,
                                        false,
                                        Some(self.tr("welcome.cat.schedule")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.schedule_and_location = v;
                                        },
                                    ))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 2usize),
                                        self.adm.selection.system_areas,
                                        false,
                                        Some(self.tr("welcome.cat.areas")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.system_areas = v;
                                        },
                                    ))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 3usize),
                                        self.adm.selection.wallpapers_and_cursors,
                                        false,
                                        Some(self.tr("welcome.cat.wallpapers")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.wallpapers_and_cursors = v;
                                        },
                                    ))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 4usize),
                                        self.adm.selection.accent_colors,
                                        false,
                                        Some(self.tr("welcome.cat.accent")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.accent_colors = v;
                                        },
                                    ))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 5usize),
                                        self.adm.selection.conditions,
                                        false,
                                        Some(self.tr("welcome.cat.conditions")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.conditions = v;
                                        },
                                    ))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 6usize),
                                        self.adm.selection.hotkeys,
                                        false,
                                        Some(self.tr("welcome.cat.hotkeys")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.hotkeys = v;
                                        },
                                    ))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 7usize),
                                        self.adm.selection.scripts,
                                        false,
                                        Some(self.tr("welcome.cat.scripts")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.scripts = v;
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .pt(px(spacing::XS))
                                    .border_t_1()
                                    .border_color(rgb(pal.border))
                                    .child(Self::neutral_checkbox(
                                        (id_pfx, 8usize),
                                        self.adm.selection.disable_adm_autostart,
                                        false,
                                        Some(self.tr("welcome.cat.disable_adm")),
                                        pal,
                                        cx,
                                        |this, v, _, _| {
                                            this.adm.selection.disable_adm_autostart = v;
                                        },
                                    )),
                            ),
                    )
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
                            .gap(px(spacing::MD))
                            .pt(px(spacing::SM))
                            .child(Self::dropdown_select(
                                (id_pfx, 90usize),
                                source_trigger,
                                source_opts,
                                220.0,
                                pal,
                                cx,
                                move |this, idx, cx| {
                                    if idx == detected_count {
                                        this.pick_adm_config_file(cx);
                                    } else if idx == detected_count + 1 {
                                        this.pick_adm_folder(cx);
                                    }
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing::SM))
                                    .flex_shrink_0()
                                    .when(show_secondary_btn, |d| {
                                        d.child(
                                            Button::new((id_pfx, 91usize))
                                                .small()
                                                .label(secondary_label)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if is_welcome {
                                                        this.finish_welcome_without_import();
                                                    } else {
                                                        this.show_adm_import_modal = false;
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new((id_pfx, 92usize))
                                            .small()
                                            .primary()
                                            .disabled(!is_welcome && !has_config)
                                            .label(primary_label)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if is_welcome && !has_config {
                                                    this.finish_welcome_without_import();
                                                    cx.notify();
                                                } else {
                                                    this.apply_adm_import(is_welcome, window, cx);
                                                    if !is_welcome && !this.adm.notice_is_error {
                                                        this.show_adm_import_modal = false;
                                                        cx.notify();
                                                    }
                                                }
                                            })),
                                    ),
                            ),
                    ),
            )
    }

    pub(crate) fn render_welcome_modal(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_adm_import_dialog(true, pal, cx)
    }

    pub(crate) fn render_adm_import_modal(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_adm_import_dialog(false, pal, cx)
    }
}
