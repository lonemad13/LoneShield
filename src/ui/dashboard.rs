//! LoneShield v3.0 Modern Home Split Stage:
//! 4 calm architectural surfaces total (down from 45+ nested boxes), zero outer scroll:
//! - Primary Stage (Right in FA RTL / Left in EN LTR): Ambient Power Shield Orb, server selector,
//!   3-way tunnel mode segmented control, and borderless 2×2 quick-protection switches.
//! - Secondary Intelligence Column: Unified 4-metric KPI strip with hairline dividers, full-bleed
//!   throughput sparkline, and a 2-tab Active Apps / Usage & Quota card (internal scroll only).

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::{now_ms, RoutingMode, RuleAction, RuleKind, TunnelMode};
use crate::ui::components::{
    card, card_fill, hairline, inset, kpi_cell, pill, power_shield_orb, reconnect_banner,
    rtl_dialog_actions, seven_day_chart, speed_sparkline_canvas, split_donut_ring, state_color,
    state_label, static_page, status_dot, traffic_ratio_bar, v_hairline,
};
use crate::ui::flags::{
    clean_server_label, country_flag_canvas, extract_country_and_clean_name,
};
use crate::ui::locale::{format_bytes, format_speed, is_rtl, rtl_right_align};
use crate::ui::world_map::world_tunnel_map;
use crate::ui::{theme, HomeTab, LoneShieldApp, Page, ToolTab};
use cpui::{t, Align, Color, IconName, Key, TableColumn, Ui};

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

        // Full-height 2-Column Calm Split Workspace
        ui.row()
            .fill()
            .gap(14)
            .items_stretch()
            .children(|ui| {
                let draw_stage = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.column()
                        .w(332)
                        .h_fill()
                        .items_stretch()
                        .children(|ui| {
                            render_connection_stage(ui, app, snap);
                        });
                };

                let draw_intelligence = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.column()
                        .fill()
                        .gap(12)
                        .items_stretch()
                        .children(|ui| {
                            render_home_subscription_alert(ui, app, snap);
                            render_unified_kpi_strip(ui, app, snap);
                            render_speed_waveform_card(ui, app, snap);
                            render_activity_and_usage_card(ui, app, snap);
                        });
                };

                if rtl {
                    draw_intelligence(ui, app);
                    draw_stage(ui, app);
                } else {
                    draw_stage(ui, app);
                    draw_intelligence(ui, app);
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
    let needs_admin = settings.tunnel_mode.uses_tun() && !snap.can_use_tun;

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

/// Primary Control Stage: Power Shield Orb, active server switcher, tunnel mode bar,
/// and compact borderless 2×2 quick-protection strip.
fn render_connection_stage(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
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
    let phase = app.anim_phase();

    // Active server flag + bold headline (computed early so the World Map knows the exit node)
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
    // World Tunnel Map destination: origin is ALWAYS Iran (IR).
    // When connected, prefer the live verified exit country (when != IR), falling back to the
    // active server's flag; when disconnected, preview the selected server's destination country!
    let live_exit_cc = if connected {
        app.public_ip_country
            .as_deref()
            .filter(|c| !c.eq_ignore_ascii_case("IR"))
            .map(|c| c.to_string())
    } else {
        None
    };
    let map_target_cc = live_exit_cc
        .or_else(|| flag_code.clone().filter(|c| !c.eq_ignore_ascii_case("IR")))
        .or_else(|| {
            active_server
                .and_then(|n| extract_country_and_clean_name(&n.name).0)
                .filter(|c| !c.eq_ignore_ascii_case("IR"))
        });

    ui.column()
        .fill()
        .p(12)
        .gap(8)
        .bg_gradient(theme::hero_gradient(connected))
        .border(
            1,
            if connected {
                pal.success.alpha(0.30)
            } else {
                pal.border
            },
        )
        .rounded_lg()
        .shadow_md()
        .items_stretch()
        .children(|ui| {
            // Subtle 1px top specular glass rim inside the hero card
            ui.row()
                .w_fill()
                .h(1)
                .bg(if connected {
                    pal.success.alpha(0.34)
                } else {
                    Color::hex(0xFFFFFF).alpha(if theme::is_dark() { 0.08 } else { 0.72 })
                })
                .rounded_full();

            // 1. Top Status & Uptime Row
            let st_col = state_color(tun.state);
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(8)
                .children(|ui| {
                    let draw_status = |ui: &mut Ui<'_>| {
                        ui.row().items_center().gap(6).children(|ui| {
                            if rtl {
                                ui.text(state_label(tun.state))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(st_col);
                                status_dot(ui, st_col);
                            } else {
                                status_dot(ui, st_col);
                                ui.text(state_label(tun.state))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(st_col);
                            }
                        });
                    };
                    let draw_meta = |ui: &mut Ui<'_>| {
                        ui.row().items_center().gap(6).children(|ui| {
                            if tun.kill_switch_engaged {
                                pill(ui, t!("dash-kill-switch-short").to_string(), pal.warning);
                            }
                            if tun.lan_firewall_open {
                                pill(ui, "LAN".to_string(), pal.route_direct);
                            }
                            if connected {
                                if let Some(started) = tun.connected_at_ms {
                                    let secs = now_ms().saturating_sub(started) / 1000;
                                    ui.text(format!(
                                        "{:02}:{:02}:{:02}",
                                        secs / 3600,
                                        (secs % 3600) / 60,
                                        secs % 60
                                    ))
                                    .text_sm()
                                    .mono()
                                    .muted()
                                    .tabular_nums(true);
                                }
                            }
                        });
                    };
                    if rtl {
                        draw_meta(ui);
                        draw_status(ui);
                    } else {
                        draw_status(ui);
                        draw_meta(ui);
                    }
                });

            // 1.5 Geographically Accurate Dotted World Tunnel Map (Origin: IR -> Exact Exit Node)
            world_tunnel_map(ui, map_target_cc.as_deref(), tun.state, phase, 78.0);

            // 2. Center Hero Stage (Orb + Primary Button + Active Server Headline)
            let needs_stage_scroll = matches!(
                tun.state,
                ConnectionState::Starting | ConnectionState::Error
            ) || tun.error.is_some()
                || snap.config_diverged
                || s.tunnel_mode != TunnelMode::Vpn;
            let draw_hero_inner = |ui: &mut Ui<'_>, trigger_toggle: &mut bool| {
                let orb_resp = power_shield_orb(
                    ui,
                    tun.state,
                    can_interact,
                    &primary_action_label,
                    phase,
                );
                let orb_activated = orb_resp.clicked()
                    || ui.key_pressed_on(&orb_resp, Key::Space)
                    || ui.key_pressed_on(&orb_resp, Key::Enter);
                if orb_activated && can_interact {
                    *trigger_toggle = true;
                }

                ui.column().w_fill().gap(3).items_center().children(|ui| {
                    ui.row().items_center().gap(7).children(|ui| {
                        if rtl {
                            ui.heading(&headline).text_size(17).font_bold().truncate();
                            if let Some(cc) = &flag_code {
                                country_flag_canvas(ui, cc);
                            }
                        } else {
                            if let Some(cc) = &flag_code {
                                country_flag_canvas(ui, cc);
                            }
                            ui.heading(&headline).text_size(17).font_bold().truncate();
                        }
                    });
                    let sub = if connected {
                        if tun.auto_select_active {
                            t!("dash-auto-servers", count = tun.urltest_count).to_string()
                        } else {
                            tun.server_address.clone()
                        }
                    } else if let Some(n) = active_server {
                        format!("{} · {}", n.protocol.protocol_label(), n.address_display())
                    } else {
                        t!("dash-orb-hint").to_string()
                    };
                    ui.text(&sub)
                        .text_sm()
                        .mono()
                        .muted()
                        .text_align(Align::Center)
                        .truncate();
                });

                // Primary Connect / Disconnect action button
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
                    *trigger_toggle = true;
                }

                // 4-step startup progress / error banner
                if matches!(tun.state, ConnectionState::Starting | ConnectionState::Error)
                    && (tun.start_step > 0 || tun.failed_step.is_some())
                {
                    let cur = tun
                        .failed_step
                        .unwrap_or(tun.start_step)
                        .saturating_sub(1) as usize;
                    let failed = tun.failed_step.map(|step| step.saturating_sub(1) as usize);
                    ui.steps(cur).vertical().children(|st| {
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
            };

            if needs_stage_scroll {
                ui.scroll().fill().children(|ui| {
                    ui.column()
                        .w_fill()
                        .gap(8)
                        .items_center()
                        .children(|ui| draw_hero_inner(ui, &mut trigger_toggle));
                });
            } else {
                ui.column()
                    .fill()
                    .gap(9)
                    .items_center()
                    .justify_center()
                    .children(|ui| draw_hero_inner(ui, &mut trigger_toggle));
            }

            // 3. Server Quick-Selector + Add Connection button
            if snap.persisted.servers.is_empty() {
                if ui
                    .button(t!("nav-add-connection"))
                    .icon(IconName::Plus)
                    .primary()
                    .w_fill()
                    .clicked()
                {
                    open_add = true;
                }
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
                        format!("{} · {}", clean, srv.protocol.protocol_label()),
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
                ui.row().w_fill().items_center().gap(6).children(|ui| {
                    let mut draw_select = |ui: &mut Ui<'_>| {
                        if ui
                            .select(&mut selected, &options)
                            .disabled(transitioning)
                            .w_fill()
                            .changed()
                        {
                            if selected == AUTO_KEY {
                                app.trigger_set_auto_select(true);
                            } else {
                                app.trigger_switch_server(selected.clone());
                            }
                        }
                    };
                    let mut draw_plus = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("nav-add-connection"))
                            .icon(IconName::Plus)
                            .icon_only()
                            .outline()
                            .tooltip(t!("nav-add-connection"))
                            .clicked()
                        {
                            open_add = true;
                        }
                    };
                    if rtl {
                        draw_plus(ui);
                        draw_select(ui);
                    } else {
                        draw_select(ui);
                        draw_plus(ui);
                    }
                });
            }

            // 4. 3-Way Tunnel Mode Segmented Bar
            let mut mode = s.tunnel_mode;
            let mut mode_changed = false;
            ui.row().w_fill().disabled(running).children(|ui| {
                mode_changed = ui.segmented(&mut mode).small().w_fill().children(|g| {
                    if rtl {
                        g.item(TunnelMode::Proxy, t!("mode-proxy"));
                        g.item(TunnelMode::Gaming, t!("mode-gaming"));
                        g.item(TunnelMode::Vpn, t!("mode-vpn"));
                    } else {
                        g.item(TunnelMode::Vpn, t!("mode-vpn"));
                        g.item(TunnelMode::Gaming, t!("mode-gaming"));
                        g.item(TunnelMode::Proxy, t!("mode-proxy"));
                    }
                });
            });
            if mode_changed {
                app.update_settings(|cfg| cfg.tunnel_mode = mode);
            }

            if s.tunnel_mode == TunnelMode::Proxy {
                let endpoint = format!("127.0.0.1:{}", s.proxy_port);
                inset(ui, |ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(6)
                        .children(|ui| {
                            let draw_ep = |ui: &mut Ui<'_>| {
                                ui.text(format!("SOCKS5 / HTTP · {endpoint}"))
                                    .text_sm()
                                    .mono()
                                    .muted()
                                    .truncate();
                            };
                            let draw_copy = |ui: &mut Ui<'_>| {
                                if ui
                                    .button(t!("action-copy"))
                                    .icon(IconName::Copy)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(t!("action-copy"))
                                    .clicked()
                                {
                                    ui.copy_text(&endpoint);
                                    ui.toast(t!("action-copied"));
                                }
                            };
                            if rtl {
                                draw_copy(ui);
                                draw_ep(ui);
                            } else {
                                draw_ep(ui);
                                draw_copy(ui);
                            }
                        });
                });
            } else if s.tunnel_mode == TunnelMode::Gaming {
                inset(ui, |ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(6)
                        .children(|ui| {
                            let mut open_game = false;
                            if rtl {
                                if ui
                                    .button(t!("dash-games-add"))
                                    .icon(IconName::Plus)
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    open_game = true;
                                }
                                ui.text(t!("dash-games-title")).text_sm().font_medium();
                            } else {
                                ui.text(t!("dash-games-title")).text_sm().font_medium();
                                if ui
                                    .button(t!("dash-games-add"))
                                    .icon(IconName::Plus)
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    open_game = true;
                                }
                            }
                            if open_game {
                                app.refresh_running_apps();
                                ui.open_dialog("add-game");
                            }
                        });
                    if !s.games.is_empty() {
                        let mut remove_game: Option<String> = None;
                        ui.flow().gap(5).children(|ui| {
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

            hairline(ui);

            // 5. Symmetrical 2×2 Quick-Protection Grid (balanced widths, centered divider)
            ui.column().w_fill().gap(6).items_stretch().children(|ui| {
                // Row A: Smart Routing | Auto-Failover
                ui.row().w_fill().h(26).gap(10).items_center().children(|ui| {
                    let is_smart = s.routing_mode == RoutingMode::Smart;
                    let mut smart_toggle = is_smart;
                    let smart_lbl = if is_smart {
                        t!("dash-smart-short").to_string()
                    } else {
                        t!("dash-global-short").to_string()
                    };
                    let mut draw_smart_cell = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(6)
                            .children(|ui| {
                                let mut draw_sw = |ui: &mut Ui<'_>| {
                                    if ui.switch(&mut smart_toggle, "").disabled(running).changed() {
                                        app.update_settings(|cfg| {
                                            cfg.routing_mode = if smart_toggle {
                                                RoutingMode::Smart
                                            } else {
                                                RoutingMode::Global
                                            };
                                        });
                                    }
                                };
                                if rtl {
                                    draw_sw(ui);
                                    ui.text(&smart_lbl).text_sm().muted().truncate();
                                } else {
                                    ui.text(&smart_lbl).text_sm().muted().truncate();
                                    draw_sw(ui);
                                }
                            });
                    };

                    let mut failover = s.auto_failover;
                    let mut draw_failover_cell = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(6)
                            .children(|ui| {
                                let mut draw_sw = |ui: &mut Ui<'_>| {
                                    if ui.switch(&mut failover, "").changed() {
                                        app.update_settings(|cfg| cfg.auto_failover = failover);
                                    }
                                };
                                if rtl {
                                    draw_sw(ui);
                                    ui.text(t!("dash-failover-short")).text_sm().muted().truncate();
                                } else {
                                    ui.text(t!("dash-failover-short")).text_sm().muted().truncate();
                                    draw_sw(ui);
                                }
                            });
                    };

                    if rtl {
                        draw_failover_cell(ui, app);
                        v_hairline(ui, 16.0);
                        draw_smart_cell(ui, app);
                    } else {
                        draw_smart_cell(ui, app);
                        v_hairline(ui, 16.0);
                        draw_failover_cell(ui, app);
                    }
                });

                // Row B: Kill Switch | LAN Sharing
                ui.row().w_fill().h(26).gap(10).items_center().children(|ui| {
                    let mut ks = s.kill_switch;
                    let mut draw_ks_cell = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(6)
                            .children(|ui| {
                                let mut draw_sw = |ui: &mut Ui<'_>| {
                                    let sw = ui.switch(&mut ks, "").disabled(!snap.can_kill_switch);
                                    let resp = if !snap.can_kill_switch {
                                        sw.tooltip(t!("settings-admin-required"))
                                    } else {
                                        sw
                                    };
                                    if resp.changed() {
                                        app.update_settings(|cfg| cfg.kill_switch = ks);
                                    }
                                };
                                if rtl {
                                    draw_sw(ui);
                                    ui.text(t!("dash-kill-switch-short"))
                                        .text_sm()
                                        .muted()
                                        .truncate();
                                } else {
                                    ui.text(t!("dash-kill-switch-short"))
                                        .text_sm()
                                        .muted()
                                        .truncate();
                                    draw_sw(ui);
                                }
                            });
                    };

                    let draw_lan_cell = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(6)
                            .children(|ui| {
                                let mut go_lan = false;
                                let mut draw_btn = |ui: &mut Ui<'_>| {
                                    let tip = if s.lan_share {
                                        format!("{} — {}", t!("dash-lan-short"), t!("dash-lan-on"))
                                    } else {
                                        format!("{} — {}", t!("dash-lan-short"), t!("dash-lan-setup"))
                                    };
                                    let btn = ui
                                        .button(&tip)
                                        .icon(if s.lan_share {
                                            IconName::Wifi
                                        } else {
                                            IconName::Settings
                                        })
                                        .icon_only()
                                        .small()
                                        .tooltip(&tip);
                                    let resp = if s.lan_share {
                                        btn.outline()
                                    } else {
                                        btn.ghost()
                                    };
                                    if resp.clicked() {
                                        go_lan = true;
                                    }
                                };
                                let draw_lbl = |ui: &mut Ui<'_>| {
                                    ui.row().items_center().gap(5).children(|ui| {
                                        if rtl {
                                            ui.text(t!("dash-lan-short"))
                                                .text_sm()
                                                .muted()
                                                .truncate();
                                            status_dot(
                                                ui,
                                                if s.lan_share {
                                                    pal.success
                                                } else {
                                                    pal.text_faint
                                                },
                                            );
                                        } else {
                                            status_dot(
                                                ui,
                                                if s.lan_share {
                                                    pal.success
                                                } else {
                                                    pal.text_faint
                                                },
                                            );
                                            ui.text(t!("dash-lan-short"))
                                                .text_sm()
                                                .muted()
                                                .truncate();
                                        }
                                    });
                                };
                                if rtl {
                                    draw_btn(ui);
                                    draw_lbl(ui);
                                } else {
                                    draw_lbl(ui);
                                    draw_btn(ui);
                                }
                                if go_lan {
                                    app.open_tool = ToolTab::Sharing;
                                    app.page = Page::Tools;
                                }
                            });
                    };

                    if rtl {
                        draw_lan_cell(ui, app);
                        v_hairline(ui, 16.0);
                        draw_ks_cell(ui, app);
                    } else {
                        draw_ks_cell(ui, app);
                        v_hairline(ui, 16.0);
                        draw_lan_cell(ui, app);
                    }
                });
            });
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

