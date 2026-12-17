//! Traffic & Active Applications accordion panel inside Tools Hub.
//! Houses Routing Split Donut, 7-Day Traffic Chart, and per-app live usage controls
//! (with internal scrolling) so the Home page stays serene and clutter-free.

use crate::service::AppSnapshot;
use crate::state::{RuleAction, RuleKind};
use crate::ui::components::{inset, pill, seven_day_chart, split_donut_ring};
use crate::ui::locale::{format_bytes, is_rtl};
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, IconName, TableColumn, Ui};

pub fn render_traffic_body(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let direct = snap.tunnel.direct_up_total + snap.tunnel.direct_down_total;
    let proxy = snap.tunnel.proxy_up_total + snap.tunnel.proxy_down_total;

    ui.row()
        .fill()
        .gap(12)
        .items_stretch()
        .children(|ui| {
            let draw_summary = |ui: &mut Ui<'_>| {
                ui.column()
                    .w(300)
                    .h_fill()
                    .p(12)
                    .gap(10)
                    .bg(pal.surface_elevated)
                    .border(1, pal.border.alpha(0.35))
                    .rounded_md()
                    .items_stretch()
                    .children(|ui| {
                        ui.text(t!("dash-routing-split")).font_semibold();
                        ui.row().w_fill().items_center().gap(12).children(|ui| {
                            let draw_legend = |ui: &mut Ui<'_>| {
                                let col = ui.column().w_fill().gap(6);
                                let col = if rtl { col.items_end() } else { col.items_start() };
                                col.children(|ui| {
                                    pill(
                                        ui,
                                        format!(
                                            "{}: {}",
                                            t!("dash-proxy-label"),
                                            format_bytes(proxy)
                                        ),
                                        pal.route_proxy,
                                    );
                                    pill(
                                        ui,
                                        format!(
                                            "{}: {}",
                                            t!("dash-direct-label"),
                                            format_bytes(direct)
                                        ),
                                        pal.route_direct,
                                    );
                                });
                            };
                            if rtl {
                                draw_legend(ui);
                                split_donut_ring(ui, direct, proxy);
                            } else {
                                split_donut_ring(ui, direct, proxy);
                                draw_legend(ui);
                            }
                        });

                        ui.separator();
                        ui.text(t!("dash-history-title")).font_semibold();
                        seven_day_chart(ui, &snap.persisted.traffic_history);
                    });
            };

            let draw_apps = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                ui.column()
                    .fill()
                    .p(12)
                    .gap(8)
                    .bg(pal.surface_elevated)
                    .border(1, pal.border.alpha(0.35))
                    .rounded_md()
                    .items_stretch()
                    .children(|ui| {
                        if snap.tunnel.apps.is_empty() {
                            ui.column()
                                .fill()
                                .gap(8)
                                .items_center()
                                .justify_center()
                                .children(|ui| {
                                    ui.icon(IconName::Layers).text_color(pal.text_faint);
                                    ui.text(t!("dash-apps-empty")).text_sm().muted();
                                });
                            return;
                        }

                        let mut pending_app_rule: Option<(String, Option<RuleAction>)> = None;
                        let mut pending_site_rule: Option<(String, String, Option<RuleAction>)> =
                            None;
                        let mut toggle_expand: Option<String> = None;

                        ui.scroll().fill().children(|ui| {
                            ui.column()
                                .w_fill()
                                .gap(6)
                                .items_stretch()
                                .children(|ui| {
                                    for item in &snap.tunnel.apps {
                                        let expanded = app.expanded_app.as_deref()
                                            == Some(item.process.as_str());
                                        let active_override = snap
                                            .persisted
                                            .rules
                                            .iter()
                                            .find(|r| {
                                                r.enabled
                                                    && r.kind == RuleKind::ProcessName
                                                    && r.value.eq_ignore_ascii_case(&item.process)
                                            })
                                            .map(|r| r.action);

                                        ui.key(&item.process, |ui| {
                                            ui.column()
                                                .w_fill()
                                                .p(10)
                                                .gap(6)
                                                .bg(pal.surface)
                                                .rounded_md()
                                                .items_stretch()
                                                .children(|ui| {
                                                    ui.row()
                                                        .w_fill()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(8)
                                                        .children(|ui| {
                                                            let draw_proc = |ui: &mut Ui<'_>| {
                                                                ui.text(&item.process)
                                                                    .font_semibold()
                                                                    .mono()
                                                                    .truncate();
                                                            };
                                                            let draw_pills = |ui: &mut Ui<'_>| {
                                                                ui.row()
                                                                    .items_center()
                                                                    .gap(6)
                                                                    .children(|ui| {
                                                                        if item.direct_bytes > 0 {
                                                                            pill(
                                                                                ui,
                                                                                format!(
                                                                                    "{}: {}",
                                                                                    t!("dash-direct-label"),
                                                                                    format_bytes(item.direct_bytes)
                                                                                ),
                                                                                pal.route_direct,
                                                                            );
                                                                        }
                                                                        if item.proxy_bytes > 0 {
                                                                            pill(
                                                                                ui,
                                                                                format!(
                                                                                    "{}: {}",
                                                                                    t!("dash-proxy-label"),
                                                                                    format_bytes(item.proxy_bytes)
                                                                                ),
                                                                                pal.route_proxy,
                                                                            );
                                                                        }
                                                                    });
                                                            };
                                                            if rtl {
                                                                draw_pills(ui);
                                                                draw_proc(ui);
                                                            } else {
                                                                draw_proc(ui);
                                                                draw_pills(ui);
                                                            }
                                                        });

                                                    ui.flow().gap(6).children(|ui| {
                                                        if !item.hosts.is_empty()
                                                            && ui
                                                                .button(t!(
                                                                    "dash-apps-sites",
                                                                    count = item.hosts.len()
                                                                ))
                                                                .ghost()
                                                                .small()
                                                                .clicked()
                                                        {
                                                            toggle_expand =
                                                                Some(item.process.clone());
                                                        }
                                                        let dir_btn = ui
                                                            .button(t!("dash-always-direct"))
                                                            .small();
                                                        let dir_resp = if active_override
                                                            == Some(RuleAction::Direct)
                                                        {
                                                            dir_btn.primary()
                                                        } else {
                                                            dir_btn.outline()
                                                        };
                                                        if dir_resp.clicked() {
                                                            pending_app_rule = Some((
                                                                item.process.clone(),
                                                                Some(RuleAction::Direct),
                                                            ));
                                                        }

                                                        let prx_btn = ui
                                                            .button(t!("dash-always-proxy"))
                                                            .small();
                                                        let prx_resp = if active_override
                                                            == Some(RuleAction::Proxy)
                                                        {
                                                            prx_btn.primary()
                                                        } else {
                                                            prx_btn.outline()
                                                        };
                                                        if prx_resp.clicked() {
                                                            pending_app_rule = Some((
                                                                item.process.clone(),
                                                                Some(RuleAction::Proxy),
                                                            ));
                                                        }

                                                        if active_override.is_some()
                                                            && ui
                                                                .button(t!("dash-reset-rule"))
                                                                .ghost()
                                                                .small()
                                                                .clicked()
                                                        {
                                                            pending_app_rule =
                                                                Some((item.process.clone(), None));
                                                        }
                                                    });

                                                    if expanded && !item.hosts.is_empty() {
                                                        inset(ui, |ui| {
                                                            let col_host =
                                                                t!("dash-col-host").to_string();
                                                            let col_direct =
                                                                t!("dash-direct-label").to_string();
                                                            let col_proxy =
                                                                t!("dash-proxy-label").to_string();
                                                            let col_actions =
                                                                t!("servers-col-actions")
                                                                    .to_string();
                                                            let cols = [
                                                                TableColumn::new(&col_host)
                                                                    .w_fill(),
                                                                TableColumn::new(&col_direct).w(74),
                                                                TableColumn::new(&col_proxy).w(74),
                                                                TableColumn::new(&col_actions)
                                                                    .w(188),
                                                            ];
                                                            ui.table(&cols, item.hosts.len())
                                                                .show(|row, idx| {
                                                                    let h = &item.hosts[idx];
                                                                    row.text(&h.host);
                                                                    row.text(format_bytes(
                                                                        h.direct_bytes,
                                                                    ));
                                                                    row.text(format_bytes(
                                                                        h.proxy_bytes,
                                                                    ));
                                                                    row.cell(|ui| {
                                                                        ui.row().gap(4).children(
                                                                            |ui| {
                                                                                if ui
                                                                                    .button(t!("dash-direct-label"))
                                                                                    .outline()
                                                                                    .small()
                                                                                    .clicked()
                                                                                {
                                                                                    pending_site_rule = Some((
                                                                                        item.process.clone(),
                                                                                        h.host.clone(),
                                                                                        Some(RuleAction::Direct),
                                                                                    ));
                                                                                }
                                                                                if ui
                                                                                    .button(t!("dash-proxy-label"))
                                                                                    .outline()
                                                                                    .small()
                                                                                    .clicked()
                                                                                {
                                                                                    pending_site_rule = Some((
                                                                                        item.process.clone(),
                                                                                        h.host.clone(),
                                                                                        Some(RuleAction::Proxy),
                                                                                    ));
                                                                                }
                                                                                if ui
                                                                                    .button(t!("dash-reset-rule"))
                                                                                    .ghost()
                                                                                    .small()
                                                                                    .clicked()
                                                                                {
                                                                                    pending_site_rule = Some((
                                                                                        item.process.clone(),
                                                                                        h.host.clone(),
                                                                                        None,
                                                                                    ));
                                                                                }
                                                                            },
                                                                        );
                                                                    });
                                                                });
                                                        });
                                                    }
                                                });
                                        });
                                    }
                                });
                        });

                        if let Some(proc_name) = toggle_expand {
                            if app.expanded_app.as_deref() == Some(proc_name.as_str()) {
                                app.expanded_app = None;
                            } else {
                                app.expanded_app = Some(proc_name);
                            }
                        }
                        if let Some((exe, action)) = pending_app_rule {
                            match app.ctrl.set_app_rule(&exe, action) {
                                Ok(()) => {
                                    ui.toast(t!("action-saved"));
                                }
                                Err(e) => {
                                    ui.toast(e);
                                }
                            }
                        }
                        if let Some((exe, host, action)) = pending_site_rule {
                            match app.ctrl.set_site_for_app_rule(&exe, &host, action) {
                                Ok(()) => {
                                    ui.toast(t!("action-saved"));
                                }
                                Err(e) => {
                                    ui.toast(e);
                                }
                            }
                        }
                    });
            };

            if rtl {
                draw_apps(ui, app);
                draw_summary(ui);
            } else {
                draw_summary(ui);
                draw_apps(ui, app);
            }
        });
}
