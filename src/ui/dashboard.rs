//! LoneShield v2.1 Static Home Bento Dashboard:
//! Zero outer page scroll — Power Shield Orb, Routing Split Donut, 7-Day Traffic chart,
//! Quick Controls, Live Throughput Sparkline, and Active Applications (with internal scroll only)
//! all fit cleanly and symmetrically from 1160×760 up to 1920×1080+.

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::{now_ms, RoutingMode, RuleAction, RuleKind, TunnelMode};
use crate::ui::components::{
    card, card_fill, card_header, inset, mini_kpi, pill, power_shield_orb, reconnect_banner,
    rtl_dialog_actions, setting_row, seven_day_chart, speed_sparkline_canvas, split_donut_ring,
    state_color, state_label, static_page,
};
use crate::ui::flags::{
    clean_server_label, country_flag_canvas, extract_country_and_clean_name,
};
use crate::ui::locale::{format_bytes, format_speed, is_rtl};
use crate::ui::{theme, LoneShieldApp, Page, ToolTab};
use cpui::{t, Align, IconName, Key, TableColumn, Ui};

pub fn render_home(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let rtl = is_rtl();

    static_page(ui, |ui| {
        render_prerequisites(ui, app, snap);

        if snap.config_diverged {
            let busy = app.is_tunnel_busy();
            reconnect_banner(ui, t!("reconnect-apply-banner"), busy, || {
                app.trigger_connect();
            });
        }

        // Full-height 2-Column Static Bento Workspace
        ui.row()
            .fill()
            .gap(12)
            .items_stretch()
            .children(|ui| {
                let draw_sidebar = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.column()
                        .w(320)
                        .h_fill()
                        .gap(10)
                        .items_stretch()
                        .children(|ui| {
                            render_power_orb_card(ui, app, snap);
                            render_traffic_summary_card(ui, snap);
                        });
                };

                let draw_main = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.column()
                        .fill()
                        .gap(10)
                        .items_stretch()
                        .children(|ui| {
                            render_quick_controls_card(ui, app, snap);
                            render_telemetry_sparkline_card(ui, app, snap);
                            render_applications_card(ui, app, snap);
                        });
                };

                if rtl {
                    draw_main(ui, app);
                    draw_sidebar(ui, app);
                } else {
                    draw_sidebar(ui, app);
                    draw_main(ui, app);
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

    let rtl = is_rtl();
    card(ui, |ui| {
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
                    let mut go_add = false;
                    let draw_txt = |ui: &mut Ui<'_>| {
                        ui.text(t!("prereq-no-server")).text_sm();
                    };
                    let mut draw_btn = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("dash-add-first-server"))
                            .icon(IconName::Plus)
                            .primary()
                            .small()
                            .clicked()
                        {
                            go_add = true;
                        }
                    };
                    if rtl {
                        draw_btn(ui);
                        draw_txt(ui);
                    } else {
                        draw_txt(ui);
                        draw_btn(ui);
                    }
                    if go_add {
                        app.open_add_page(Page::Home);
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
                    let mut do_dl = false;
                    let busy_ds = app.is_busy("datasets");
                    let draw_txt = |ui: &mut Ui<'_>| {
                        ui.text(t!("prereq-no-datasets")).text_sm();
                    };
                    let mut draw_btn = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("prereq-download-datasets"))
                            .icon(IconName::Download)
                            .primary()
                            .small()
                            .loading(busy_ds)
                            .clicked()
                        {
                            do_dl = true;
                        }
                    };
                    if rtl {
                        draw_btn(ui);
                        draw_txt(ui);
                    } else {
                        draw_txt(ui);
                        draw_btn(ui);
                    }
                    if do_dl {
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

    let primary_action_label = match tun.state {
        ConnectionState::Connected => t!("action-disconnect").to_string(),
        ConnectionState::Starting | ConnectionState::Reconnecting => t!("action-cancel").to_string(),
        ConnectionState::Stopping => t!("state-stopping").to_string(),
        ConnectionState::Error => t!("action-retry").to_string(),
        ConnectionState::Disconnected => t!("action-connect").to_string(),
    };

    let mut trigger_toggle = false;

    ui.column()
        .w_fill()
        .p(12)
        .gap(6)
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
                    ui.row().items_center().gap(4).children(|ui| {
                        if tun.kill_switch_engaged {
                            pill(ui, t!("dash-kill-switch-short").to_string(), pal.warning);
                        }
                        if tun.system_proxy_engaged {
                            pill(
                                ui,
                                t!("dash-system-proxy-on").to_string(),
                                pal.route_direct,
                            );
                        }
                        if tun.lan_firewall_open {
                            pill(ui, "LAN".to_string(), pal.route_direct);
                        }
                    });
                });

            // Tactile clickable + keyboard-accessible Power Shield Orb centerpiece
            let orb_resp = power_shield_orb(ui, tun.state, can_interact, &primary_action_label);
            let orb_activated = orb_resp.clicked()
                || ui.key_pressed_on(&orb_resp, Key::Space)
                || ui.key_pressed_on(&orb_resp, Key::Enter);
            if orb_activated && can_interact {
                trigger_toggle = true;
            }

            // Explicit Connect / Disconnect button
            let act_icon = if connected {
                IconName::Power
            } else if matches!(
                tun.state,
                ConnectionState::Starting | ConnectionState::Reconnecting
            ) {
                IconName::Close
            } else if tun.state == ConnectionState::Error {
                IconName::Refresh
            } else {
                IconName::ShieldCheck
            };
            let btn = ui
                .button(&primary_action_label)
                .icon(act_icon)
                .small()
                .disabled(!can_interact)
                .loading(
                    tun.state == ConnectionState::Stopping
                        || (app.is_tunnel_busy()
                            && matches!(
                                tun.state,
                                ConnectionState::Starting | ConnectionState::Reconnecting
                            )),
                );
            let btn_resp = if connected {
                btn.danger()
            } else if matches!(
                tun.state,
                ConnectionState::Starting | ConnectionState::Reconnecting
            ) {
                btn.outline()
            } else {
                btn.primary()
            };
            if btn_resp.clicked() && can_interact {
                trigger_toggle = true;
            }

            // Active server with crisp vector country flag + uptime subtitle
            ui.column().w_fill().gap(3).items_center().children(|ui| {
                let raw_name = if running {
                    if tun.auto_select_active {
                        None
                    } else {
                        Some(tun.server_name.as_str())
                    }
                } else if snap.persisted.settings.auto_select_fastest
                    && snap.persisted.servers.len() >= 2
                {
                    None
                } else {
                    active_server.map(|s| s.name.as_str())
                };

                let (flag_code, headline) = match raw_name {
                    Some(raw) => extract_country_and_clean_name(raw),
                    None if (running && tun.auto_select_active)
                        || (snap.persisted.settings.auto_select_fastest
                            && snap.persisted.servers.len() >= 2) =>
                    {
                        (None, t!("dash-auto-fastest").to_string())
                    }
                    None => (None, t!("dash-no-servers-short").to_string()),
                };

                ui.row().items_center().gap(7).children(|ui| {
                    if let Some(cc) = &flag_code {
                        country_flag_canvas(ui, cc);
                    }
                    ui.heading(&headline).text_size(16).font_bold().truncate();
                });

                let sub = if connected {
                    let addr_part = if tun.auto_select_active {
                        t!("dash-auto-servers", count = tun.urltest_count).to_string()
                    } else {
                        tun.server_address.clone()
                    };
                    if let Some(started) = tun.connected_at_ms {
                        let secs = now_ms().saturating_sub(started) / 1000;
                        format!(
                            "{addr_part} · {:02}:{:02}:{:02}",
                            secs / 3600,
                            (secs % 3600) / 60,
                            secs % 60
                        )
                    } else {
                        addr_part
                    }
                } else if let Some(s) = active_server {
                    format!("{} · {}", s.protocol.protocol_label(), s.address_display())
                } else {
                    t!("dash-orb-hint").to_string()
                };
                ui.text(&sub)
                    .text_sm()
                    .muted()
                    .tabular_nums(true)
                    .text_align(Align::Center)
                    .truncate();
            });

            if matches!(tun.state, ConnectionState::Starting | ConnectionState::Error)
                && (tun.start_step > 0 || tun.failed_step.is_some())
            {
                let cur = tun
                    .failed_step
                    .unwrap_or(tun.start_step)
                    .saturating_sub(1) as usize;
                let failed = tun.failed_step.map(|s| s.saturating_sub(1) as usize);
                ui.steps(cur).vertical().children(|s| {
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

            // Tunnel Mode 3-way pill selector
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
            ui.text(mode_desc)
                .text_sm()
                .muted()
                .text_align(Align::Center)
                .truncate();
        });

    if trigger_toggle {
        match tun.state {
            ConnectionState::Connected
            | ConnectionState::Starting
            | ConnectionState::Reconnecting => app.trigger_disconnect(),
            ConnectionState::Disconnected | ConnectionState::Error => app.trigger_connect(),
            ConnectionState::Stopping => {}
        }
    }
}

