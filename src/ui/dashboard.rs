//! Dashboard page for both Simple (Default) and Advanced modes.

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::{InterfaceMode, RoutingMode, RuleAction, TunnelMode};
use crate::ui::components::{
    card, card_header, inset, page_container, page_header, pill, routing_split_bar, setting_row,
    seven_day_chart, stat_card, state_color, state_label,
};
use crate::ui::locale::{format_bytes, format_speed, is_rtl};
use crate::ui::{theme, LoneShieldApp, Page};
use cpui::{t, IconName, TableColumn, Ui};

pub fn render_dashboard(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let is_simple = snap.persisted.settings.interface_mode == InterfaceMode::Simple;
    let mut toggle_lang = false;

    page_container(ui, |ui| {
        let title = if is_simple {
            t!("dash-simple-title").to_string()
        } else {
            t!("dash-title").to_string()
        };
        let subtitle = if is_simple {
            t!("dash-simple-subtitle").to_string()
        } else {
            t!("dash-subtitle").to_string()
        };
        page_header(
            ui,
            title,
            subtitle,
            snap.persisted.settings.language,
            &mut toggle_lang,
            |_| {},
        );

        // Prerequisite banner when disconnected and something required is missing
        render_prerequisites(ui, app, snap);

        // Main Hero Connection Card
        render_hero_card(ui, app, snap, is_simple);

        // Auto-failover quick toggle + Subscription usage summary
        render_failover_card(ui, app, snap);
        render_subscription_usage(ui, snap);

        if is_simple {
            render_simple_routing_summary(ui, app, snap);
        } else {
            // Advanced Dashboard telemetry & controls
            render_stats_row(ui, app, snap);
            render_routing_split_card(ui, snap);
            render_applications_card(ui, app, snap);
            render_history_card(ui, snap);
        }
    });

    render_add_game_dialog(ui, app, snap);

    if toggle_lang {
        app.toggle_language(ui);
    }
}

fn render_prerequisites(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    if snap.tunnel.state.is_active() {
        return;
    }
    let settings = &snap.persisted.settings;
    let needs_server = snap.persisted.servers.is_empty();
    let needs_datasets = settings.routing_mode == RoutingMode::Smart && !snap.datasets.ready;
    let needs_singbox = !snap.singbox_found;
    let needs_admin = settings.tunnel_mode.uses_tun() && !snap.elevated;

    if !(needs_server || needs_datasets || needs_singbox || needs_admin) {
        return;
    }

    card(ui, |ui| {
        card_header(ui, t!("prereq-title").to_string(), None, |_| {});
        if needs_singbox {
            ui.alert(t!("prereq-no-singbox")).danger();
        }
        if needs_admin {
            ui.alert(t!("prereq-no-admin")).warning();
        }
        if needs_server {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(12)
                .children(|ui| {
                    ui.text(t!("prereq-no-server")).text_sm();
                    if ui
                        .button(t!("dash-add-first-server"))
                        .icon(IconName::Plus)
                        .primary()
                        .small()
                        .clicked()
                    {
                        app.page = Page::Add;
                    }
                });
        }
        if needs_datasets {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(12)
                .children(|ui| {
                    ui.text(t!("prereq-no-datasets")).text_sm();
                    if ui
                        .button(t!("prereq-download-datasets"))
                        .icon(IconName::Download)
                        .primary()
                        .small()
                        .loading(app.is_busy("datasets"))
                        .clicked()
                    {
                        app.trigger_update_datasets();
                    }
                });
        }
    });
}

