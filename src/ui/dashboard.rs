//! LoneShield v2.0 Home Bento Dashboard:
//! Centerpiece tactile Power Shield Orb, Quick Control Tiles, Live Speed Sparkline,
//! Traffic Split Donut Ring, 7-day history, and Active Applications split-routing controls.

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::{now_ms, RoutingMode, RuleAction, TunnelMode};
use crate::ui::components::{
    card, card_header, inset, mini_kpi, page_container, pill, power_shield_orb, setting_row,
    seven_day_chart, speed_sparkline_canvas, split_donut_ring, state_color, state_label,
};
use crate::ui::locale::{format_bytes, format_speed, is_rtl};
use crate::ui::{theme, LoneShieldApp, Page, ToolTab};
use cpui::{t, IconName, TableColumn, Ui};

pub fn render_home(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let rtl = is_rtl();

    page_container(ui, |ui| {
        // Prerequisite alert bar when disconnected and a core dependency is missing
        render_prerequisites(ui, app, snap);

        // TOP HERO BENTO ROW: Power Shield Orb Card (340px) + Quick Controls & Live Sparkline (fill)
        ui.row()
            .w_fill()
            .gap(16)
            .items_stretch()
            .children(|ui| {
                if rtl {
                    ui.column().w_fill().gap(16).items_stretch().children(|ui| {
                        render_quick_controls_card(ui, app, snap);
                        render_telemetry_sparkline_card(ui, app, snap);
                    });
                    render_power_orb_card(ui, app, snap);
                } else {
                    render_power_orb_card(ui, app, snap);
                    ui.column().w_fill().gap(16).items_stretch().children(|ui| {
                        render_quick_controls_card(ui, app, snap);
                        render_telemetry_sparkline_card(ui, app, snap);
                    });
                }
            });

        // BOTTOM BENTO ROW: Split Donut & 7-day History (340px) + Active Applications (fill)
        ui.row()
            .w_fill()
            .gap(16)
            .items_stretch()
            .children(|ui| {
                if rtl {
                    render_applications_card(ui, app, snap);
                    render_split_and_history_column(ui, snap);
                } else {
                    render_split_and_history_column(ui, snap);
                    render_applications_card(ui, app, snap);
                }
            });
    });

    render_add_game_dialog(ui, app, snap);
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
                        app.add_feedback = None;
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

fn render_power_orb_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let tun = &snap.tunnel;
    let connected = tun.state == ConnectionState::Connected;
    let running = tun.state.is_active();
    let active_server = snap
        .persisted
        .active_server_id
        .as_ref()
        .and_then(|id| snap.persisted.servers.iter().find(|s| &s.id == id));

    let can_connect = snap.singbox_found
        && (active_server.is_some()
            || (snap.persisted.settings.auto_select_fastest && !snap.persisted.servers.is_empty()));
    let can_interact = match tun.state {
        ConnectionState::Connected | ConnectionState::Starting | ConnectionState::Reconnecting => {
            true
        }
        ConnectionState::Stopping => false,
        ConnectionState::Disconnected | ConnectionState::Error => can_connect,
    };

    let orb_aria = match tun.state {
        ConnectionState::Connected => t!("action-disconnect").to_string(),
        ConnectionState::Starting | ConnectionState::Reconnecting => t!("action-cancel").to_string(),
        ConnectionState::Stopping => t!("state-stopping").to_string(),
        ConnectionState::Error => t!("action-retry").to_string(),
        ConnectionState::Disconnected => t!("action-connect").to_string(),
    };

    ui.column()
        .w(340)
        .p(20)
        .gap(14)
        .bg_gradient(theme::hero_gradient(connected))
        .border(
            1,
            if connected {
                pal.success.alpha(0.50)
            } else {
                pal.border_strong
            },
        )
        .rounded_lg()
        .items_center()
        .children(|ui| {
            // Top active shield status badges
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(6)
                .children(|ui| {
                    pill(ui, state_label(tun.state), state_color(tun.state));
                    ui.row().items_center().gap(6).children(|ui| {
                        if tun.kill_switch_engaged {
                            pill(ui, t!("dash-kill-switch-short").to_string(), pal.warning);
                        }
                        if tun.lan_firewall_open {
                            pill(ui, "LAN".to_string(), pal.route_direct);
                        }
                    });
                });

            // Tactile clickable Power Shield Orb centerpiece
            let orb_resp = power_shield_orb(ui, tun.state, can_interact, &orb_aria);
            if orb_resp.clicked() && can_interact {
                match tun.state {
                    ConnectionState::Connected
                    | ConnectionState::Starting
                    | ConnectionState::Reconnecting => app.trigger_disconnect(),
                    ConnectionState::Disconnected | ConnectionState::Error => app.trigger_connect(),
                    ConnectionState::Stopping => {}
                }
            }

            // Active server / status caption + uptime or hotkey hint
            ui.column().w_fill().gap(4).items_center().children(|ui| {
                let headline = if running {
                    tun.server_name.clone()
                } else if snap.persisted.settings.auto_select_fastest
                    && snap.persisted.servers.len() >= 2
                {
                    t!("dash-auto-fastest").to_string()
                } else if let Some(s) = active_server {
                    s.name.clone()
                } else {
                    t!("dash-no-servers-short").to_string()
                };
                ui.heading(&headline).font_bold();

                let sub = if connected {
                    if let Some(started) = tun.connected_at_ms {
                        let secs = now_ms().saturating_sub(started) / 1000;
                        format!(
                            "{} · {:02}:{:02}:{:02}",
                            tun.server_address,
                            secs / 3600,
                            (secs % 3600) / 60,
                            secs % 60
                        )
                    } else {
                        tun.server_address.clone()
                    }
                } else if let Some(s) = active_server {
                    format!("{} · {}", s.protocol.protocol_label(), s.address_display())
                } else {
                    t!("dash-orb-hint").to_string()
                };
                ui.text(&sub).text_sm().muted().tabular_nums(true);
            });

            // 4-step live startup progress during Starting/Error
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
                ui.alert(err).danger();
            }

            ui.separator();

            // Tunnel Mode 3-way pill selector (VPN / Gaming / Proxy)
            let mut mode = snap.persisted.settings.tunnel_mode;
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

fn render_quick_controls_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let tun = &snap.tunnel;
    let running = tun.state.is_active();
    let transitioning = matches!(
        tun.state,
        ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
    );
    let s = &snap.persisted.settings;
    let rtl = is_rtl();

    card(ui, |ui| {
        // Server Switcher row (works live while connected + Auto Fastest!)
        card_header(
            ui,
            t!("dash-select-server").to_string(),
            None,
            |ui| {
                if ui
                    .button(t!("nav-add-connection"))
                    .icon(IconName::Plus)
                    .primary()
                    .small()
                    .clicked()
                {
                    app.add_feedback = None;
                    app.page = Page::Add;
                }
            },
        );

        if snap.persisted.servers.is_empty() {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(12)
                .children(|ui| {
                    ui.text(t!("dash-no-servers")).text_sm().muted();
                    if ui
                        .button(t!("dash-add-first-server"))
                        .icon(IconName::Plus)
                        .primary()
                        .small()
                        .clicked()
                    {
                        app.add_feedback = None;
                        app.page = Page::Add;
                    }
                });
        } else {
            const AUTO_KEY: &str = "__auto_fastest__";
            let mut options: Vec<(String, String)> = Vec::new();
            if snap.persisted.servers.len() >= 2 {
                options.push((AUTO_KEY.to_string(), t!("dash-auto-fastest").to_string()));
            }
            for srv in &snap.persisted.servers {
                options.push((
                    srv.id.clone(),
                    format!(
                        "{} · {} ({})",
                        srv.name,
                        srv.protocol.protocol_label(),
                        srv.address_display()
                    ),
                ));
            }
            let mut selected = if s.auto_select_fastest && snap.persisted.servers.len() >= 2 {
                AUTO_KEY.to_string()
            } else {
                snap.persisted
                    .active_server_id
                    .clone()
                    .unwrap_or_else(|| snap.persisted.servers[0].id.clone())
            };
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                if ui
                    .select(&mut selected, &options)
                    .disabled(transitioning)
                    .w_fill()
                    .changed()
                {
                    if selected == AUTO_KEY {
                        app.trigger_set_auto_select(true);
                    } else {
                        app.trigger_switch_server(selected);
                    }
                }
                if ui
                    .button(t!("nav-servers"))
                    .icon(IconName::Server)
                    .outline()
                    .clicked()
                {
                    app.page = Page::Servers;
                }
            });
        }

        // 4 Compact Tactile Quick-Control Tiles (2x2 Bento mini-grid)
        ui.grid(240).gap(10).children(|ui| {
            // 1. Routing Mode quick switch (Smart Iran Direct <-> Global)
            inset(ui, |ui| {
                let is_smart = s.routing_mode == RoutingMode::Smart;
                let mut smart_toggle = is_smart;
                let title = if is_smart {
                    t!("routing-smart").to_string()
                } else {
                    t!("routing-global").to_string()
                };
                setting_row(ui, title, None, |ui| {
                    if ui.switch(&mut smart_toggle, "").disabled(running).changed() {
                        app.update_settings(|cfg| {
                            cfg.routing_mode = if smart_toggle {
                                RoutingMode::Smart
                            } else {
                                RoutingMode::Global
                            };
                        });
                    }
                });
            });

            // 2. Auto-Failover quick switch
            inset(ui, |ui| {
                let mut failover = s.auto_failover;
                setting_row(ui, t!("dash-failover-title").to_string(), None, |ui| {
                    if ui.switch(&mut failover, "").changed() {
                        app.update_settings(|cfg| cfg.auto_failover = failover);
                    }
                });
            });

            // 3. Kill Switch quick toggle
            inset(ui, |ui| {
                let mut ks = s.kill_switch;
                setting_row(ui, t!("dash-kill-switch-short").to_string(), None, |ui| {
                    if ui.switch(&mut ks, "").disabled(!snap.elevated).changed() {
                        app.update_settings(|cfg| cfg.kill_switch = ks);
                    }
                });
            });

            // 4. LAN Sharing shortcut tile
            inset(ui, |ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .gap(8)
                    .children(|ui| {
                        let draw_lbl = |ui: &mut Ui<'_>| {
                            ui.row().items_center().gap(6).children(|ui| {
                                ui.icon(IconName::Wifi).text_color(if s.lan_share {
                                    pal.success
                                } else {
                                    pal.text_faint
                                });
                                ui.text(t!("nav-sharing")).font_medium();
                            });
                        };
                        let mut draw_btn = |ui: &mut Ui<'_>| {
                            if ui
                                .button(if s.lan_share {
                                    t!("dash-lan-on")
                                } else {
                                    t!("dash-lan-setup")
                                })
                                .outline()
                                .small()
                                .clicked()
                            {
                                app.tool_tab = ToolTab::Sharing;
                                app.page = Page::Tools;
                            }
                        };
                        if rtl {
                            draw_btn(ui);
                            draw_lbl(ui);
                        } else {
                            draw_lbl(ui);
                            draw_btn(ui);
                        }
                    });
            });
        });

        // Proxy Mode endpoint bar (when in Proxy mode)
        if s.tunnel_mode == TunnelMode::Proxy {
            let endpoint = format!("127.0.0.1:{}", s.proxy_port);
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

        // Gaming Mode bypassed games bar (when in Gaming mode)
        if s.tunnel_mode == TunnelMode::Gaming {
            inset(ui, |ui| {
                card_header(
                    ui,
                    t!("dash-games-title").to_string(),
                    None,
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
                if s.games.is_empty() {
                    ui.text(t!("dash-games-empty")).text_sm().muted();
                } else {
                    let mut remove_game: Option<String> = None;
                    ui.flow().gap(6).children(|ui| {
                        for game in &s.games {
                            if ui.badge(game).closable().closed() {
                                remove_game = Some(game.clone());
                            }
                        }
                    });
                    if let Some(g) = remove_game {
                        app.update_settings(|cfg| cfg.games.retain(|x| x != &g));
                    }
                }
            });
        }
    });
}