/// Slim, dismissible notice bar shown on Home when the active subscription has a version/update
/// notice (e.g. `v3.3.1 | آپدیت کنید`), low data, or expiration alert.
fn render_home_subscription_alert(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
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

    let pal = theme::palette();
    let dark = theme::is_dark();
    let rtl = is_rtl();

    let alert_info: Option<(String, String, Color)> = if sub.is_expired() {
        Some((
            format!("exp:{}", sub.id),
            format!("{} — {}", sub.name, t!("dash-sub-expired")),
            pal.danger,
        ))
    } else if let Some(notice) = sub
        .info_notices
        .iter()
        .find(|n| crate::ui::servers::is_update_or_version_notice(n))
    {
        Some((
            format!("notice:{}:{}", sub.id, notice),
            format!("{} · {}", sub.name, notice),
            pal.warning,
        ))
    } else if sub.is_low_data() {
        Some((
            format!("low:{}", sub.id),
            format!("{} — {}", sub.name, t!("dash-sub-low")),
            pal.warning,
        ))
    } else {
        None
    };

    let Some((dismiss_key, msg, accent)) = alert_info else {
        return;
    };
    if app.dismissed_home_notice.as_deref() == Some(dismiss_key.as_str()) {
        return;
    }

    let mut open_servers = false;
    let mut dismiss = false;
    ui.row()
        .w_fill()
        .px(12)
        .py(6)
        .gap(8)
        .bg(accent.alpha(if dark { 0.11 } else { 0.08 }))
        .border(1, accent.alpha(0.32))
        .rounded(10)
        .items_center()
        .justify_between()
        .children(|ui| {
            let draw_text = |ui: &mut Ui<'_>| {
                ui.row().w_fill().items_center().gap(7).children(|ui| {
                    if rtl {
                        ui.text(&msg)
                            .text_sm()
                            .font_medium()
                            .text_color(accent)
                            .truncate()
                            .tooltip(&msg);
                        ui.icon(IconName::Info).text_color(accent);
                    } else {
                        ui.icon(IconName::Info).text_color(accent);
                        ui.text(&msg)
                            .text_sm()
                            .font_medium()
                            .text_color(accent)
                            .truncate()
                            .tooltip(&msg);
                    }
                });
            };
            let mut draw_actions = |ui: &mut Ui<'_>| {
                ui.row().items_center().gap(4).children(|ui| {
                    let mut draw_view = |ui: &mut Ui<'_>| {
                        if ui.button(t!("dash-sub-view")).ghost().small().clicked() {
                            open_servers = true;
                        }
                    };
                    let mut draw_x = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("action-close"))
                            .icon(IconName::Close)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(t!("action-close"))
                            .clicked()
                        {
                            dismiss = true;
                        }
                    };
                    if rtl {
                        draw_x(ui);
                        draw_view(ui);
                    } else {
                        draw_view(ui);
                        draw_x(ui);
                    }
                });
            };
            if rtl {
                draw_actions(ui);
                draw_text(ui);
            } else {
                draw_text(ui);
                draw_actions(ui);
            }
        });

    if open_servers {
        app.page = Page::Servers;
    }
    if dismiss {
        app.dismissed_home_notice = Some(dismiss_key);
    }
}