fn render_hero_card(
    ui: &mut Ui<'_>,
    app: &mut LoneShieldApp,
    snap: &AppSnapshot,
    is_simple: bool,
) {
    let tun = &snap.tunnel;
    let connected = tun.state == ConnectionState::Connected;
    let running = tun.state.is_active();
    let rtl = is_rtl();
    let active_server = snap
        .persisted
        .active_server_id
        .as_ref()
        .and_then(|id| snap.persisted.servers.iter().find(|s| &s.id == id));

    ui.column()
        .w_fill()
        .p(20)
        .gap(16)
        .bg_gradient(theme::hero_gradient(connected))
        .border(
            1,
            if connected {
                theme::SUCCESS.alpha(0.45)
            } else {
                theme::BORDER_STRONG
            },
        )
        .rounded_lg()
        .items_stretch()
        .children(|ui| {
            // Top status + primary CTA button row
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(16)
                .children(|ui| {
                    let draw_status = |ui: &mut Ui<'_>| {
                        ui.row().items_center().gap(14).children(|ui| {
                            let badge_color = state_color(tun.state);
                            let draw_orb = |ui: &mut Ui<'_>| {
                                ui.row()
                                    .w(48)
                                    .h(48)
                                    .rounded(999)
                                    .bg(badge_color.alpha(0.18))
                                    .border(2, badge_color)
                                    .items_center()
                                    .justify_center()
                                    .children(|ui| {
                                        ui.icon(if connected {
                                            IconName::ShieldCheck
                                        } else {
                                            IconName::Shield
                                        })
                                        .text_color(badge_color);
                                    });
                            };
                            let draw_info = |ui: &mut Ui<'_>| {
                                let info_col = ui.column().gap(4);
                                let info_col = if rtl {
                                    info_col.items_end()
                                } else {
                                    info_col.items_start()
                                };
                                info_col.children(|ui| {
                                    ui.row().items_center().gap(8).children(|ui| {
                                        ui.heading(state_label(tun.state)).font_bold();
                                        if tun.kill_switch_engaged {
                                            pill(ui, t!("dash-kill-switch-on").to_string(), theme::WARNING);
                                        }
                                        if tun.system_proxy_engaged {
                                            pill(ui, t!("dash-system-proxy-on").to_string(), theme::ROUTE_DIRECT);
                                        }
                                    });
                                    let subline = if running {
                                        format!("{} · {}", tun.server_name, tun.server_address)
                                    } else if snap.persisted.settings.auto_select_fastest
                                        && snap.persisted.servers.len() >= 2
                                    {
                                        t!("dash-auto-fastest").to_string()
                                    } else if let Some(s) = active_server {
                                        format!(
                                            "{} · {} · {}",
                                            s.name,
                                            s.protocol.protocol_label(),
                                            s.address_display()
                                        )
                                    } else {
                                        t!("dash-no-servers").to_string()
                                    };
                                    ui.text(&subline).text_sm().muted();
                                });
                            };
                            if rtl {
                                draw_info(ui);
                                draw_orb(ui);
                            } else {
                                draw_orb(ui);
                                draw_info(ui);
                            }
                        });
                    };

                    let mut draw_cta = |ui: &mut Ui<'_>| {
                        ui.row().items_center().gap(8).children(|ui| match tun.state {
                            ConnectionState::Connected => {
                                if ui
                                    .button(t!("action-disconnect"))
                                    .icon(IconName::Power)
                                    .danger()
                                    .large()
                                    .clicked()
                                {
                                    app.trigger_disconnect();
                                }
                            }
                            ConnectionState::Starting | ConnectionState::Reconnecting => {
                                if ui
                                    .button(t!("action-cancel"))
                                    .icon(IconName::Close)
                                    .outline()
                                    .large()
                                    .clicked()
                                {
                                    app.trigger_disconnect();
                                }
                            }
                            ConnectionState::Stopping => {
                                ui.button(t!("state-stopping"))
                                    .outline()
                                    .large()
                                    .loading(true)
                                    .disabled(true);
                            }
                            ConnectionState::Disconnected | ConnectionState::Error => {
                                let label = if tun.state == ConnectionState::Error {
                                    t!("action-retry")
                                } else {
                                    t!("action-connect")
                                };
                                let can_connect = snap.singbox_found
                                    && (active_server.is_some()
                                        || (snap.persisted.settings.auto_select_fastest
                                            && !snap.persisted.servers.is_empty()));
                                if ui
                                    .button(label)
                                    .icon(IconName::Power)
                                    .primary()
                                    .large()
                                    .disabled(!can_connect)
                                    .clicked()
                                {
                                    app.trigger_connect();
                                }
                            }
                        });
                    };

                    if rtl {
                        draw_cta(ui);
                        draw_status(ui);
                    } else {
                        draw_status(ui);
                        draw_cta(ui);
                    }
                });

            // 4-step live startup progress using CPUI 0.3.0 `Ui::steps`!
            if matches!(tun.state, ConnectionState::Starting | ConnectionState::Error)
                && (tun.start_step > 0 || tun.failed_step.is_some())
            {
                let cur = tun
                    .failed_step
                    .unwrap_or(tun.start_step)
                    .saturating_sub(1) as usize;
                let failed = tun.failed_step.map(|s| s.saturating_sub(1) as usize);
                ui.steps(cur).children(|s| {
                    let labels = [
                        t!("step-prepare").to_string(),
                        t!("step-start-core").to_string(),
                        t!("step-wait-api").to_string(),
                        t!("step-ready").to_string(),
                    ];
                    for (idx, lbl) in labels.iter().enumerate() {
                        let item = s.item(lbl);
                        if failed == Some(idx) {
                            item.failed(true);
                        }
                    }
                });
            }

            if let Some(err) = &tun.error {
                ui.alert(err).danger().title(t!("state-error"));
            }

            ui.separator();

            // Server selector + Tunnel Mode selector (VPN / Gaming / Proxy)
            if !is_simple {
                let mut mode = snap.persisted.settings.tunnel_mode;
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .gap(12)
                    .children(|ui| {
                        let mut mode_changed = false;
                        ui.row().disabled(running).children(|ui| {
                            mode_changed = ui.segmented(&mut mode).children(|g| {
                                g.item(TunnelMode::Vpn, t!("mode-vpn"));
                                g.item(TunnelMode::Gaming, t!("mode-gaming"));
                                g.item(TunnelMode::Proxy, t!("mode-proxy"));
                            });
                        });
                        if mode_changed {
                            app.update_settings(|s| s.tunnel_mode = mode);
                        }
                        let mode_desc = match mode {
                            TunnelMode::Vpn => t!("mode-vpn-desc"),
                            TunnelMode::Gaming => t!("mode-gaming-desc"),
                            TunnelMode::Proxy => t!("mode-proxy-desc"),
                        };
                        ui.text(mode_desc).text_sm().muted();
                    });
            }

            // Server picker row (supports 1-click live switching while connected + native urltest Auto mode!)
            if !snap.persisted.servers.is_empty() {
                const AUTO_KEY: &str = "__auto_fastest__";
                let transitioning = matches!(
                    tun.state,
                    ConnectionState::Starting
                        | ConnectionState::Stopping
                        | ConnectionState::Reconnecting
                );
                let mut options: Vec<(String, String)> = Vec::new();
                if snap.persisted.servers.len() >= 2 {
                    options.push((AUTO_KEY.to_string(), t!("dash-auto-fastest").to_string()));
                }
                for s in &snap.persisted.servers {
                    options.push((
                        s.id.clone(),
                        format!(
                            "{} · {} ({})",
                            s.name,
                            s.protocol.protocol_label(),
                            s.address_display()
                        ),
                    ));
                }
                let mut selected = if snap.persisted.settings.auto_select_fastest
                    && snap.persisted.servers.len() >= 2
                {
                    AUTO_KEY.to_string()
                } else {
                    snap.persisted
                        .active_server_id
                        .clone()
                        .unwrap_or_else(|| snap.persisted.servers[0].id.clone())
                };
                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(10)
                    .children(|ui| {
                        let sel = ui
                            .select(&mut selected, &options)
                            .disabled(transitioning)
                            .w_fill();
                        if sel.changed() {
                            if selected == AUTO_KEY {
                                app.trigger_set_auto_select(true);
                            } else {
                                app.trigger_switch_server(selected);
                            }
                        }
                        if ui
                            .button(t!("nav-add-connection"))
                            .icon(IconName::Plus)
                            .outline()
                            .clicked()
                        {
                            app.page = Page::Add;
                        }
                    });
            }

            // Proxy mode local endpoint panel
            if snap.persisted.settings.tunnel_mode == TunnelMode::Proxy {
                let endpoint = format!("127.0.0.1:{}", snap.persisted.settings.proxy_port);
                inset(ui, |ui| {
                    setting_row(
                        ui,
                        t!("dash-proxy-endpoint").to_string(),
                        Some(format!("SOCKS5 / HTTP: {endpoint}")),
                        |ui| {
                            if ui.button(t!("action-copy")).icon(IconName::Copy).small().clicked() {
                                ui.copy_text(&endpoint);
                                ui.toast(t!("action-copied"));
                            }
                        },
                    );
                });
            }

            // Gaming mode bypassed games panel (Advanced mode)
            if !is_simple && snap.persisted.settings.tunnel_mode == TunnelMode::Gaming {
                inset(ui, |ui| {
                    card_header(
                        ui,
                        t!("dash-games-title").to_string(),
                        Some(t!("dash-games-desc").to_string()),
                        |ui| {
                            if ui
                                .button(t!("dash-games-add"))
                                .icon(IconName::Plus)
                                .small()
                                .clicked()
                            {
                                app.refresh_running_apps();
                                ui.open_dialog("add-game");
                            }
                        },
                    );
                    if snap.persisted.settings.games.is_empty() {
                        ui.text(t!("dash-games-empty")).text_sm().muted();
                    } else {
                        let mut remove_game: Option<String> = None;
                        ui.flow().gap(8).children(|ui| {
                            for game in &snap.persisted.settings.games {
                                if ui.badge(game).closable().closed() {
                                    remove_game = Some(game.clone());
                                }
                            }
                        });
                        if let Some(g) = remove_game {
                            app.update_settings(|s| s.games.retain(|x| x != &g));
                        }
                    }
                });
            }
        });
}