fn render_telemetry_sparkline_card(ui: &mut Ui<'_>, app: &LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let tun = &snap.tunnel;
    let latency_str = match (tun.state == ConnectionState::Connected, tun.latency_ms) {
        (true, Some(ms)) => format!("{ms} ms"),
        (true, None) => t!("dash-checking").to_string(),
        _ => "—".to_string(),
    };
    let ip_str = app.public_ip.clone().unwrap_or_else(|| "—".to_string());

    card(ui, |ui| {
        card_header(
            ui,
            t!("dash-live-speed").to_string(),
            None,
            |ui| {
                pill(
                    ui,
                    format!("↓ {}", format_speed(tun.down_speed_bps)),
                    pal.route_proxy,
                );
                pill(
                    ui,
                    format!("↑ {}", format_speed(tun.up_speed_bps)),
                    pal.success,
                );
            },
        );

        let down_slice: Vec<u64> = app.speed_down_history.iter().copied().collect();
        let up_slice: Vec<u64> = app.speed_up_history.iter().copied().collect();
        speed_sparkline_canvas(ui, &down_slice, &up_slice);

        ui.grid(145).gap(10).children(|ui| {
            mini_kpi(
                ui,
                IconName::ArrowDown,
                pal.route_proxy,
                t!("dash-stat-download").to_string(),
                format_speed(tun.down_speed_bps),
            );
            mini_kpi(
                ui,
                IconName::ArrowUp,
                pal.success,
                t!("dash-stat-upload").to_string(),
                format_speed(tun.up_speed_bps),
            );
            mini_kpi(
                ui,
                IconName::Zap,
                tun.latency_ms
                    .map(theme::latency_color)
                    .unwrap_or(pal.primary_hover),
                t!("dash-stat-latency").to_string(),
                latency_str,
            );
            mini_kpi(
                ui,
                IconName::Globe,
                pal.route_direct,
                t!("dash-stat-ip").to_string(),
                ip_str,
            );
        });
    });
}

