//! Quick Diagnostics & DNS Leak / Poisoning detector view inside Tools Hub.

use crate::core::diagnostics::CheckStatus;
use crate::service::AppSnapshot;
use crate::ui::components::{card, card_header, inset, page_banner, page_container, pill};
use crate::ui::locale::is_rtl;
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, IconName, Ui};

pub fn render_diagnostics(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();
    let running_diag = app.is_busy("diagnostics");
    let rtl = is_rtl();

    page_container(ui, |ui| {
        page_banner(
            ui,
            t!("diag-title").to_string(),
            t!("diag-subtitle").to_string(),
            |ui| {
                let lbl = if running_diag {
                    t!("diag-running")
                } else {
                    t!("diag-run")
                };
                if ui
                    .button(lbl)
                    .icon(IconName::Zap)
                    .primary()
                    .small()
                    .loading(running_diag)
                    .clicked()
                {
                    app.trigger_run_diagnostics();
                }
            },
        );

        let Some(report) = app.diag_report.clone() else {
            card(ui, |ui| {
                ui.column()
                    .w_fill()
                    .py(36)
                    .gap(12)
                    .items_center()
                    .children(|ui| {
                        ui.icon(IconName::Wrench).text_color(pal.primary_hover);
                        ui.text(t!("diag-empty")).text_sm().muted();
                        if ui
                            .button(t!("diag-run"))
                            .icon(IconName::Zap)
                            .primary()
                            .loading(running_diag)
                            .clicked()
                        {
                            app.trigger_run_diagnostics();
                        }
                    });
            });
            return;
        };

        let pass_n = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Pass)
            .count();
        let warn_n = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Warn)
            .count();
        let fail_n = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail)
            .count();

        card(ui, |ui| {
            card_header(
                ui,
                t!("diag-title").to_string(),
                report
                    .public_ip
                    .as_ref()
                    .map(|ip| format!("{}: {ip}", t!("dash-stat-ip"))),
                |ui| {
                    pill(
                        ui,
                        format!("{}: {pass_n}", t!("diag-status-pass")),
                        pal.success,
                    );
                    if warn_n > 0 {
                        pill(
                            ui,
                            format!("{}: {warn_n}", t!("diag-status-warn")),
                            pal.warning,
                        );
                    }
                    if fail_n > 0 {
                        pill(
                            ui,
                            format!("{}: {fail_n}", t!("diag-status-fail")),
                            pal.danger,
                        );
                    }
                },
            );

            for check in &report.checks {
                let (title, status_label, status_color) = (
                    check_title(check.id),
                    match check.status {
                        CheckStatus::Pass => t!("diag-status-pass").to_string(),
                        CheckStatus::Warn => t!("diag-status-warn").to_string(),
                        CheckStatus::Fail => t!("diag-status-fail").to_string(),
                        CheckStatus::Skipped => t!("diag-status-skipped").to_string(),
                    },
                    match check.status {
                        CheckStatus::Pass => pal.success,
                        CheckStatus::Warn => pal.warning,
                        CheckStatus::Fail => pal.danger,
                        CheckStatus::Skipped => pal.text_faint,
                    },
                );

                inset(ui, |ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(12)
                        .children(|ui| {
                            let draw_info = |ui: &mut Ui<'_>| {
                                let col = ui.column().w_fill().gap(3);
                                let col = if rtl { col.items_end() } else { col.items_start() };
                                col.children(|ui| {
                                    ui.text(&title).font_semibold();
                                    ui.text(&check.detail).text_sm().muted();
                                });
                            };
                            let draw_badges = |ui: &mut Ui<'_>| {
                                ui.row().items_center().gap(8).children(|ui| {
                                    if let Some(ms) = check.latency_ms {
                                        pill(ui, format!("{ms} ms"), theme::latency_color(ms));
                                    }
                                    pill(ui, status_label.clone(), status_color);
                                });
                            };
                            if rtl {
                                draw_badges(ui);
                                draw_info(ui);
                            } else {
                                draw_info(ui);
                                draw_badges(ui);
                            }
                        });
                });
            }
        });
    });
}

fn check_title(id: &str) -> String {
    match id {
        "domestic" => t!("diag-check-domestic").to_string(),
        "international" => t!("diag-check-international").to_string(),
        "dns_integrity" => t!("diag-check-dns").to_string(),
        "active_server" => t!("diag-check-server").to_string(),
        "system_core" => t!("diag-check-core").to_string(),
        other => other.to_string(),
    }
}