fn render_failover_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    card(ui, |ui| {
        let mut enabled = snap.persisted.settings.auto_failover;
        setting_row(
            ui,
            t!("dash-failover-title").to_string(),
            Some(t!("dash-failover-desc").to_string()),
            |ui| {
                if ui.switch(&mut enabled, "").changed() {
                    app.update_settings(|s| s.auto_failover = enabled);
                }
            },
        );
    });
}

fn render_subscription_usage(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let active_sub_id = snap
        .persisted
        .active_server_id
        .as_ref()
        .and_then(|aid| snap.persisted.servers.iter().find(|s| &s.id == aid))
        .and_then(|s| s.subscription_id.as_ref());

    let sub = active_sub_id
        .and_then(|sid| snap.persisted.subscriptions.iter().find(|s| &s.id == sid))
        .or_else(|| snap.persisted.subscriptions.first());

    let Some(sub) = sub else {
        return;
    };
    if sub.total.is_none() && sub.upload.is_none() && sub.download.is_none() && sub.expire.is_none()
    {
        return;
    }

    let used = sub.used_bytes();
    card(ui, |ui| {
        card_header(
            ui,
            format!("{} · {}", t!("dash-sub-usage-title"), sub.name),
            None,
            |ui| {
                if sub.is_expired() {
                    pill(ui, t!("dash-sub-expired").to_string(), theme::DANGER);
                } else if sub.is_low_data() {
                    pill(ui, t!("dash-sub-low").to_string(), theme::WARNING);
                } else {
                    pill(ui, t!("dash-sub-active").to_string(), theme::SUCCESS);
                }
            },
        );

        match sub.total {
            Some(total) if total > 0 => {
                let frac = (used as f64 / total as f64).clamp(0.0, 1.0);
                ui.progress(Some(frac)).w_fill();
                ui.text(format!("{} / {}", format_bytes(used), format_bytes(total)))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
            }
            _ => {
                ui.text(format!(
                    "{} ({})",
                    format_bytes(used),
                    t!("dash-sub-unlimited")
                ))
                .text_sm()
                .muted();
            }
        }
    });
}