fn render_traffic_summary_card(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let pal = theme::palette();
    let direct = snap.tunnel.direct_up_total + snap.tunnel.direct_down_total;
    let proxy = snap.tunnel.proxy_up_total + snap.tunnel.proxy_down_total;
    let rtl = is_rtl();

    // Unified Traffic Split + Subscription Meter + 7-Day History Card (stretches cleanly to bottom!)
    ui.column()
        .fill()
        .p(12)
        .gap(7)
        .bg(pal.surface)
        .border(1, pal.border)
        .rounded_lg()
        .items_stretch()
        .children(|ui| {
            card_header(ui, t!("dash-routing-split").to_string(), None, |_| {});
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                let draw_legend = |ui: &mut Ui<'_>| {
                    let col = ui.column().w_fill().gap(5);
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

            render_subscription_meter_inline(ui, snap);

            ui.separator();

            card_header(ui, t!("dash-history-title").to_string(), None, |_| {});
            seven_day_chart(ui, &snap.persisted.traffic_history);
        });
}

fn render_subscription_meter_inline(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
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
    let usage_txt = match sub.total {
        Some(total) if total > 0 => format!("{} / {}", format_bytes(used), format_bytes(total)),
        _ => format!("{} ({})", format_bytes(used), t!("dash-sub-unlimited")),
    };
    ui.separator();
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(6)
        .children(|ui| {
            let draw_name = |ui: &mut Ui<'_>| {
                ui.text(&sub.name).text_sm().font_semibold().truncate();
            };
            let draw_right = |ui: &mut Ui<'_>| {
                ui.row().items_center().gap(5).children(|ui| {
                    ui.text(&usage_txt)
                        .text_sm()
                        .muted()
                        .tabular_nums(true)
                        .truncate();
                    if sub.is_expired() {
                        pill(ui, t!("dash-sub-expired").to_string(), pal.danger);
                    } else if sub.is_low_data() {
                        pill(ui, t!("dash-sub-low").to_string(), pal.warning);
                    } else {
                        pill(ui, t!("dash-sub-active").to_string(), pal.success);
                    }
                });
            };
            if rtl {
                draw_right(ui);
                draw_name(ui);
            } else {
                draw_name(ui);
                draw_right(ui);
            }
        });

    if let Some(total) = sub.total.filter(|&t| t > 0) {
        let frac = (used as f64 / total as f64).clamp(0.0, 1.0);
        ui.progress(Some(frac)).w_fill();
    }
}

