//! Quick Diagnostics & DNS Leak / Poisoning detector accordion body inside Tools Hub.
//! Displays all 5 diagnostic checks cleanly in symmetrical 2-column rows with zero page scroll.

use crate::core::diagnostics::{CheckStatus, DiagnosticCheck, DiagnosticDetail};
use crate::service::AppSnapshot;
use crate::ui::components::{inset, pill};
use crate::ui::locale::is_rtl;
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, Align, IconName, Ui};

pub fn render_diagnostics_body(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();
    let running_diag = app.is_busy("diagnostics");
    let rtl = is_rtl();

    let Some(report) = app.diag_report.clone() else {
        ui.column()
            .fill()
            .gap(12)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.icon(IconName::Wrench).text_color(pal.primary_hover);
                ui.text(t!("diag-empty"))
                    .text_sm()
                    .muted()
                    .text_align(Align::Center);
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
        return;
    };

    let mut meta_parts = Vec::new();
    if let Some(ip) = &report.public_ip {
        meta_parts.push(format!("{}: {ip}", t!("dash-stat-ip")));
    }
    if report.ran_at_ms > 0 {
        if let Some(dt) = chrono::DateTime::from_timestamp_millis(report.ran_at_ms as i64) {
            let ts = dt.with_timezone(&chrono::Local).format("%H:%M:%S").to_string();
            meta_parts.push(t!("diag-ran-at", time = ts.as_str()).to_string());
        }
    }
    if !meta_parts.is_empty() {
        let meta = meta_parts.join(" · ");
        let txt = ui.text(&meta).text_sm().muted();
        if rtl {
            txt.text_align(Align::End);
        }
    }

    // Symmetrical 2-column rows for checks 1..=4 + full-width bar for check 5 (System/Core)
    ui.column()
        .fill()
        .gap(10)
        .items_stretch()
        .children(|ui| {
            for chunk in report.checks.chunks(2) {
                ui.row()
                    .w_fill()
                    .gap(10)
                    .items_stretch()
                    .children(|ui| {
                        for check in chunk {
                            render_check_tile(ui, check, rtl);
                        }
                    });
            }
        });
}

fn render_check_tile(ui: &mut Ui<'_>, check: &DiagnosticCheck, rtl: bool) {
    let pal = theme::palette();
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
    let detail_text = format_detail(&check.detail);

    inset(ui, |ui| {
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .gap(10)
            .children(|ui| {
                let draw_info = |ui: &mut Ui<'_>| {
                    let col = ui.column().w_fill().gap(3);
                    let col = if rtl { col.items_end() } else { col.items_start() };
                    col.children(|ui| {
                        if rtl {
                            ui.text(&title).font_semibold().text_align(Align::End);
                            ui.text(&detail_text)
                                .text_sm()
                                .muted()
                                .text_align(Align::End);
                        } else {
                            ui.text(&title).font_semibold();
                            ui.text(&detail_text).text_sm().muted();
                        }
                    });
                };
                let draw_badges = |ui: &mut Ui<'_>| {
                    ui.row().items_center().gap(6).children(|ui| {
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

fn format_detail(detail: &DiagnosticDetail) -> String {
    match detail {
        DiagnosticDetail::Http { code, ms } => {
            t!("diag-detail-http", code = *code, ms = *ms).to_string()
        }
        DiagnosticDetail::Error(e) => e.clone(),
        DiagnosticDetail::DnsPoisoned { ips } => {
            t!("diag-detail-dns-poisoned", ips = ips.as_str()).to_string()
        }
        DiagnosticDetail::DnsTimeout => t!("diag-detail-dns-timeout").to_string(),
        DiagnosticDetail::DnsPartial { ip, exit_ip } => {
            let base = t!("diag-detail-dns-partial", ip = ip.as_str()).to_string();
            match exit_ip {
                Some(eip) => format!("{base} · {}", t!("diag-detail-dns-exit", ip = eip.as_str())),
                None => base,
            }
        }
        DiagnosticDetail::DnsClean { ip, exit_ip } => {
            let base = t!("diag-detail-dns-clean", ip = ip.as_str()).to_string();
            match exit_ip {
                Some(eip) => format!("{base} · {}", t!("diag-detail-dns-exit", ip = eip.as_str())),
                None => base,
            }
        }
        DiagnosticDetail::DnsProxyRemote { exit_ip } => {
            let base = t!("diag-detail-dns-proxy").to_string();
            match exit_ip {
                Some(eip) => format!("{base} · {}", t!("diag-detail-dns-exit", ip = eip.as_str())),
                None => base,
            }
        }
        DiagnosticDetail::ActiveTunnel {
            server_name,
            auto_select,
            urltest_count,
            ms,
        } => {
            let srv = if *auto_select {
                format!(
                    "{} ({})",
                    t!("tray-auto-fastest"),
                    t!("dash-auto-servers", count = *urltest_count)
                )
            } else {
                server_name.clone()
            };
            t!("diag-detail-tunnel-active", server = srv.as_str(), ms = *ms).to_string()
        }
        DiagnosticDetail::ActiveTunnelPending {
            server_name,
            auto_select,
            urltest_count,
        } => {
            let srv = if *auto_select {
                format!(
                    "{} ({})",
                    t!("tray-auto-fastest"),
                    t!("dash-auto-servers", count = *urltest_count)
                )
            } else {
                server_name.clone()
            };
            t!("diag-detail-tunnel-pending", server = srv.as_str()).to_string()
        }
        DiagnosticDetail::NoActiveServer => t!("diag-detail-no-server").to_string(),
        DiagnosticDetail::SingBoxMissing => t!("diag-detail-no-singbox").to_string(),
        DiagnosticDetail::ServerProbeOk { name, protocol, ms } => t!(
            "diag-detail-probe-ok",
            name = name.as_str(),
            proto = protocol.as_str(),
            ms = *ms
        )
        .to_string(),
        DiagnosticDetail::ServerProbeErr { name, err } => format!("{name} — {err}"),
        DiagnosticDetail::SystemSummary {
            has_core,
            datasets_ready,
            admin,
            kill_switch,
        } => {
            let mut parts = vec![
                if *has_core {
                    t!("diag-detail-core-ok").to_string()
                } else {
                    t!("diag-detail-core-missing").to_string()
                },
                if *datasets_ready {
                    t!("diag-detail-ds-ok").to_string()
                } else {
                    t!("diag-detail-ds-missing").to_string()
                },
                if *admin {
                    t!("diag-detail-admin-yes").to_string()
                } else {
                    t!("diag-detail-admin-no").to_string()
                },
            ];
            if *kill_switch {
                parts.push(t!("diag-detail-ks-on").to_string());
            }
            parts.join(" · ")
        }
    }
}
