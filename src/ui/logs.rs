//! LoneShield v3.0 Virtualized Connection & System Logs tab inside Network Tools:
//! Clean full-height console card with segmented kind/route filters and virtualized scrolling rows.

use crate::service::logbook::LogKind;
use crate::service::AppSnapshot;
use crate::ui::components::{card_fill, hairline, pill};
use crate::ui::locale::{format_duration_ms, is_rtl, rtl_right_align};
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, CursorIcon, Ui};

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

pub fn render_logs_body(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();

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
    let mut copy_payload: Option<String> = None;

    card_fill(ui, |ui| {
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .gap(10)
            .children(|ui| {
                let show_route = matches!(
                    app.log_kind,
                    LogFilterKind::Connections | LogFilterKind::All
                );
                let draw_kind = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.segmented(&mut app.log_kind).small().children(|g| {
                        if rtl {
                            g.item(LogFilterKind::All, t!("logs-filter-all"));
                            g.item(LogFilterKind::Core, t!("logs-filter-core"));
                            g.item(LogFilterKind::System, t!("logs-filter-system"));
                            g.item(LogFilterKind::Connections, t!("logs-filter-connections"));
                        } else {
                            g.item(LogFilterKind::Connections, t!("logs-filter-connections"));
                            g.item(LogFilterKind::System, t!("logs-filter-system"));
                            g.item(LogFilterKind::Core, t!("logs-filter-core"));
                            g.item(LogFilterKind::All, t!("logs-filter-all"));
                        }
                    });
                };

                let draw_route = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    if show_route {
                        ui.segmented(&mut app.log_route).small().children(|g| {
                            if rtl {
                                g.item(LogRouteFilter::Proxy, t!("logs-route-proxy"));
                                g.item(LogRouteFilter::Direct, t!("logs-route-direct"));
                                g.item(LogRouteFilter::Any, t!("logs-route-any"));
                            } else {
                                g.item(LogRouteFilter::Any, t!("logs-route-any"));
                                g.item(LogRouteFilter::Direct, t!("logs-route-direct"));
                                g.item(LogRouteFilter::Proxy, t!("logs-route-proxy"));
                            }
                        });
                    }
                };

                if rtl {
                    draw_route(ui, app);
                    draw_kind(ui, app);
                } else {
                    draw_kind(ui, app);
                    draw_route(ui, app);
                }
            });

        hairline(ui);

        if entries.is_empty() {
            ui.column()
                .fill()
                .items_center()
                .justify_center()
                .children(|ui| {
                    ui.empty(t!("logs-empty"));
                });
        } else {
            let h_time = t!("logs-col-time").to_string();
            let h_route = t!("logs-col-route").to_string();
            let h_proc = t!("logs-col-process").to_string();
            let h_target = t!("logs-col-target").to_string();
            let h_dur = t!("logs-col-duration").to_string();
            ui.row()
                .w_fill()
                .px(8)
                .py(2)
                .gap(10)
                .children(|ui| {
                    let draw_h_fixed = |ui: &mut Ui<'_>, txt: &str, w: f32, align_end: bool| {
                        let r = ui.row().w(w).items_center();
                        let r = if align_end { r.justify_end() } else { r.justify_start() };
                        r.children(|ui| {
                            ui.text(txt).text_sm().muted().truncate();
                        });
                    };
                    let draw_h_fill = |ui: &mut Ui<'_>, txt: &str| {
                        let t = ui.text(txt).text_sm().muted().w_fill().truncate();
                        if rtl {
                            t.text_align(rtl_right_align(txt));
                        }
                    };
                    if rtl {
                        draw_h_fixed(ui, &h_dur, 70.0, false);
                        draw_h_fill(ui, &h_target);
                        draw_h_fixed(ui, &h_proc, 116.0, true);
                        draw_h_fixed(ui, &h_route, 84.0, true);
                        draw_h_fixed(ui, &h_time, 68.0, true);
                    } else {
                        draw_h_fixed(ui, &h_time, 68.0, false);
                        draw_h_fixed(ui, &h_route, 84.0, false);
                        draw_h_fixed(ui, &h_proc, 116.0, false);
                        draw_h_fill(ui, &h_target);
                        draw_h_fixed(ui, &h_dur, 70.0, true);
                    }
                });
            hairline(ui);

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
                        _ if e.kind == LogKind::Core => t!("logs-badge-core").to_string(),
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
                    let proc_str = if e.process.is_empty() {
                        "—"
                    } else {
                        &e.process
                    };

                    let (_, row_resp) = ui
                        .row()
                        .w_fill()
                        .px(8)
                        .items_center()
                        .gap(10)
                        .rounded(6)
                        .hover(|s| s.bg(pal.surface_elevated.alpha(0.60)))
                        .children_with_response(|ui| {
                            let draw_time = |ui: &mut Ui<'_>| {
                                let r = ui.row().w(68).items_center();
                                let r = if rtl { r.justify_end() } else { r.justify_start() };
                                r.children(|ui| {
                                    ui.text(&time_str).text_sm().mono().muted().tabular_nums(true);
                                });
                            };
                            let draw_route_pill = |ui: &mut Ui<'_>| {
                                let r = ui.row().w(84).items_center();
                                let r = if rtl { r.justify_end() } else { r.justify_start() };
                                r.children(|ui| {
                                    pill(ui, badge_text.clone(), route_color);
                                });
                            };
                            let draw_proc = |ui: &mut Ui<'_>| {
                                let r = ui.row().w(116).items_center();
                                let r = if rtl { r.justify_end() } else { r.justify_start() };
                                r.children(|ui| {
                                    let t = ui.text(proc_str).text_sm().mono().truncate();
                                    if !e.process.is_empty() {
                                        t.tooltip(&e.process);
                                    }
                                });
                            };
                            let draw_target = |ui: &mut Ui<'_>| {
                                let t = ui
                                    .text(&target_or_msg)
                                    .text_sm()
                                    .mono()
                                    .truncate()
                                    .w_fill()
                                    .tooltip(&target_or_msg);
                                if rtl {
                                    t.text_align(rtl_right_align(&target_or_msg));
                                }
                            };
                            let draw_dur = |ui: &mut Ui<'_>| {
                                let r = ui.row().w(70).items_center();
                                let r = if rtl { r.justify_start() } else { r.justify_end() };
                                r.children(|ui| {
                                    ui.text(&dur)
                                        .text_sm()
                                        .mono()
                                        .muted()
                                        .tabular_nums(true)
                                        .truncate();
                                });
                            };
                            if rtl {
                                draw_dur(ui);
                                draw_target(ui);
                                draw_proc(ui);
                                draw_route_pill(ui);
                                draw_time(ui);
                            } else {
                                draw_time(ui);
                                draw_route_pill(ui);
                                draw_proc(ui);
                                draw_target(ui);
                                draw_dur(ui);
                            }
                        });
                    if row_resp.hovered() && !target_or_msg.is_empty() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if row_resp.clicked() && !target_or_msg.is_empty() {
                        copy_payload = Some(target_or_msg);
                    }
                });
        }
    });

    if let Some(text) = copy_payload {
        ui.copy_text(&text);
        ui.toast(t!("action-copied"));
    }
}