/// Unified Single-Card 4-Metric Telemetry Strip separated by whisper vertical hairlines.
fn render_unified_kpi_strip(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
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
    let ip_cc = app.public_ip_country.clone().or_else(|| {
        if tun.state == ConnectionState::Connected && !tun.auto_select_active {
            extract_country_and_clean_name(&tun.server_name).0
        } else {
            None
        }
    });
    let refreshing_ip = app.is_busy("public-ip");
    let mut do_refresh_ip = false;

    ui.row()
        .w_fill()
        .px(10)
        .py(11)
        .gap(5)
        .bg(pal.surface)
        .border(1, pal.border)
        .rounded_lg()
        .shadow_sm()
        .items_center()
        .children(|ui| {
            let draw_dl = |ui: &mut Ui<'_>| {
                kpi_cell(
                    ui,
                    IconName::ArrowDown,
                    pal.route_proxy,
                    t!("dash-dl-short").to_string(),
                    format_speed(tun.down_speed_bps),
                );
            };
            let draw_ul = |ui: &mut Ui<'_>| {
                kpi_cell(
                    ui,
                    IconName::ArrowUp,
                    pal.success,
                    t!("dash-ul-short").to_string(),
                    format_speed(tun.up_speed_bps),
                );
            };
            let draw_ping = |ui: &mut Ui<'_>| {
                ui.column().w(80).children(|ui| {
                    kpi_cell(
                        ui,
                        IconName::Zap,
                        tun.latency_ms
                            .map(theme::latency_color)
                            .unwrap_or(pal.primary_hover),
                        t!("dash-stat-latency").to_string(),
                        latency_str.clone(),
                    );
                });
            };
            let mut draw_ip = |ui: &mut Ui<'_>| {
                let col = ui.column().w(152).px(3).py(2).gap(4);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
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
                    ui.row().items_center().gap(6).children(|ui| {
                        let draw_flag = |ui: &mut Ui<'_>| {
                            if ip_opt.is_some() {
                                if let Some(cc) = &ip_cc {
                                    country_flag_canvas(ui, cc);
                                }
                            }
                        };
                        let draw_val = |ui: &mut Ui<'_>| {
                            ui.text(&ip_str)
                                .text_size(13)
                                .font_bold()
                                .mono()
                                .tabular_nums(true)
                                .truncate();
                        };
                        if rtl {
                            draw_val(ui);
                            draw_flag(ui);
                        } else {
                            draw_flag(ui);
                            draw_val(ui);
                        }
                    });
                });
            };

            if rtl {
                draw_ip(ui);
                v_hairline(ui, 34.0);
                draw_ping(ui);
                v_hairline(ui, 34.0);
                draw_ul(ui);
                v_hairline(ui, 34.0);
                draw_dl(ui);
            } else {
                draw_dl(ui);
                v_hairline(ui, 34.0);
                draw_ul(ui);
                v_hairline(ui, 34.0);
                draw_ping(ui);
                v_hairline(ui, 34.0);
                draw_ip(ui);
            }
        });

    if do_refresh_ip {
        app.trigger_refresh_public_ip();
    }
}

