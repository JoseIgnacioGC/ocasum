use crate::app::{LANGUAGES, OcasumApp, language_display_label, resolve_locale};
use crate::ipc;
use crate::palettes::UiPalette;
use crate::tokens::{sizes, spacing};
use gpui::{Context, div, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName;
use ocasum_core::config::{
    Config, export_anonymized_diagnostics, logs_dir, truncate_text_end,
};
use ocasum_core::win32::sync_daemon_autostart;
use std::path::PathBuf;

impl OcasumApp {
    pub(crate) fn render_settings(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang_opts: Vec<(String, bool, Option<PathBuf>)> = LANGUAGES
            .iter()
            .map(|(code, label)| {
                let display = if *code == "auto" {
                    self.tr(label)
                } else {
                    (*label).to_string()
                };
                (display, self.cfg.language == *code, None)
            })
            .collect();
        let diag_desc = self
            .diag_notice
            .clone()
            .unwrap_or_else(|| self.tr("set.diag.desc"));

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(self.setting_card(
                pal,
                IconName::Contrast,
                self.tr("set.import_adm.title"),
                self.tr("set.import_adm.desc"),
                Button::new("set-adm-open-modal")
                    .small()
                    .label(self.tr("set.import_adm.open_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_adm_import_modal = true;
                        this.refresh_adm_detection_async(cx);
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .pt(px(spacing::MD))
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(self.tr("set.section.general")),
            )
            .child(self.setting_card(
                pal,
                IconName::Languages,
                self.tr("set.lang.title"),
                self.tr("set.lang.desc"),
                Self::dropdown_select(
                    "dd-language",
                    language_display_label(&self.cfg.language),
                    lang_opts,
                    170.0,
                    pal,
                    cx,
                    |this, idx, _| {
                        let code = LANGUAGES[idx].0.to_string();
                        this.cfg.language = code.clone();
                        rust_i18n::set_locale(resolve_locale(&code));
                        this.persist_and_sync();
                    },
                ),
            ))
            .child(self.setting_card(
                pal,
                IconName::Play,
                self.tr("set.autostart.title"),
                self.tr("set.autostart.desc"),
                Switch::new("sw-autostart")
                    .checked(self.cfg.autostart)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.autostart = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Layers,
                self.tr("set.tray.title"),
                self.tr("set.tray.desc"),
                Switch::new("sw-tray")
                    .checked(self.cfg.show_tray_icon)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.show_tray_icon = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::Terminal,
                self.tr("set.automation.title"),
                self.tr("set.automation.desc"),
                Switch::new("sw-automation-api")
                    .checked(self.cfg.automation_api)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.cfg.automation_api = *v;
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .pt(px(spacing::MD))
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(self.tr("set.section.diagnostics")),
            )
            .child(self.setting_card(
                pal,
                IconName::Bug,
                self.tr("set.log.title"),
                self.tr("set.log.desc"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::MD))
                    .child(
                        Button::new("btn-open-log")
                            .small()
                            .icon(Icon::new(IconName::FileText))
                            .label(self.tr("set.log.open"))
                            .on_click(|_, _, _| {
                                let dir = logs_dir();
                                let target = std::fs::read_dir(&dir)
                                    .ok()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|e| e.ok())
                                    .map(|e| e.path())
                                    .filter(|p| {
                                        p.file_name()
                                            .and_then(|n| n.to_str())
                                            .is_some_and(|n| n.starts_with("ocasum-daemon.log"))
                                    })
                                    .max()
                                    .unwrap_or(dir);
                                ipc::open_file_location(&target);
                            }),
                    )
                    .child(
                        Switch::new("sw-logging")
                            .checked(self.cfg.logging_enabled)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.cfg.logging_enabled = *v;
                                this.persist_and_sync();
                                cx.notify();
                            })),
                    ),
            ))
            .child(self.setting_card(
                pal,
                IconName::Download,
                self.tr("set.diag.title"),
                diag_desc,
                Button::new("btn-export-diag")
                    .small()
                    .icon(Icon::new(IconName::Download))
                    .label(self.tr("set.diag.export"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        match export_anonymized_diagnostics(&this.cfg, env!("OCASUM_VERSION")) {
                            Ok(path) => {
                                this.diag_notice = Some(this.tr("set.diag.exported"));
                                ipc::open_file_location(&path);
                            }
                            Err(err) => {
                                this.diag_notice =
                                    Some(truncate_text_end(&err.to_string(), 64));
                            }
                        }
                        cx.notify();
                    })),
            ))
            .child(self.setting_card(
                pal,
                IconName::FolderOpen,
                self.tr("set.cfg.title"),
                self.tr("set.cfg.desc"),
                Button::new("btn-open-cfg")
                    .small()
                    .label(self.tr("common.open_folder"))
                    .on_click(|_, _, _| ipc::open_config_folder()),
            ))
            .child(self.setting_card(
                pal,
                IconName::RotateCcw,
                self.tr("set.reset.title"),
                self.tr("set.reset.desc"),
                Button::new("btn-reset-cfg")
                    .small()
                    .icon(Icon::new(IconName::RotateCcw))
                    .label(self.tr("set.reset.btn"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let onboarded = this.cfg.onboarding_completed;
                        this.cfg = Config::default();
                        this.cfg.onboarding_completed = onboarded;
                        crate::app::apply_locale(&this.cfg.language);
                        this.diag_notice = None;
                        this.sync_all_inputs_from_config(window, cx);
                        this.persist_and_sync();
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .pt(px(spacing::MD))
                    .text_xs()
                    .text_color(rgb(pal.danger))
                    .child(self.tr("set.section.danger")),
            )
            .child(self.setting_card(
                pal,
                IconName::Trash,
                self.tr("set.uninstall.title"),
                self.tr("set.uninstall.desc"),
                Button::new("btn-open-uninstall-modal")
                    .small()
                    .danger()
                    .icon(Icon::new(IconName::Trash))
                    .label(self.tr("set.uninstall.btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_uninstall_modal = true;
                        cx.notify();
                    })),
            ))
    }

    pub(crate) fn render_uninstall_modal(
        &self,
        pal: &UiPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("uninstall-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000099))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_uninstall_modal = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("uninstall-dialog")
                    .w(px(400.0))
                    .p(px(spacing::XXXL))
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
                            .gap(px(spacing::MD))
                            .child(
                                Icon::new(IconName::Trash)
                                    .size(px(sizes::ICON_BASE))
                                    .text_color(rgb(pal.danger)),
                            )
                            .child(
                                div()
                                    .text_base()
                                    .text_color(rgb(pal.text))
                                    .child(self.tr("set.uninstall.confirm_title")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(self.tr("set.uninstall.confirm_desc")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing::MD))
                            .child(
                                Button::new("btn-cancel-uninstall")
                                    .small()
                                    .label(self.tr("common.cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_uninstall_modal = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-confirm-uninstall")
                                    .small()
                                    .danger()
                                    .icon(Icon::new(IconName::Trash))
                                    .label(self.tr("set.uninstall.confirm_btn"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_uninstall_modal = false;
                                        if let Err(err) = sync_daemon_autostart(false, None) {
                                            tracing::warn!(%err, "failed to clear daemon autostart before uninstall");
                                        }
                                        ipc::start_uninstall();
                                        cx.quit();
                                    })),
                            ),
                    ),
            )
    }
}