fn render_simple_routing_summary(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let (mode_title, mode_desc) = match snap.persisted.settings.routing_mode {
        RoutingMode::Smart => (t!("routing-smart"), t!("routing-smart-desc")),
        RoutingMode::Global => (t!("routing-global"), t!("routing-global-desc")),
    };
    card(ui, |ui| {
        card_header(ui, mode_title.to_string(), Some(mode_desc.to_string()), |ui| {
            if ui.button(t!("nav-settings")).outline().small().clicked() {
                app.page = Page::Settings;
            }
        });
    });
}

fn render_stats_row(ui: &mut Ui<'_>, app: &LoneShieldApp, snap: &AppSnapshot) {
    let tun = &snap.tunnel;
    let latency_str = match (tun.state == ConnectionState::Connected, tun.latency_ms) {
        (true, Some(ms)) => format!("{ms} ms"),
        (true, None) => t!("dash-checking").to_string(),
        _ => "—".to_string(),
    };
    let ip_str = app
        .public_ip
        .clone()
        .unwrap_or_else(|| "—".to_string());

    ui.grid(190).gap(12).children(|ui| {
        stat_card(
            ui,
            IconName::Zap,
            tun.latency_ms
                .map(theme::latency_color)
                .unwrap_or(theme::PRIMARY_HOVER),
            t!("dash-stat-latency").to_string(),
            latency_str,
        );
        stat_card(
            ui,
            IconName::Globe,
            theme::ROUTE_DIRECT,
            t!("dash-stat-ip").to_string(),
            ip_str,
        );
        stat_card(
            ui,
            IconName::ArrowUp,
            theme::SUCCESS,
            t!("dash-stat-upload").to_string(),
            format_speed(tun.up_speed_bps),
        );
        stat_card(
            ui,
            IconName::ArrowDown,
            theme::PRIMARY_HOVER,
            t!("dash-stat-download").to_string(),
            format_speed(tun.down_speed_bps),
        );
    });
}