/// Hero Live Throughput Waveform Card.
fn render_speed_waveform_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let tun = &snap.tunnel;
    let rtl = is_rtl();

    card(ui, |ui| {
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .gap(10)
            .children(|ui| {
                let draw_title = |ui: &mut Ui<'_>| {
                    ui.heading(t!("dash-live-speed"))
                        .text_size(14)
                        .font_semibold();
                };
                let draw_legend = |ui: &mut Ui<'_>| {
                    let session_bytes = tun
                        .proxy_down_total
                        .saturating_add(tun.proxy_up_total)
                        .saturating_add(tun.direct_down_total)
                        .saturating_add(tun.direct_up_total);
                    ui.row().items_center().gap(12).children(|ui| {
                        if session_bytes > 0 {
                            let tot = format_bytes(session_bytes);
                            ui.text(t!("dash-session-total", total = tot.as_str()))
                                .text_sm()
                                .muted()
                                .tabular_nums(true);
                        }
                        ui.row().items_center().gap(5).children(|ui| {
                            status_dot(ui, pal.route_proxy);
                            ui.text(t!("dash-dl-short"))
                                .text_size(11.5)
                                .text_color(pal.route_proxy);
                        });
                        ui.row().items_center().gap(5).children(|ui| {
                            status_dot(ui, pal.success);
                            ui.text(t!("dash-ul-short"))
                                .text_size(11.5)
                                .text_color(pal.success);
                        });
                    });
                };
                if rtl {
                    draw_legend(ui);
                    draw_title(ui);
                } else {
                    draw_title(ui);
                    draw_legend(ui);
                }
            });

        let down_slice: Vec<u64> = app.speed_down_history.iter().copied().collect();
        let up_slice: Vec<u64> = app.speed_up_history.iter().copied().collect();
        speed_sparkline_canvas(ui, &down_slice, &up_slice, 102.0);
    });
}

