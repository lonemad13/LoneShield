//! LoneShield v3.0 Quick Diagnostics & DNS Leak / Poisoning detector tab inside Network Tools:
//! Displays all 5 structured diagnostic checks as a clean, symmetrical unified list with hairline
//! dividers and status icons (zero uneven 2+2+1 tile clutter).

use crate::core::diagnostics::{CheckStatus, DiagnosticCheck, DiagnosticDetail};
use crate::service::AppSnapshot;
use crate::ui::components::{card_fill, card_header, hairline, pill};
use crate::ui::flags::clean_server_label;
use crate::ui::locale::{is_rtl, rtl_right_align};
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, Align, IconName, Ui};

pub fn render_diagnostics_body(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();
    let running_diag = app.is_busy("diagnostics");
    let rtl = is_rtl();

    card_fill(ui, |ui| {
        let Some(report) = app.diag_report.clone() else {
            ui.column()
                .fill()
                .gap(12)
                .items_center()
                .justify_center()
                .children(|ui| {
                    ui.icon(IconName::Zap).text_color(pal.primary_hover);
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

        card_header(
            ui,
            t!("diag-title").to_string(),
            if meta_parts.is_empty() {
                None
            } else {
                Some(meta_parts.join(" · "))
            },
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

        hairline(ui);

        // 5 clean, evenly-spaced, aligned check rows separated by subtle hairlines
        ui.scroll().fill().children(|ui| {
            ui.column()
                .w_fill()
                .gap(4)
                .items_stretch()
                .children(|ui| {
                    for (idx, check) in report.checks.iter().enumerate() {
                        if idx > 0 {
                            hairline(ui);
                        }
                        render_check_row(ui, check, rtl);
                    }
                });
        });
    });
}

fn render_check_row(ui: &mut Ui<'_>, check: &DiagnosticCheck, rtl: bool) {
    let pal = theme::palette();
    let title = check_title(check.id);
    let (status_label, status_color, status_icon) = match check.status {
        CheckStatus::Pass => (
            t!("diag-status-pass").to_string(),
            pal.success,
            IconName::Success,
        ),
        CheckStatus::Warn => (
            t!("diag-status-warn").to_string(),
            pal.warning,
            IconName::Warning,
        ),
        CheckStatus::Fail => (
            t!("diag-status-fail").to_string(),
            pal.danger,
            IconName::Error,
        ),
        CheckStatus::Skipped => (
            t!("diag-status-skipped").to_string(),
            pal.text_faint,
            IconName::Info,
        ),
    };
    let detail_text = format_detail(&check.detail);

    ui.row()
        .w_fill()
        .px(6)
        .py(10)
        .items_center()
        .justify_between()
        .gap(12)
        .rounded(8)
        .hover(|s| s.bg(pal.surface_elevated.alpha(0.60)))
        .children(|ui| {
            let draw_info = |ui: &mut Ui<'_>| {
                ui.row().w_fill().items_center().gap(10).children(|ui| {
                    let draw_txt = |ui: &mut Ui<'_>| {
                        let col = ui.column().w_fill().gap(2);
                        let col = if rtl { col.items_end() } else { col.items_start() };
                        col.children(|ui| {
                            if rtl {
                                ui.text(&title)
                                    .font_semibold()
                                    .text_align(rtl_right_align(&title));
                                ui.text(&detail_text)
                                    .text_sm()
                                    .muted()
                                    .text_align(rtl_right_align(&detail_text));
                            } else {
                                ui.text(&title).font_semibold();
                                ui.text(&detail_text).text_sm().muted();
                            }
                        });
                    };
                    if rtl {
                        draw_txt(ui);
                        ui.icon(status_icon).text_color(status_color);
                    } else {
                        ui.icon(status_icon).text_color(status_color);
                        draw_txt(ui);
                    }
                });
            };
            let draw_badges = |ui: &mut Ui<'_>| {
                ui.row().items_center().gap(8).children(|ui| {
                    let draw_ms = |ui: &mut Ui<'_>| {
                        if let Some(ms) = check.latency_ms {
                            ui.text(format!("{ms} ms"))
                                .text_sm()
                                .font_semibold()
                                .text_color(theme::latency_color(ms))
                                .tabular_nums(true);
                        }
                    };
                    let draw_pill = |ui: &mut Ui<'_>| {
                        pill(ui, status_label.clone(), status_color);
                    };
                    if rtl {
                        draw_pill(ui);
                        draw_ms(ui);
                    } else {
                        draw_ms(ui);
                        draw_pill(ui);
                    }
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
                clean_server_label(server_name)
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
                clean_server_label(server_name)
            };
            t!("diag-detail-tunnel-pending", server = srv.as_str()).to_string()
        }
        DiagnosticDetail::NoActiveServer => t!("diag-detail-no-server").to_string(),
        DiagnosticDetail::SingBoxMissing => t!("diag-detail-no-singbox").to_string(),
        DiagnosticDetail::ServerProbeOk { name, protocol, ms } => {
            let clean = clean_server_label(name);
            t!(
                "diag-detail-probe-ok",
                name = clean.as_str(),
                proto = protocol.as_str(),
                ms = *ms
            )
            .to_string()
        }
        DiagnosticDetail::ServerProbeErr { name, err } => {
            format!("{} — {err}", clean_server_label(name))
        }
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