fn render_quick_controls_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let tun = &snap.tunnel;
    let running = tun.state.is_active();
    let transitioning = app.is_tunnel_busy()
        || matches!(
            tun.state,
            ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
        );
    let s = &snap.persisted.settings;
    let rtl = is_rtl();

    card(ui, |ui| {
        let mut open_add = false;
        card_header(ui, t!("dash-select-server").to_string(), None, |ui| {
            if transitioning && running {
                pill(ui, t!("dash-switching").to_string(), pal.warning);
            }
            if ui
                .button(t!("nav-add-connection"))
                .icon(IconName::Plus)
                .primary()
                .small()
                .clicked()
            {
                open_add = true;
            }
        });
        if open_add {
            app.open_add_page(Page::Home);
        }

        if snap.persisted.servers.is_empty() {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(12)
                .children(|ui| {
                    let mut go_add = false;
                    let draw_txt = |ui: &mut Ui<'_>| {
                        ui.text(t!("dash-no-servers")).text_sm().muted();
                    };
                    let mut draw_btn = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("dash-add-first-server"))
                            .icon(IconName::Plus)
                            .primary()
                            .small()
                            .clicked()
                        {
                            go_add = true;
                        }
                    };
                    if rtl {
                        draw_btn(ui);
                        draw_txt(ui);
                    } else {
                        draw_txt(ui);
                        draw_btn(ui);
                    }
                    if go_add {
                        app.open_add_page(Page::Home);
                    }
                });
        } else {
            const AUTO_KEY: &str = "__auto_fastest__";
            let mut options: Vec<(String, String)> = Vec::new();
            if snap.persisted.servers.len() >= 2 {
                options.push((AUTO_KEY.to_string(), t!("dash-auto-fastest").to_string()));
            }
            for srv in &snap.persisted.servers {
                let clean = clean_server_label(&srv.name);
                options.push((
                    srv.id.clone(),
                    format!(
                        "{} · {} ({})",
                        clean,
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

        // Symmetrical 2x2 Quick-Control Tiles using exact 50/50 stretched rows (zero uneven columns!)
        ui.row()
            .w_fill()
            .gap(8)
            .items_stretch()
            .children(|ui| {
                // 1. Routing Mode quick switch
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
            });

        ui.row()
            .w_fill()
            .gap(8)
            .items_stretch()
            .children(|ui| {
                // 3. Kill Switch quick toggle
                inset(ui, |ui| {
                    let mut ks = s.kill_switch;
                    setting_row(ui, t!("dash-kill-switch-short").to_string(), None, |ui| {
                        let sw = ui.switch(&mut ks, "").disabled(!snap.elevated);
                        let resp = if !snap.elevated {
                            sw.tooltip(t!("settings-admin-required"))
                        } else {
                            sw
                        };
                        if resp.changed() {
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
                                    if rtl {
                                        ui.text(t!("nav-sharing")).font_medium();
                                        ui.icon(IconName::Wifi).text_color(if s.lan_share {
                                            pal.success
                                        } else {
                                            pal.text_faint
                                        });
                                    } else {
                                        ui.icon(IconName::Wifi).text_color(if s.lan_share {
                                            pal.success
                                        } else {
                                            pal.text_faint
                                        });
                                        ui.text(t!("nav-sharing")).font_medium();
                                    }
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
                                    app.open_tool = Some(ToolTab::Sharing);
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

        if s.tunnel_mode == TunnelMode::Proxy {
            let endpoint = format!("127.0.0.1:{}", s.proxy_port);
            inset(ui, |ui| {
                setting_row(
                    ui,
                    t!("dash-proxy-endpoint").to_string(),
                    Some(format!("SOCKS5 / HTTP: {endpoint}")),
                    |ui| {
                        if ui
                            .button(t!("action-copy"))
                            .icon(IconName::Copy)
                            .small()
                            .clicked()
                        {
                            ui.copy_text(&endpoint);
                            ui.toast(t!("action-copied"));
                        }
                    },
                );
            });
        }

        if s.tunnel_mode == TunnelMode::Gaming {
            inset(ui, |ui| {
                card_header(ui, t!("dash-games-title").to_string(), None, |ui| {
                    if ui
                        .button(t!("dash-games-add"))
                        .icon(IconName::Plus)
                        .small()
                        .clicked()
                    {
                        app.refresh_running_apps();
                        ui.open_dialog("add-game");
                    }
                });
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

fn render_telemetry_sparkline_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let tun = &snap.tunnel;
    let rtl = is_rtl();
    let latency_str = match (tun.state == ConnectionState::Connected, tun.latency_ms) {
        (true, Some(ms)) => format!("{ms} ms"),
        (true, None) => t!("dash-checking").to_string(),
        _ => "—".to_string(),
    };
    let ip_opt = app.public_ip.clone();
    let ip_str = ip_opt.clone().unwrap_or_else(|| "—".to_string());
    let refreshing_ip = app.is_busy("public-ip");
    let mut do_refresh_ip = false;

    card(ui, |ui| {
        card_header(ui, t!("dash-live-speed").to_string(), None, |ui| {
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
        });

        let down_slice: Vec<u64> = app.speed_down_history.iter().copied().collect();
        let up_slice: Vec<u64> = app.speed_up_history.iter().copied().collect();
        speed_sparkline_canvas(ui, &down_slice, &up_slice);

        // Symmetrical 4-across equal-width KPI strip
        ui.row()
            .w_fill()
            .gap(8)
            .items_stretch()
            .children(|ui| {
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

                // Interactive Public IP KPI tile
                ui.column()
                    .w_fill()
                    .px(10)
                    .py(8)
                    .gap(3)
                    .bg(pal.surface_elevated)
                    .border(1, pal.border)
                    .rounded_md()
                    .items_stretch()
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(4)
                            .children(|ui| {
                                let draw_lbl = |ui: &mut Ui<'_>| {
                                    ui.row().items_center().gap(5).children(|ui| {
                                        if rtl {
                                            ui.text(t!("dash-stat-ip"))
                                                .text_sm()
                                                .muted()
                                                .truncate();
                                            ui.icon(IconName::Globe).text_color(pal.route_direct);
                                        } else {
                                            ui.icon(IconName::Globe).text_color(pal.route_direct);
                                            ui.text(t!("dash-stat-ip"))
                                                .text_sm()
                                                .muted()
                                                .truncate();
                                        }
                                    });
                                };
                                let mut draw_btns = |ui: &mut Ui<'_>| {
                                    ui.row().items_center().gap(2).children(|ui| {
                                        if let Some(ip) = &ip_opt {
                                            if ui
                                                .button(t!("action-copy-ip"))
                                                .icon(IconName::Copy)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip(t!("action-copy-ip"))
                                                .clicked()
                                            {
                                                ui.copy_text(ip);
                                                ui.toast(t!("action-copied"));
                                            }
                                        }
                                        if ui
                                            .button(t!("action-refresh-ip"))
                                            .icon(IconName::Refresh)
                                            .icon_only()
                                            .ghost()
                                            .small()
                                            .loading(refreshing_ip)
                                            .tooltip(t!("action-refresh-ip"))
                                            .clicked()
                                        {
                                            do_refresh_ip = true;
                                        }
                                    });
                                };
                                if rtl {
                                    draw_btns(ui);
                                    draw_lbl(ui);
                                } else {
                                    draw_lbl(ui);
                                    draw_btns(ui);
                                }
                            });
                        let val_txt = ui
                            .text(&ip_str)
                            .text_size(14)
                            .font_bold()
                            .tabular_nums(true)
                            .truncate();
                        if rtl {
                            val_txt.text_align(Align::End);
                        }
                    });
            });
    });

    if do_refresh_ip {
        app.trigger_refresh_public_ip();
    }
}

fn render_applications_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();

    // Fills all remaining vertical height; ONLY the inner list scrolls!
    card_fill(ui, |ui| {
        card_header(ui, t!("dash-apps-title").to_string(), None, |ui| {
            if snap.tunnel.open_connections > 0 {
                pill(
                    ui,
                    format!("{} {}", snap.tunnel.open_connections, t!("logs-open")),
                    pal.primary_hover,
                );
            }
        });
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
        let mut pending_site_rule: Option<(String, String, Option<RuleAction>)> = None;
        let mut toggle_expand: Option<String> = None;

        ui.scroll().fill().children(|ui| {
            ui.column()
                .w_fill()
                .gap(8)
                .items_stretch()
                .children(|ui| {
                    for item in &snap.tunnel.apps {
                        let expanded =
                            app.expanded_app.as_deref() == Some(item.process.as_str());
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
                            inset(ui, |ui| {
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
                                            ui.row().items_center().gap(6).children(|ui| {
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
                                        toggle_expand = Some(item.process.clone());
                                    }
                                    let dir_btn = ui.button(t!("dash-always-direct")).small();
                                    let dir_resp =
                                        if active_override == Some(RuleAction::Direct) {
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

                                    let prx_btn = ui.button(t!("dash-always-proxy")).small();
                                    let prx_resp =
                                        if active_override == Some(RuleAction::Proxy) {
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
                                        pending_app_rule = Some((item.process.clone(), None));
                                    }
                                });

                                if expanded && !item.hosts.is_empty() {
                                    ui.separator();
                                    let col_host = t!("dash-col-host").to_string();
                                    let col_direct = t!("dash-direct-label").to_string();
                                    let col_proxy = t!("dash-proxy-label").to_string();
                                    let col_actions = t!("servers-col-actions").to_string();
                                    let cols = [
                                        TableColumn::new(&col_host).w_fill(),
                                        TableColumn::new(&col_direct).w(78),
                                        TableColumn::new(&col_proxy).w(78),
                                        TableColumn::new(&col_actions).w(196),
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
}

fn render_add_game_dialog(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let mut add_exe: Option<String> = None;
    let running_apps = app.running_apps.clone();
    let existing = snap.persisted.settings.games.clone();

    ui.dialog("add-game")
        .title(t!("dash-games-add"))
        .children(|ui| {
            ui.column().w(440).gap(12).items_stretch().children(|ui| {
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
                                        ui.column().w_fill().gap(1).children(|ui| {
                                            ui.text(&ra.title).text_sm().font_medium().truncate();
                                            ui.text(&ra.exe).text_sm().mono().muted().truncate();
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

                rtl_dialog_actions(ui, |ui| {
                    if ui.button(t!("action-close")).outline().clicked() {
                        app.new_game_input.clear();
                        ui.close_dialog("add-game");
                    }
                });
            });
        });

    if ui.dialog_dismissed("add-game") {
        app.new_game_input.clear();
    }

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