/// Smart 2-Tab Intelligence Card: Active Applications (with clean overflow menu instead of
/// 5 noisy pill buttons per row!) + Usage & Subscription Analytics (Donut + 7-Day + Quota).
fn render_activity_and_usage_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let app_count = snap.tunnel.apps.len();

    card_fill(ui, |ui| {
        // Card header: 2 clean tabs + live open connections count
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .gap(10)
            .children(|ui| {
                let mut draw_tabs = |ui: &mut Ui<'_>| {
                    let apps_lbl = if app_count > 0 {
                        format!("{} ({app_count})", t!("dash-tab-apps"))
                    } else {
                        t!("dash-tab-apps").to_string()
                    };
                    let stats_lbl = t!("dash-tab-stats").to_string();
                    ui.segmented(&mut app.home_tab).small().children(|g| {
                        if rtl {
                            g.item(HomeTab::Stats, &stats_lbl);
                            g.item(HomeTab::Apps, &apps_lbl);
                        } else {
                            g.item(HomeTab::Apps, &apps_lbl);
                            g.item(HomeTab::Stats, &stats_lbl);
                        }
                    });
                };
                let draw_meta = |ui: &mut Ui<'_>| {
                    ui.row().items_center().gap(8).children(|ui| {
                        if snap.tunnel.open_connections > 0 {
                            pill(
                                ui,
                                format!("{} {}", snap.tunnel.open_connections, t!("logs-open")),
                                pal.primary_hover,
                            );
                        }
                    });
                };
                if rtl {
                    draw_meta(ui);
                    draw_tabs(ui);
                } else {
                    draw_tabs(ui);
                    draw_meta(ui);
                }
            });

        hairline(ui);

        match app.home_tab {
            HomeTab::Apps => render_active_apps_tab(ui, app, snap),
            HomeTab::Stats => render_usage_and_quota_tab(ui, snap),
        }
    });
}