fn render_routing_split_card(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let direct = snap.tunnel.direct_up_total + snap.tunnel.direct_down_total;
    let proxy = snap.tunnel.proxy_up_total + snap.tunnel.proxy_down_total;
    card(ui, |ui| {
        card_header(ui, t!("dash-routing-split").to_string(), None, |_| {});
        routing_split_bar(ui, direct, proxy);
    });
}

fn render_applications_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    card(ui, |ui| {
        card_header(ui, t!("dash-apps-title").to_string(), None, |_| {});
        if snap.tunnel.apps.is_empty() {
            ui.text(t!("dash-apps-empty")).text_sm().muted();
            return;
        }
        let mut pending_app_rule: Option<(String, Option<RuleAction>)> = None;
        let mut pending_site_rule: Option<(String, String, Option<RuleAction>)> = None;
        let mut toggle_expand: Option<String> = None;

        for item in &snap.tunnel.apps {
            let expanded = app.expanded_app.as_deref() == Some(item.process.as_str());
            ui.key(&item.process, |ui| {
                inset(ui, |ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(10)
                        .children(|ui| {
                            ui.row().items_center().gap(8).children(|ui| {
                                ui.text(&item.process).font_semibold().mono();
                                if item.direct_bytes > 0 {
                                    pill(
                                        ui,
                                        format!(
                                            "{}: {}",
                                            t!("dash-direct-label"),
                                            format_bytes(item.direct_bytes)
                                        ),
                                        theme::ROUTE_DIRECT,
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
                                        theme::ROUTE_PROXY,
                                    );
                                }
                            });
                            ui.row().items_center().gap(6).children(|ui| {
                                if !item.hosts.is_empty() {
                                    if ui
                                        .button(t!("dash-apps-sites", count = item.hosts.len()))
                                        .ghost()
                                        .small()
                                        .clicked()
                                    {
                                        toggle_expand = Some(item.process.clone());
                                    }
                                }
                                if ui.button(t!("dash-always-direct")).outline().small().clicked() {
                                    pending_app_rule =
                                        Some((item.process.clone(), Some(RuleAction::Direct)));
                                }
                                if ui.button(t!("dash-always-proxy")).outline().small().clicked() {
                                    pending_app_rule =
                                        Some((item.process.clone(), Some(RuleAction::Proxy)));
                                }
                                if ui.button(t!("dash-reset-rule")).ghost().small().clicked() {
                                    pending_app_rule = Some((item.process.clone(), None));
                                }
                            });
                        });

                    if expanded && !item.hosts.is_empty() {
                        ui.separator();
                        let col_direct = t!("dash-direct-label").to_string();
                        let col_proxy = t!("dash-proxy-label").to_string();
                        let col_actions = t!("servers-col-actions").to_string();
                        let cols = [
                            TableColumn::new("Host").w(260),
                            TableColumn::new(&col_direct).w(110),
                            TableColumn::new(&col_proxy).w(110),
                            TableColumn::new(&col_actions).w_fill(),
                        ];
                        ui.table(&cols, item.hosts.len()).show(|row, idx| {
                            let h = &item.hosts[idx];
                            row.text(&h.host);
                            row.text(format_bytes(h.direct_bytes));
                            row.text(format_bytes(h.proxy_bytes));
                            row.cell(|ui| {
                                ui.row().gap(4).children(|ui| {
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
                                    if ui.button(t!("dash-reset-rule")).ghost().small().clicked() {
                                        pending_site_rule =
                                            Some((item.process.clone(), h.host.clone(), None));
                                    }
                                });
                            });
                        });
                    }
                });
            });
        }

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
                    ui.toast(t!("action-save"));
                }
                Err(e) => {
                    ui.toast(e);
                }
            }
        }
        if let Some((exe, host, action)) = pending_site_rule {
            match app.ctrl.set_site_for_app_rule(&exe, &host, action) {
                Ok(()) => {
                    ui.toast(t!("action-save"));
                }
                Err(e) => {
                    ui.toast(e);
                }
            }
        }
    });
}

