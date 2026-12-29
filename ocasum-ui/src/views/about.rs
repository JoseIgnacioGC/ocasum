use crate::app::OcasumApp;
use crate::ipc;
use crate::palettes::UiPalette;
use crate::tokens::{sizes, spacing};
use crate::updater::{self, UpdateStatus};
use gpui::{Context, div, prelude::*, px, rgb};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Sizable as _};
use gpui_kit_assets::IconName;
use ocasum_core::config::{ServiceState, load_daemon_status, save_config, truncate_text_end};
use std::time::Duration;

impl OcasumApp {
    pub(crate) fn render_about(&self, pal: &UiPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot_color, status_label) = match self.service_state {
            ServiceState::Active => (pal.ok, self.tr("about.status.active")),
            ServiceState::Paused => (pal.warn, self.tr("about.status.paused")),
            ServiceState::Starting => (pal.warn, self.tr("about.status.starting")),
            ServiceState::Stopped => (pal.danger, self.tr("about.status.stopped")),
        };

        let ram_text = match (self.service_state, self.service_ram_mb) {
            (ServiceState::Active, Some(mb)) => {
                format!("{} ~{mb:.1} MB RAM", self.tr("about.ram_prefix"))
            }
            _ => format!("{} 0.0 MB RAM", self.tr("about.ram_prefix")),
        };

        let version_label = format!("v{}", env!("OCASUM_VERSION"));

        let last_source_label = if self.daemon_status.last_switch_source.trim().is_empty() {
            self.tr("about.last_source.none")
        } else {
            truncate_text_end(self.daemon_status.last_switch_source.trim(), 32)
        };