fn render_split_and_history_column(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let pal = theme::palette();
    let direct = snap.tunnel.direct_up_total + snap.tunnel.direct_down_total;
    let proxy = snap.tunnel.proxy_up_total + snap.tunnel.proxy_down_total;
    let rtl = is_rtl();

    ui.column().w(340).gap(16).items_stretch().children(|ui| {
        // Routing Split Donut Card
        card(ui, |ui| {
            card_header(ui, t!("dash-routing-split").to_string(), None, |_| {});
            ui.row().w_fill().items_center().gap(16).children(|ui| {
                let draw_legend = |ui: &mut Ui<'_>| {
                    let col = ui.column().w_fill().gap(8);
                    let col = if rtl { col.items_end() } else { col.items_start() };
                    col.children(|ui| {
                        pill(
                            ui,
                            format!("{}: {}", t!("dash-proxy-label"), format_bytes(proxy)),
                            pal.route_proxy,
                        );
                        pill(
                            ui,
                            format!("{}: {}", t!("dash-direct-label"), format_bytes(direct)),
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

            // Active Subscription Data Meter (compact inline inside same column)
            render_subscription_meter_inline(ui, snap);
        });

        // Last 7 days stacked bar chart
        card(ui, |ui| {
            card_header(ui, t!("dash-history-title").to_string(), None, |_| {});
            seven_day_chart(ui, &snap.persisted.traffic_history);
        });
    });
}

fn render_subscription_meter_inline(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let pal = theme::palette();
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
    ui.separator();
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(8)
        .children(|ui| {
            ui.text(&sub.name).text_sm().font_semibold();
            if sub.is_expired() {
                pill(ui, t!("dash-sub-expired").to_string(), pal.danger);
            } else if sub.is_low_data() {
                pill(ui, t!("dash-sub-low").to_string(), pal.warning);
            } else {
                pill(ui, t!("dash-sub-active").to_string(), pal.success);
            }
        });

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
            ui.text(format!("{} ({})", format_bytes(used), t!("dash-sub-unlimited")))
                .text_sm()
                .muted();
        }
    }
}

fn render_applications_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    card(ui, |ui| {
        card_header(
            ui,
            t!("dash-apps-title").to_string(),
            None,
            |ui| {
                if snap.tunnel.open_connections > 0 {
                    pill(
                        ui,
                        format!("{} {}", snap.tunnel.open_connections, t!("logs-open")),
                        pal.primary_hover,
                    );
                }
            },
        );
        if snap.tunnel.apps.is_empty() {
            ui.column()
                .w_fill()
                .py(28)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui.icon(IconName::Layers).text_color(pal.text_faint);
                    ui.text(t!("dash-apps-empty")).text_sm().muted();
                });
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
                            ui.row().items_center().gap(6).children(|ui| {
                                if !item.hosts.is_empty()
                                    && ui
                                        .button(t!("dash-apps-sites", count = item.hosts.len()))
                                        .ghost()
                                        .small()
                                        .clicked()
                                {
                                    toggle_expand = Some(item.process.clone());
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
                            TableColumn::new("Host").w(210),
                            TableColumn::new(&col_direct).w(96),
                            TableColumn::new(&col_proxy).w(96),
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

fn render_add_game_dialog(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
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
                                    .bg(pal.surface_elevated)
                                    .rounded_sm()
                                    .children(|ui| {
                                        ui.column().gap(1).children(|ui| {
                                            ui.text(&ra.title).text_sm().font_medium();
                                            ui.text(&ra.exe).text_sm().mono().muted();
                                        });
                                        if ui
                                            .button(t!("action-add"))
                                            .outline()
                                            .small()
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
                    if !s.games.iter().any(|g| g == &exe) {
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