fn render_history_card(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    card(ui, |ui| {
        card_header(ui, t!("dash-history-title").to_string(), None, |_| {});
        seven_day_chart(ui, &snap.persisted.traffic_history);
    });
}

fn render_add_game_dialog(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let mut add_exe: Option<String> = None;
    let running_apps = app.running_apps.clone();
    let existing = snap.persisted.settings.games.clone();

    ui.dialog("add-game")
        .title(t!("dash-games-add"))
        .children(|ui| {
            ui.column().w(440).gap(12).children(|ui| {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text_input(&mut app.new_game_input)
                        .placeholder(t!("dash-games-placeholder"))
                        .w_fill();
                    if ui
                        .button(t!("action-add"))
                        .primary()
                        .disabled(app.new_game_input.trim().is_empty())
                        .clicked()
                    {
                        add_exe = Some(app.new_game_input.clone());
                    }
                });

                if !running_apps.is_empty() {
                    ui.text(t!("dash-games-running")).text_sm().muted();
                    ui.scroll().w_fill().h(180).children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            for ra in &running_apps {
                                let already = existing.iter().any(|g| g == &ra.exe);
                                ui.row()
                                    .w_fill()
                                    .items_center()
                                    .justify_between()
                                    .p(6)
                                    .bg(theme::SURFACE_ELEVATED)
                                    .rounded_md()
                                    .children(|ui| {
                                        ui.column().gap(2).children(|ui| {
                                            ui.text(&ra.exe).font_medium().mono();
                                            ui.text(&ra.title).text_sm().muted();
                                        });
                                        if ui
                                            .button(t!("action-add"))
                                            .small()
                                            .outline()
                                            .disabled(already)
                                            .clicked()
                                        {
                                            add_exe = Some(ra.exe.clone());
                                        }
                                    });
                            }
                        });
                    });
                }

                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(t!("action-close")).outline().clicked() {
                        ui.close_dialog("add-game");
                    }
                });
            });
        });

    if let Some(raw) = add_exe {
        match crate::state::normalize_program_name(&raw) {
            Ok(exe) => {
                app.update_settings(|s| {
                    if !s.games.contains(&exe) {
                        s.games.push(exe);
                    }
                });
                app.new_game_input.clear();
            }
            Err(e) => {
                ui.toast(e);
            }
        }
    }
}
