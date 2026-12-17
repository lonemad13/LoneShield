//! Virtualized Connection & System Logs viewer inside the Tools Hub.
//! Uses a non-nested full-height layout so the virtualized list fills cleanly at 640px height.

use crate::service::logbook::LogKind;
use crate::service::AppSnapshot;
use crate::ui::components::{page_banner, pill};
use crate::ui::locale::format_duration_ms;
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, IconName, Ui};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogFilterKind {
    #[default]
    Connections,
    System,
    Core,
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogRouteFilter {
    #[default]
    Any,
    Direct,
    Proxy,
}

pub fn render_logs(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();

    let kind_opt = match app.log_kind {
        LogFilterKind::Connections => Some(LogKind::Connection),
        LogFilterKind::System => Some(LogKind::System),
        LogFilterKind::Core => Some(LogKind::Core),
        LogFilterKind::All => None,
    };
    let route_opt = if matches!(app.log_kind, LogFilterKind::Connections | LogFilterKind::All) {
        match app.log_route {
            LogRouteFilter::Any => None,
            LogRouteFilter::Direct => Some("DIRECT"),
            LogRouteFilter::Proxy => Some("PROXY"),
        }
    } else {
        None
    };
    let entries = app.ctrl.logs(kind_opt, route_opt);

    // Non-scrolling outer column filling the viewport so `ui.list().fill()` owns the sole scroll area!
    ui.column()
        .fill()
        .px(24)
        .py(18)
        .gap(14)
        .items_stretch()
        .children(|ui| {
            page_banner(
                ui,
                t!("logs-title").to_string(),
                t!("logs-subtitle").to_string(),
                |ui| {
                    if ui
                        .button(t!("action-clear"))
                        .icon(IconName::Trash)
                        .outline()
                        .small()
                        .clicked()
                    {
                        app.ctrl.clear_logs();
                    }
                },
            );

            ui.column()
                .fill()
                .p(16)
                .gap(10)
                .bg(pal.surface)
                .border(1, pal.border)
                .rounded_lg()
                .items_stretch()
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(12)
                        .children(|ui| {
                            ui.segmented(&mut app.log_kind).children(|g| {
                                g.item(LogFilterKind::Connections, t!("logs-filter-connections"));
                                g.item(LogFilterKind::System, t!("logs-filter-system"));
                                g.item(LogFilterKind::Core, t!("logs-filter-core"));
                                g.item(LogFilterKind::All, t!("logs-filter-all"));
                            });

                            if matches!(
                                app.log_kind,
                                LogFilterKind::Connections | LogFilterKind::All
                            ) {
                                ui.segmented(&mut app.log_route).children(|g| {
                                    g.item(LogRouteFilter::Any, t!("logs-route-any"));
                                    g.item(LogRouteFilter::Direct, t!("logs-route-direct"));
                                    g.item(LogRouteFilter::Proxy, t!("logs-route-proxy"));
                                });
                            }
                        });

                    if entries.is_empty() {
                        ui.empty(t!("logs-empty"));
                    } else {
                        ui.row()
                            .w_fill()
                            .px(8)
                            .py(4)
                            .gap(10)
                            .children(|ui| {
                                ui.text(t!("logs-col-time")).text_sm().muted().w(70);
                                ui.text(t!("logs-col-route")).text_sm().muted().w(86);
                                ui.text(t!("logs-col-process")).text_sm().muted().w(116);
                                ui.text(t!("logs-col-target")).text_sm().muted().w_fill();
                                ui.text(t!("logs-col-duration")).text_sm().muted().w(74);
                            });
                        ui.separator();

                        ui.list(entries.len())
                            .row_height(30)
                            .fill()
                            .show(|ui, idx| {
                                let e = &entries[idx];
                                let time_str =
                                    chrono::DateTime::from_timestamp_millis(e.timestamp_ms as i64)
                                        .map(|dt| {
                                            dt.with_timezone(&chrono::Local)
                                                .format("%H:%M:%S")
                                                .to_string()
                                        })
                                        .unwrap_or_else(|| "--:--:--".into());
                                let route_color = match e.route.as_str() {
                                    "DIRECT" => pal.route_direct,
                                    "PROXY" => pal.route_proxy,
                                    _ if e.level == "error" => pal.danger,
                                    _ => pal.text_faint,
                                };
                                let badge_text = match e.route.as_str() {
                                    "DIRECT" => t!("logs-route-direct").to_string(),
                                    "PROXY" => t!("logs-route-proxy").to_string(),
                                    _ if e.kind == LogKind::Core => {
                                        t!("logs-badge-core").to_string()
                                    }
                                    _ if e.level.eq_ignore_ascii_case("error") => {
                                        t!("logs-badge-error").to_string()
                                    }
                                    _ => t!("logs-badge-info").to_string(),
                                };
                                let target_or_msg = if !e.target.is_empty() {
                                    if e.protocol.is_empty() {
                                        e.target.clone()
                                    } else {
                                        format!("{} [{}]", e.target, e.protocol)
                                    }
                                } else {
                                    e.message.clone()
                                };
                                let dur = match e.kind {
                                    LogKind::Connection => match e.duration_ms {
                                        Some(ms) => format_duration_ms(ms),
                                        None => t!("logs-open").to_string(),
                                    },
                                    _ => "—".to_string(),
                                };

                                ui.row()
                                    .w_fill()
                                    .px(8)
                                    .items_center()
                                    .gap(10)
                                    .children(|ui| {
                                        ui.text(&time_str).text_sm().mono().muted().w(70);
                                        ui.row().w(86).children(|ui| {
                                            pill(ui, badge_text, route_color);
                                        });
                                        ui.text(if e.process.is_empty() {
                                            "—"
                                        } else {
                                            &e.process
                                        })
                                        .text_sm()
                                        .mono()
                                        .truncate()
                                        .w(116);
                                        ui.text(&target_or_msg)
                                            .text_sm()
                                            .mono()
                                            .truncate()
                                            .w_fill();
                                        ui.text(&dur)
                                            .text_sm()
                                            .muted()
                                            .tabular_nums(true)
                                            .w(74);
                                    });
                            });
                    }
                });
        });
}
