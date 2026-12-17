//! LoneShield v2.2 Serene Minimal Home Dashboard:
//! Focused, clutter-free centerpiece — Power Shield Orb, active server with vector flag,
//! quick server switcher, tunnel mode selector, clean 4-metric strip, and minimal live waveform.
//! Active Apps, Routing Split, & 7-Day History live cleanly under Tools -> Traffic & Active Apps.

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::{now_ms, RoutingMode, TunnelMode};
use crate::ui::components::{
    card, inset, mini_kpi, pill, power_shield_orb, reconnect_banner, rtl_dialog_actions,
    setting_row, speed_sparkline_canvas, state_color, state_label, static_page,
};
use crate::ui::flags::{
    clean_server_label, country_flag_canvas, extract_country_and_clean_name,
};
use crate::ui::locale::{format_bytes, format_speed, is_rtl};
use crate::ui::{theme, LoneShieldApp, Page, ToolTab};
use cpui::{t, Align, IconName, Key, Ui};

pub fn render_home(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    static_page(ui, |ui| {
        // Center the serene showcase horizontally & vertically (fits 940×640, 1160×760, and 1920×1080!)
        ui.column()
            .fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.column()
                    .w(840)
                    .gap(12)
                    .items_stretch()
                    .children(|ui| {
                        render_prerequisites(ui, app, snap);

                        if snap.config_diverged {
                            let busy = app.is_tunnel_busy();
                            reconnect_banner(ui, t!("reconnect-apply-banner"), busy, || {
                                app.trigger_connect();
                            });
                        }

                        render_hero_centerpiece(ui, app, snap);
                        render_telemetry_row(ui, app, snap);
                        render_minimal_waveform(ui, app, snap);
                    });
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

fn render_hero_centerpiece(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let tun = &snap.tunnel;
    let s = &snap.persisted.settings;
    let connected = tun.state == ConnectionState::Connected;
    let running = tun.state.is_active();
    let transitioning = app.is_tunnel_busy()
        || matches!(
            tun.state,
            ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
        );

    let active_server = snap
        .persisted
        .active_server_id
        .as_ref()
        .and_then(|id| snap.persisted.servers.iter().find(|n| &n.id == id));

    let can_connect = snap.singbox_found
        && (active_server.is_some()
            || (s.auto_select_fastest && !snap.persisted.servers.is_empty()));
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
    let mut open_add = false;

    ui.column()
        .w_fill()
        .px(24)
        .py(18)
        .gap(12)
        .bg_gradient(theme::hero_gradient(connected))
        .border(
            1,
            if connected {
                pal.success.alpha(0.45)
            } else {
                pal.border
            },
        )
        .rounded_lg()
        .items_center()
        .children(|ui| {
            // Subtle top row: Connection state + active shield indicators | Quick "+ Add connection"
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(8)
                .children(|ui| {
                    let draw_status = |ui: &mut Ui<'_>| {
                        ui.row().items_center().gap(6).children(|ui| {
                            pill(ui, state_label(tun.state), state_color(tun.state));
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
                            if transitioning && running {
                                pill(ui, t!("dash-switching").to_string(), pal.warning);
                            }
                        });
                    };
                    let mut draw_add = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("nav-add-connection"))
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .clicked()
                        {
                            open_add = true;
                        }
                    };
                    if rtl {
                        draw_add(ui);
                        draw_status(ui);
                    } else {
                        draw_status(ui);
                        draw_add(ui);
                    }
                });

            // Commanding Power Shield Orb
            let orb_resp = power_shield_orb(ui, tun.state, can_interact, &primary_action_label);
            let orb_activated = orb_resp.clicked()
                || ui.key_pressed_on(&orb_resp, Key::Space)
                || ui.key_pressed_on(&orb_resp, Key::Enter);
            if orb_activated && can_interact {
                trigger_toggle = true;
            }

            // Active Server Flag + Clean Name + Uptime (no raw technical clutter!)
            ui.column().w_fill().gap(4).items_center().children(|ui| {
                let raw_name = if running {
                    if tun.auto_select_active {
                        None
                    } else {
                        Some(tun.server_name.as_str())
                    }
                } else if s.auto_select_fastest && snap.persisted.servers.len() >= 2 {
                    None
                } else {
                    active_server.map(|n| n.name.as_str())
                };

                let (flag_code, headline) = match raw_name {
                    Some(raw) => extract_country_and_clean_name(raw),
                    None if (running && tun.auto_select_active)
                        || (s.auto_select_fastest && snap.persisted.servers.len() >= 2) =>
                    {
                        (None, t!("dash-auto-fastest").to_string())
                    }
                    None => (None, t!("dash-no-servers-short").to_string()),
                };

                ui.row().items_center().gap(8).children(|ui| {
                    if let Some(cc) = &flag_code {
                        country_flag_canvas(ui, cc);
                    }
                    ui.heading(&headline).text_size(19).font_bold().truncate();
                });

                let sub = if connected {
                    if let Some(started) = tun.connected_at_ms {
                        let secs = now_ms().saturating_sub(started) / 1000;
                        let clock = format!(
                            "{:02}:{:02}:{:02}",
                            secs / 3600,
                            (secs % 3600) / 60,
                            secs % 60
                        );
                        if tun.auto_select_active {
                            format!(
                                "{} · {clock}",
                                t!("dash-auto-servers", count = tun.urltest_count)
                            )
                        } else {
                            clock
                        }
                    } else {
                        state_label(tun.state)
                    }
                } else if let Some(n) = active_server {
                    n.protocol.protocol_label().to_string()
                } else {
                    t!("dash-orb-hint").to_string()
                };
                ui.text(&sub)
                    .text_sm()
                    .muted()
                    .tabular_nums(true)
                    .text_align(Align::Center);
            });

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

            // Startup step feedback (only visible while Starting or Error)
            if matches!(tun.state, ConnectionState::Starting | ConnectionState::Error)
                && (tun.start_step > 0 || tun.failed_step.is_some())
            {
                let cur = tun
                    .failed_step
                    .unwrap_or(tun.start_step)
                    .saturating_sub(1) as usize;
                let failed = tun.failed_step.map(|st| st.saturating_sub(1) as usize);
                ui.steps(cur).children(|st| {
                    let labels = [
                        t!("step-prepare").to_string(),
                        t!("step-start-core").to_string(),
                        t!("step-wait-api").to_string(),
                        t!("step-ready").to_string(),
                    ];
                    for (idx, lbl) in labels.iter().enumerate() {
                        let item = st.item(lbl);
                        if failed == Some(idx) {
                            item.failed(true);
                        }
                    }
                });
            }

            if let Some(err) = &tun.error {
                ui.alert(err).danger();
            }

            // Clean inline Server Switcher + Tunnel Mode bar (no redundant nested box!)
            ui.row()
                .w(640)
                .items_center()
                .justify_center()
                .gap(10)
                .children(|ui| {
                    if !snap.persisted.servers.is_empty() {
                        const AUTO_KEY: &str = "__auto_fastest__";
                        let mut options: Vec<(String, String)> = Vec::new();
                        if snap.persisted.servers.len() >= 2 {
                            options
                                .push((AUTO_KEY.to_string(), t!("dash-auto-fastest").to_string()));
                        }
                        for srv in &snap.persisted.servers {
                            options.push((
                                srv.id.clone(),
                                format!(
                                    "{} · {}",
                                    clean_server_label(&srv.name),
                                    srv.protocol.protocol_label()
                                ),
                            ));
                        }
                        let mut selected =
                            if s.auto_select_fastest && snap.persisted.servers.len() >= 2 {
                                AUTO_KEY.to_string()
                            } else {
                                snap.persisted
                                    .active_server_id
                                    .clone()
                                    .unwrap_or_else(|| snap.persisted.servers[0].id.clone())
                            };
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
                    }

                    let mut mode = s.tunnel_mode;
                    let mut mode_changed = false;
                    ui.row().disabled(running).children(|ui| {
                        mode_changed = ui.segmented(&mut mode).children(|g| {
                            g.item(TunnelMode::Vpn, t!("mode-vpn"));
                            g.item(TunnelMode::Gaming, t!("mode-gaming"));
                            g.item(TunnelMode::Proxy, t!("mode-proxy"));
                        });
                    });
                    if mode_changed {
                        app.update_settings(|cfg| cfg.tunnel_mode = mode);
                    }
                });

            // Contextual strip ONLY in Proxy or Gaming mode
            if s.tunnel_mode == TunnelMode::Proxy {
                let endpoint = format!("127.0.0.1:{}", s.proxy_port);
                ui.row().w(640).children(|ui| {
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
                });
            } else if s.tunnel_mode == TunnelMode::Gaming {
                ui.row().w(640).children(|ui| {
                    inset(ui, |ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(8)
                            .children(|ui| {
                                ui.text(t!("dash-games-title")).text_sm().font_semibold();
                                if ui
                                    .button(t!("dash-games-add"))
                                    .icon(IconName::Plus)
                                    .outline()
                                    .small()
                                    .clicked()
                                {
                                    app.refresh_running_apps();
                                    ui.open_dialog("add-game");
                                }
                            });
                        if !s.games.is_empty() {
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
                });
            }
        });

    if open_add {
        app.open_add_page(Page::Home);
    }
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

fn render_telemetry_row(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let tun = &snap.tunnel;

    let latency_str = match (tun.state == ConnectionState::Connected, tun.latency_ms) {
        (true, Some(ms)) => format!("{ms} ms"),
        (true, None) => t!("dash-checking").to_string(),
        _ => "—".to_string(),
    };
    let speed_str = if tun.state == ConnectionState::Connected {
        format!(
            "↓ {} · ↑ {}",
            format_speed(tun.down_speed_bps),
            format_speed(tun.up_speed_bps)
        )
    } else {
        "—".to_string()
    };
    let ip_opt = app.public_ip.clone();
    let ip_str = ip_opt.clone().unwrap_or_else(|| "—".to_string());
    let refreshing_ip = app.is_busy("public-ip");
    let mut do_refresh_ip = false;

    // Resolve active subscription quota (if any) for Tile 4
    let active_sub = snap
        .persisted
        .active_server_id
        .as_ref()
        .and_then(|aid| snap.persisted.servers.iter().find(|s| &s.id == aid))
        .and_then(|s| s.subscription_id.as_ref())
        .and_then(|sid| snap.persisted.subscriptions.iter().find(|s| &s.id == sid))
        .or_else(|| snap.persisted.subscriptions.first())
        .filter(|s| s.total.is_some() || s.upload.is_some() || s.download.is_some());

    ui.row()
        .w_fill()
        .gap(10)
        .items_stretch()
        .children(|ui| {
            // 1. Latency
            mini_kpi(
                ui,
                IconName::Zap,
                tun.latency_ms
                    .map(theme::latency_color)
                    .unwrap_or(pal.primary_hover),
                t!("dash-stat-latency").to_string(),
                latency_str,
            );

            // 2. Combined Live Speed
            mini_kpi(
                ui,
                IconName::ArrowDown,
                pal.route_proxy,
                t!("dash-stat-speed").to_string(),
                speed_str,
            );

            // 3. Public IP with quiet copy & refresh icons
            ui.column()
                .w_fill()
                .px(12)
                .py(10)
                .gap(4)
                .bg(pal.surface)
                .border(1, pal.border.alpha(0.75))
                .rounded_lg()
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
                                        ui.text(t!("dash-stat-ip")).text_sm().muted().truncate();
                                        ui.icon(IconName::Globe).text_color(pal.route_direct);
                                    } else {
                                        ui.icon(IconName::Globe).text_color(pal.route_direct);
                                        ui.text(t!("dash-stat-ip")).text_sm().muted().truncate();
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

            // 4. Subscription Usage Meter (or active Routing mode if no subscription)
            if let Some(sub) = active_sub {
                let used = sub.used_bytes();
                let label = match sub.total {
                    Some(total) if total > 0 => {
                        format!("{} / {}", format_bytes(used), format_bytes(total))
                    }
                    _ => format_bytes(used),
                };
                let accent = if sub.is_expired() {
                    pal.danger
                } else if sub.is_low_data() {
                    pal.warning
                } else {
                    pal.success
                };
                let col = ui
                    .column()
                    .w_fill()
                    .px(12)
                    .py(10)
                    .gap(4)
                    .bg(pal.surface)
                    .border(1, pal.border.alpha(0.75))
                    .rounded_lg();
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    ui.row().items_center().gap(5).children(|ui| {
                        if rtl {
                            ui.text(t!("dash-stat-sub")).text_sm().muted();
                            ui.icon(IconName::Server).text_color(accent);
                        } else {
                            ui.icon(IconName::Server).text_color(accent);
                            ui.text(t!("dash-stat-sub")).text_sm().muted();
                        }
                    });
                    ui.text(&label)
                        .text_size(13)
                        .font_bold()
                        .tabular_nums(true)
                        .truncate();
                    if let Some(total) = sub.total.filter(|&t| t > 0) {
                        let frac = (used as f64 / total as f64).clamp(0.0, 1.0);
                        ui.progress(Some(frac)).w_fill();
                    }
                });
            } else {
                let r_lbl = match snap.persisted.settings.routing_mode {
                    RoutingMode::Smart => t!("routing-smart").to_string(),
                    RoutingMode::Global => t!("routing-global").to_string(),
                };
                mini_kpi(
                    ui,
                    IconName::GitBranch,
                    pal.route_direct,
                    t!("dash-stat-mode").to_string(),
                    r_lbl,
                );
            }
        });

    if do_refresh_ip {
        app.trigger_refresh_public_ip();
    }
}

fn render_minimal_waveform(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let mut open_traffic = false;

    ui.column()
        .w_fill()
        .px(14)
        .py(10)
        .gap(8)
        .bg(pal.surface)
        .border(1, pal.border.alpha(0.75))
        .rounded_lg()
        .items_stretch()
        .children(|ui| {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(8)
                .children(|ui| {
                    let draw_title = |ui: &mut Ui<'_>| {
                        ui.text(t!("dash-live-speed")).text_sm().font_medium().muted();
                    };
                    let mut draw_link = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("dash-open-traffic"))
                            .icon(IconName::Layers)
                            .ghost()
                            .small()
                            .clicked()
                        {
                            open_traffic = true;
                        }
                    };
                    if rtl {
                        draw_link(ui);
                        draw_title(ui);
                    } else {
                        draw_title(ui);
                        draw_link(ui);
                    }
                });

            let down_slice: Vec<u64> = app.speed_down_history.iter().copied().collect();
            let up_slice: Vec<u64> = app.speed_up_history.iter().copied().collect();
            speed_sparkline_canvas(ui, &down_slice, &up_slice);
        });

    if open_traffic {
        app.open_tool = Some(ToolTab::Traffic);
        app.page = Page::Tools;
    }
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