        let (update_desc, update_btn) = match &self.update_status {
            UpdateStatus::Idle => (
                self.tr("about.update.idle"),
                Button::new("btn-check-updates")
                    .small()
                    .icon(gpui_component::Icon::new(IconName::RefreshCw))
                    .label(self.tr("about.update.check_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_status = UpdateStatus::Checking;
                        this.update_rx = Some(updater::spawn_check());
                        this.poll_updater(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            UpdateStatus::Checking => (
                self.tr("about.update.checking"),
                Button::new("btn-checking-updates")
                    .small()
                    .disabled(true)
                    .label(self.tr("about.update.checking"))
                    .into_any_element(),
            ),
            UpdateStatus::UpToDate(ver) => (
                format!("{} ({ver})", self.tr("about.update.up_to_date")),
                Button::new("btn-recheck-updates")
                    .small()
                    .icon(gpui_component::Icon::new(IconName::RefreshCw))
                    .label(self.tr("about.update.check_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_status = UpdateStatus::Checking;
                        this.update_rx = Some(updater::spawn_check());
                        this.poll_updater(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            UpdateStatus::Available {
                version,
                download_url,
                asset_name,
                minisig_url,
                sha256_url,
            } => {
                let ver_c = version.clone();
                let url_c = download_url.clone();
                let asset_c = asset_name.clone();
                let sig_c = minisig_url.clone();
                let sha_c = sha256_url.clone();
                (
                    format!("{}: {version} ({asset_name})", self.tr("about.update.available")),
                    Button::new("btn-install-update")
                        .small()
                        .primary()
                        .icon(gpui_component::Icon::new(IconName::Download))
                        .label(self.tr("about.update.install_btn"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_status = UpdateStatus::Installing(ver_c.clone());
                            this.update_rx = Some(updater::spawn_install(
                                ver_c.clone(),
                                url_c.clone(),
                                asset_c.clone(),
                                sig_c.clone(),
                                sha_c.clone(),
                            ));
                            this.poll_updater(cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                )
            }
            UpdateStatus::Installing(ver) => (
                format!("{} ({ver})", self.tr("about.update.installing")),
                Button::new("btn-installing-update")
                    .small()
                    .disabled(true)
                    .label(self.tr("about.update.installing"))
                    .into_any_element(),
            ),
            UpdateStatus::Installed(ver) => (
                format!("{} ({ver})", self.tr("about.update.installed")),
                div()
                    .text_xs()
                    .text_color(rgb(pal.ok))
                    .child(ver.clone())
                    .into_any_element(),
            ),
            UpdateStatus::Error(err) => (
                truncate_text_end(err, 72),
                Button::new("btn-retry-update")
                    .small()
                    .icon(gpui_component::Icon::new(IconName::RefreshCw))
                    .label(self.tr("about.update.check_btn"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_status = UpdateStatus::Checking;
                        this.update_rx = Some(updater::spawn_check());
                        this.poll_updater(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
        };

        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XL))
            .w_full()
            .min_w_0()
            .child(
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
                            .flex()
                            .items_center()
                            .gap(px(spacing::XL))
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(sizes::STATUS_DOT))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(rgb(dot_color)),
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
                                            .child(status_label),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(ram_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing::MD))
                            .flex_shrink_0()
                            .child({
                                let (btn_icon, btn_label, is_disabled) = match self.service_state {
                                    ServiceState::Active => {
                                        (IconName::Pause, self.tr("about.pause"), false)
                                    }
                                    ServiceState::Paused => {
                                        (IconName::Play, self.tr("about.resume"), false)
                                    }
                                    ServiceState::Stopped => {
                                        (IconName::Play, self.tr("about.start"), false)
                                    }
                                    ServiceState::Starting => {
                                        (IconName::RefreshCw, self.tr("about.starting"), true)
                                    }
                                };
                                Button::new("btn-pause-resume")
                                    .small()
                                    .primary()
                                    .disabled(is_disabled)
                                    .icon(gpui_component::Icon::new(btn_icon))
                                    .label(btn_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.service_state {
                                            ServiceState::Active => {
                                                this.cfg.paused = true;
                                                this.persist_and_sync();
                                            }
                                            ServiceState::Paused | ServiceState::Stopped => {
                                                this.cfg.paused = false;
                                                this.persist_and_sync();
                                                this.ensure_daemon_async(cx);
                                            }
                                            ServiceState::Starting => {}
                                        }
                                        cx.notify();
                                    }))
                            })
                            .child(
                                Button::new("btn-restart-service")
                                    .small()
                                    .disabled(self.service_state == ServiceState::Starting)
                                    .icon(gpui_component::Icon::new(IconName::RefreshCw))
                                    .label(self.tr("about.restart"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cfg.paused = false;
                                        if let Err(err) = save_config(&this.cfg) {
                                            tracing::warn!(%err, "failed to persist config on restart");
                                        }
                                        this.service_state = ServiceState::Starting;
                                        this.service_ram_mb = None;
                                        cx.spawn(async move |this, cx| {
                                            let (running, ram) = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    if ipc::is_daemon_running() {
                                                        ipc::send_ipc("OCASUM_QUIT");
                                                        for _ in 0..15 {
                                                            if !ipc::is_daemon_running() {
                                                                break;
                                                            }
                                                            std::thread::sleep(Duration::from_millis(
                                                                80,
                                                            ));
                                                        }
                                                    }
                                                    let _ = ipc::start_daemon();
                                                    for _ in 0..25 {
                                                        if ipc::is_daemon_running() {
                                                            break;
                                                        }
                                                        std::thread::sleep(Duration::from_millis(
                                                            100,
                                                        ));
                                                    }
                                                    let up = ipc::is_daemon_running();
                                                    let ram = if up {
                                                        ipc::daemon_ram_mb()
                                                    } else {
                                                        None
                                                    };
                                                    (up, ram)
                                                })
                                                .await;
                                            let _ = this.update(cx, |app, cx| {
                                                app.service_state = ServiceState::derive(
                                                    app.cfg.paused,
                                                    running,
                                                    false,
                                                );
                                                app.service_ram_mb = ram;
                                                app.daemon_status =
                                                    load_daemon_status(env!("OCASUM_VERSION"));
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(self.setting_card(
                pal,
                IconName::Download,
                self.tr("about.update.title"),
                update_desc,
                update_btn,
            ))
            .child(self.setting_card(
                pal,
                IconName::Clock,
                self.tr("about.last_source.title"),
                self.tr("about.last_source.desc"),
                div()
                    .text_xs()
                    .text_color(rgb(pal.text))
                    .child(last_source_label),
            ))
            .child(self.setting_card(
                pal,
                IconName::Info,
                self.tr("about.arch.title"),
                self.tr("about.arch.desc"),
                div()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .child(version_label),
            ))
    }
}