fn render_active_apps_tab(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();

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
            .gap(2)
            .items_stretch()
            .children(|ui| {
                for (row_idx, item) in snap.tunnel.apps.iter().enumerate() {
                    if row_idx > 0 {
                        hairline(ui);
                    }
                    let expanded = app.expanded_app.as_deref() == Some(item.process.as_str());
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
                    let total_bytes = item.direct_bytes.saturating_add(item.proxy_bytes);

                    ui.key(&item.process, |ui| {
                        ui.column()
                            .w_fill()
                            .px(6)
                            .py(8)
                            .gap(6)
                            .rounded(8)
                            .hover(|s| s.bg(pal.surface_elevated.alpha(0.70)))
                            .items_stretch()
                            .children(|ui| {
                                ui.row()
                                    .w_fill()
                                    .items_center()
                                    .justify_between()
                                    .gap(10)
                                    .children(|ui| {
                                        let draw_left = |ui: &mut Ui<'_>| {
                                            let (app_icon, app_tint) =
                                                app_process_badge(&item.process);
                                            let r = ui.row().w_fill().items_center().gap(8);
                                            let r = if rtl { r.justify_end() } else { r };
                                            r.children(|ui| {
                                                    let draw_badge = |ui: &mut Ui<'_>| {
                                                        ui.row()
                                                            .w(24)
                                                            .h(24)
                                                            .bg(app_tint.alpha(0.14))
                                                            .border(1, app_tint.alpha(0.24))
                                                            .rounded(6)
                                                            .items_center()
                                                            .justify_center()
                                                            .children(|ui| {
                                                                ui.icon(app_icon)
                                                                    .text_color(app_tint);
                                                            });
                                                    };
                                                    let draw_name = |ui: &mut Ui<'_>| {
                                                        ui.text(&item.process)
                                                            .font_semibold()
                                                            .mono()
                                                            .truncate()
                                                            .tooltip(&item.process);
                                                    };
                                                    let draw_tag = |ui: &mut Ui<'_>| {
                                                        if let Some(act) = active_override {
                                                            let (lbl, col) = match act {
                                                                RuleAction::Direct => (
                                                                    t!("dash-always-direct")
                                                                        .to_string(),
                                                                    pal.route_direct,
                                                                ),
                                                                RuleAction::Proxy => (
                                                                    t!("dash-always-proxy")
                                                                        .to_string(),
                                                                    pal.route_proxy,
                                                                ),
                                                                RuleAction::Block => (
                                                                    t!("rules-action-block")
                                                                        .to_string(),
                                                                    pal.route_block,
                                                                ),
                                                            };
                                                            pill(ui, lbl, col);
                                                        }
                                                    };
                                                    if rtl {
                                                        draw_tag(ui);
                                                        draw_name(ui);
                                                        draw_badge(ui);
                                                    } else {
                                                        draw_badge(ui);
                                                        draw_name(ui);
                                                        draw_tag(ui);
                                                    }
                                                });
                                        };

                                        let mut draw_right = |ui: &mut Ui<'_>| {
                                            ui.row().items_center().gap(8).children(|ui| {
                                                // Clean breakdown text + total
                                                let mut parts = Vec::new();
                                                if item.proxy_bytes > 0 {
                                                    parts.push(format!(
                                                        "{} {}",
                                                        t!("dash-proxy-label"),
                                                        format_bytes(item.proxy_bytes)
                                                    ));
                                                }
                                                if item.direct_bytes > 0 {
                                                    parts.push(format!(
                                                        "{} {}",
                                                        t!("dash-direct-label"),
                                                        format_bytes(item.direct_bytes)
                                                    ));
                                                }
                                                let summary = if parts.is_empty() {
                                                    format_bytes(total_bytes)
                                                } else {
                                                    parts.join(" · ")
                                                };
                                                let draw_summary = |ui: &mut Ui<'_>| {
                                                    ui.text(&summary)
                                                        .text_sm()
                                                        .muted()
                                                        .tabular_nums(true);
                                                };
                                                let mut draw_sites = |ui: &mut Ui<'_>| {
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
                                                };
                                                let mut draw_more = |ui: &mut Ui<'_>| {
                                                    let more = ui
                                                        .button(t!("dash-more-actions"))
                                                        .icon(IconName::More)
                                                        .icon_only()
                                                        .ghost()
                                                        .small()
                                                        .tooltip(t!("dash-more-actions"))
                                                        .response();
                                                    ui.dropdown_menu(&more)
                                                        .align(if rtl {
                                                            Align::Start
                                                        } else {
                                                            Align::End
                                                        })
                                                        .children(|ui| {
                                                            if ui
                                                                .menu_item(t!("dash-always-direct"))
                                                                .icon(IconName::ArrowRight)
                                                                .clicked()
                                                            {
                                                                pending_app_rule = Some((
                                                                    item.process.clone(),
                                                                    Some(RuleAction::Direct),
                                                                ));
                                                            }
                                                            if ui
                                                                .menu_item(t!("dash-always-proxy"))
                                                                .icon(IconName::Shield)
                                                                .clicked()
                                                            {
                                                                pending_app_rule = Some((
                                                                    item.process.clone(),
                                                                    Some(RuleAction::Proxy),
                                                                ));
                                                            }
                                                            if active_override.is_some()
                                                                && ui
                                                                    .menu_item(t!("dash-reset-rule"))
                                                                    .icon(IconName::RotateCcw)
                                                                    .clicked()
                                                            {
                                                                pending_app_rule = Some((
                                                                    item.process.clone(),
                                                                    None,
                                                                ));
                                                            }
                                                        });
                                                };

                                                if rtl {
                                                    draw_more(ui);
                                                    draw_sites(ui);
                                                    draw_summary(ui);
                                                } else {
                                                    draw_summary(ui);
                                                    draw_sites(ui);
                                                    draw_more(ui);
                                                }
                                            });
                                        };

                                        if rtl {
                                            draw_right(ui);
                                            draw_left(ui);
                                        } else {
                                            draw_left(ui);
                                            draw_right(ui);
                                        }
                                    });

                                // Sleek 4px dual-color ratio bar
                                traffic_ratio_bar(ui, item.direct_bytes, item.proxy_bytes);

                                if expanded && !item.hosts.is_empty() {
                                    inset(ui, |ui| {
                                        let col_host = t!("dash-col-host").to_string();
                                        let col_direct = t!("dash-direct-label").to_string();
                                        let col_proxy = t!("dash-proxy-label").to_string();
                                        let col_actions = t!("servers-col-actions").to_string();
                                        let cols = if rtl {
                                            [
                                                TableColumn::new(&col_actions).w(156),
                                                TableColumn::new(&col_proxy).w(62),
                                                TableColumn::new(&col_direct).w(62),
                                                TableColumn::new(&col_host).w_fill(),
                                            ]
                                        } else {
                                            [
                                                TableColumn::new(&col_host).w_fill(),
                                                TableColumn::new(&col_direct).w(62),
                                                TableColumn::new(&col_proxy).w(62),
                                                TableColumn::new(&col_actions).w(156),
                                            ]
                                        };
                                        ui.table(&cols, item.hosts.len()).show(|row, idx| {
                                            let h = &item.hosts[idx];
                                            let mut draw_actions = |ui: &mut Ui<'_>| {
                                                ui.row().gap(2).children(|ui| {
                                                    if ui
                                                        .button(t!("dash-direct-label"))
                                                        .ghost()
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
                                                        .ghost()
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
                                                        .icon(IconName::RotateCcw)
                                                        .icon_only()
                                                        .ghost()
                                                        .small()
                                                        .tooltip(t!("dash-reset-rule"))
                                                        .clicked()
                                                    {
                                                        pending_site_rule = Some((
                                                            item.process.clone(),
                                                            h.host.clone(),
                                                            None,
                                                        ));
                                                    }
                                                });
                                            };
                                            let draw_host = |ui: &mut Ui<'_>| {
                                                ui.text(&h.host)
                                                    .text_sm()
                                                    .mono()
                                                    .truncate()
                                                    .tooltip(&h.host);
                                            };
                                            if rtl {
                                                row.cell(|ui| draw_actions(ui));
                                                row.text(format_bytes(h.proxy_bytes));
                                                row.text(format_bytes(h.direct_bytes));
                                                row.cell(|ui| draw_host(ui));
                                            } else {
                                                row.cell(|ui| draw_host(ui));
                                                row.text(format_bytes(h.direct_bytes));
                                                row.text(format_bytes(h.proxy_bytes));
                                                row.cell(|ui| draw_actions(ui));
                                            }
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
}

fn render_usage_and_quota_tab(ui: &mut Ui<'_>, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let direct = snap.tunnel.direct_up_total + snap.tunnel.direct_down_total;
    let proxy = snap.tunnel.proxy_up_total + snap.tunnel.proxy_down_total;

    ui.row()
        .fill()
        .gap(16)
        .items_stretch()
        .children(|ui| {
            // Column A: Traffic Split Donut + Active Subscription Quota
            let draw_split = |ui: &mut Ui<'_>| {
                ui.column()
                    .w_fill()
                    .h_fill()
                    .gap(12)
                    .justify_center()
                    .items_stretch()
                    .children(|ui| {
                        ui.row().w_fill().items_center().gap(14).children(|ui| {
                            let draw_legend = |ui: &mut Ui<'_>| {
                                let col = ui.column().w_fill().gap(6);
                                let col = if rtl { col.items_end() } else { col.items_start() };
                                col.children(|ui| {
                                    ui.text(t!("dash-routing-split")).font_semibold();
                                    ui.row().items_center().gap(6).children(|ui| {
                                        let proxy_txt = format!(
                                            "{}: {}",
                                            t!("dash-proxy-label"),
                                            format_bytes(proxy)
                                        );
                                        if rtl {
                                            ui.text(&proxy_txt)
                                                .text_sm()
                                                .muted()
                                                .tabular_nums(true);
                                            status_dot(ui, pal.route_proxy);
                                        } else {
                                            status_dot(ui, pal.route_proxy);
                                            ui.text(&proxy_txt)
                                                .text_sm()
                                                .muted()
                                                .tabular_nums(true);
                                        }
                                    });
                                    ui.row().items_center().gap(6).children(|ui| {
                                        let direct_txt = format!(
                                            "{}: {}",
                                            t!("dash-direct-label"),
                                            format_bytes(direct)
                                        );
                                        if rtl {
                                            ui.text(&direct_txt)
                                                .text_sm()
                                                .muted()
                                                .tabular_nums(true);
                                            status_dot(ui, pal.route_direct);
                                        } else {
                                            status_dot(ui, pal.route_direct);
                                            ui.text(&direct_txt)
                                                .text_sm()
                                                .muted()
                                                .tabular_nums(true);
                                        }
                                    });
                                });
                            };
                            if rtl {
                                draw_legend(ui);
                                split_donut_ring(ui, direct, proxy, 76.0);
                            } else {
                                split_donut_ring(ui, direct, proxy, 76.0);
                                draw_legend(ui);
                            }
                        });

                        render_subscription_meter_inline(ui, snap);
                    });
            };

            // Column B: 7-Day Traffic Bar Chart
            let draw_7d = |ui: &mut Ui<'_>| {
                ui.column()
                    .w_fill()
                    .h_fill()
                    .gap(8)
                    .justify_center()
                    .items_stretch()
                    .children(|ui| {
                        let hist_title = t!("dash-history-title").to_string();
                        if rtl {
                            ui.text(&hist_title)
                                .font_semibold()
                                .text_align(rtl_right_align(&hist_title));
                        } else {
                            ui.text(&hist_title).font_semibold();
                        }
                        seven_day_chart(ui, &snap.persisted.traffic_history, 94.0);
                    });
            };

            if rtl {
                draw_7d(ui);
                v_hairline(ui, 140.0);
                draw_split(ui);
            } else {
                draw_split(ui);
                v_hairline(ui, 140.0);
                draw_7d(ui);
            }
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
    let has_usage = sub.total.is_some()
        || sub.upload.is_some()
        || sub.download.is_some()
        || sub.expire.is_some();
    if !has_usage && sub.info_notices.is_empty() {
        return;
    }

    let used = sub.used_bytes();
    let usage_txt = match sub.total {
        Some(total) if total > 0 => format!("{} / {}", format_bytes(used), format_bytes(total)),
        _ => format!("{} ({})", format_bytes(used), t!("dash-sub-unlimited")),
    };

    hairline(ui);
    if has_usage {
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
                    ui.row().items_center().gap(6).children(|ui| {
                        let draw_txt = |ui: &mut Ui<'_>| {
                            ui.text(&usage_txt)
                                .text_sm()
                                .muted()
                                .tabular_nums(true)
                                .truncate();
                        };
                        let draw_badge = |ui: &mut Ui<'_>| {
                            if sub.is_expired() {
                                pill(ui, t!("dash-sub-expired").to_string(), pal.danger);
                            } else if sub.is_low_data() {
                                pill(ui, t!("dash-sub-low").to_string(), pal.warning);
                            } else {
                                pill(ui, t!("dash-sub-active").to_string(), pal.success);
                            }
                        };
                        if rtl {
                            draw_badge(ui);
                            draw_txt(ui);
                        } else {
                            draw_txt(ui);
                            draw_badge(ui);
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

    if !sub.info_notices.is_empty() {
        for notice in sub.info_notices.iter().take(2) {
            let accent = if crate::ui::servers::is_update_or_version_notice(notice) {
                pal.warning
            } else {
                pal.route_direct
            };
            let short = if notice.chars().count() > 28 {
                format!("{}…", notice.chars().take(28).collect::<String>())
            } else {
                notice.clone()
            };
            let row = ui.row().w_fill().items_center();
            let row = if rtl { row.justify_end() } else { row };
            row.children(|ui| {
                crate::ui::components::pill_with_tooltip(ui, short, accent, notice);
            });
        }
    }
}

fn render_add_game_dialog(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    if !ui.is_dialog_open("add-game") {
        if !app.running_apps.is_empty() {
            app.running_apps.clear();
        }
        if !app.new_game_input.is_empty() {
            app.new_game_input.clear();
        }
        return;
    }

    let pal = theme::palette();
    let rtl = is_rtl();
    let mut add_exe: Option<String> = None;
    let running_apps = app.running_apps.clone();
    let existing = snap.persisted.settings.games.clone();

    ui.dialog("add-game")
        .title(t!("dash-games-add"))
        .children(|ui| {
            ui.column().w(440).gap(12).items_stretch().children(|ui| {
                ui.row().w_fill().gap(8).children(|ui| {
                    let mut submit_input = false;
                    let draw_btn = |ui: &mut Ui<'_>, app: &LoneShieldApp, submit: &mut bool| {
                        if ui
                            .button(t!("action-add"))
                            .primary()
                            .disabled(app.new_game_input.trim().is_empty())
                            .clicked()
                        {
                            *submit = true;
                        }
                    };
                    let draw_in = |ui: &mut Ui<'_>, app: &mut LoneShieldApp, submit: &mut bool| {
                        if ui
                            .text_input(&mut app.new_game_input)
                            .placeholder(t!("dash-games-placeholder"))
                            .w_fill()
                            .submitted()
                            && !app.new_game_input.trim().is_empty()
                        {
                            *submit = true;
                        }
                    };
                    if rtl {
                        draw_btn(ui, app, &mut submit_input);
                        draw_in(ui, app, &mut submit_input);
                    } else {
                        draw_in(ui, app, &mut submit_input);
                        draw_btn(ui, app, &mut submit_input);
                    }
                    if submit_input {
                        add_exe = Some(app.new_game_input.clone());
                    }
                });

                if !running_apps.is_empty() {
                    let run_hdr = t!("dash-games-running").to_string();
                    if rtl {
                        ui.text(&run_hdr)
                            .text_sm()
                            .muted()
                            .text_align(rtl_right_align(&run_hdr));
                    } else {
                        ui.text(&run_hdr).text_sm().muted();
                    }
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
                                        let draw_info = |ui: &mut Ui<'_>| {
                                            let c = ui.column().w_fill().gap(1);
                                            let c = if rtl { c.items_end() } else { c.items_start() };
                                            c.children(|ui| {
                                                ui.text(&ra.title)
                                                    .text_sm()
                                                    .font_medium()
                                                    .truncate();
                                                ui.text(&ra.exe)
                                                    .text_sm()
                                                    .mono()
                                                    .muted()
                                                    .truncate();
                                            });
                                        };
                                        let mut draw_add = |ui: &mut Ui<'_>| {
                                            if ui
                                                .button(t!("action-add"))
                                                .outline()
                                                .small()
                                                .disabled(already)
                                                .clicked()
                                            {
                                                add_exe = Some(ra.exe.clone());
                                            }
                                        };
                                        if rtl {
                                            draw_add(ui);
                                            draw_info(ui);
                                        } else {
                                            draw_info(ui);
                                            draw_add(ui);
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

/// Maps well-known Windows process names to a semantic category icon + soft accent color.
pub fn app_process_badge(process: &str) -> (IconName, Color) {
    let pal = theme::palette();
    let lower = process.to_ascii_lowercase();
    if [
        "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "zen", "tor",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        (IconName::Globe, pal.route_direct)
    } else if [
        "telegram", "discord", "slack", "whatsapp", "teams", "skype", "signal", "viber",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        (IconName::MessageCircle, pal.primary_hover)
    } else if [
        "spotify", "vlc", "music", "itunes", "netflix", "mpv", "obs", "youtube",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        (IconName::Music, pal.success)
    } else if [
        "code", "cursor", "windsurf", "idea", "rustrover", "pycharm", "git", "node", "cargo",
        "rustc", "python", "docker", "wt.exe", "pwsh", "powershell", "cmd.exe", "ssh",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        (IconName::Terminal, pal.warning)
    } else if [
        "steam", "epic", "riot", "valorant", "cs2", "dota", "battle.net", "ea", "ubisoft",
        "minecraft", "roblox", "gta",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        (IconName::Zap, Color::hex(0xF43F5E))
    } else {
        (IconName::Layers, pal.text_secondary)
    }
}
