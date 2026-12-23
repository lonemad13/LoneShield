//! LoneShield v3.0 Modern Servers & Subscriptions Workspace:
//! Dual Grid (calm 2-row hover cards with emerald leading accent bar) + List (compact v2rayN-style
//! scannable rows), dual HTTP 1-RTT / TCPing ping switcher, slim pinned subscription strip,
//! and clean unified Add Connection sheet.

use crate::core::ConnectionState;
use crate::parser::uri::encode_uri;
use crate::parser::{looks_like_subscription_url, parse_import_text};
use crate::service::AppSnapshot;
use crate::state::{PingMode, ServerNode};
use crate::ui::components::{
    card, card_fill, hairline, page_banner, pill, pill_with_tooltip, qr_code_canvas,
    rtl_dialog_actions, rtl_field, signal_bars, static_page, v_hairline,
};
use crate::ui::flags::{country_flag_canvas, extract_country_and_clean_name};
use crate::ui::locale::{
    country_search_keywords, format_bytes, is_rtl, normalize_search, rtl_right_align,
};
use crate::ui::{theme, LoneShieldApp, Page, ServerGroupFilter, ServerSortMode, ServerViewMode};
use cpui::{t, Align, CursorIcon, IconName, Ui};

pub fn render_servers(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let dark = theme::is_dark();
    let rtl = is_rtl();
    let running = snap.tunnel.state.is_active();
    let transitioning = app.is_tunnel_busy()
        || matches!(
            snap.tunnel.state,
            ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
        );
    let latencies = app.ctrl.latencies_snapshot();
    let speeds = app.ctrl.speeds_snapshot();

    let fav_count = snap.persisted.servers.iter().filter(|s| s.favorite).count();
    let manual_count = snap
        .persisted
        .servers
        .iter()
        .filter(|s| s.subscription_id.is_none())
        .count();
    let has_subs = !snap.persisted.subscriptions.is_empty();

    // Auto-reset group filter if its backing subscription or favorite set disappeared
    match &app.server_group_filter {
        ServerGroupFilter::Favorites if fav_count == 0 => {
            app.server_group_filter = ServerGroupFilter::All;
        }
        ServerGroupFilter::Manual if manual_count == 0 || !has_subs => {
            app.server_group_filter = ServerGroupFilter::All;
        }
        ServerGroupFilter::Subscription(sid)
            if !snap.persisted.subscriptions.iter().any(|sub| &sub.id == sid) =>
        {
            app.server_group_filter = ServerGroupFilter::All;
        }
        _ => {}
    }

    let mut proto_list: Vec<String> = Vec::new();
    for s in &snap.persisted.servers {
        let lbl = s.protocol.protocol_label().to_string();
        if !proto_list.contains(&lbl) {
            proto_list.push(lbl);
        }
    }
    if !app.server_proto_filter.is_empty()
        && !proto_list
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&app.server_proto_filter))
    {
        app.server_proto_filter.clear();
    }

    let auto_effective =
        snap.persisted.settings.auto_select_fastest && snap.persisted.servers.len() >= 2;
    let query = normalize_search(&app.server_search);
    let proto_filter = app.server_proto_filter.clone();
    let group_filter = app.server_group_filter.clone();
    let mut filtered: Vec<ServerNode> = snap
        .persisted
        .servers
        .iter()
        .filter(|s| {
            let matches_group = match &group_filter {
                ServerGroupFilter::All => true,
                ServerGroupFilter::Favorites => s.favorite,
                ServerGroupFilter::Manual => s.subscription_id.is_none(),
                ServerGroupFilter::Subscription(sid) => {
                    s.subscription_id.as_deref() == Some(sid.as_str())
                }
            };
            let matches_proto = proto_filter.is_empty()
                || s.protocol
                    .protocol_label()
                    .eq_ignore_ascii_case(&proto_filter);
            let matches_text = if query.is_empty() {
                true
            } else {
                let (cc, clean) = extract_country_and_clean_name(&s.name);
                normalize_search(&s.name).contains(&query)
                    || normalize_search(&clean).contains(&query)
                    || normalize_search(&s.server).contains(&query)
                    || normalize_search(s.protocol.protocol_label()).contains(&query)
                    || cc
                        .as_deref()
                        .map(country_search_keywords)
                        .is_some_and(|kw| normalize_search(kw).contains(&query))
            };
            matches_group && matches_proto && matches_text
        })
        .cloned()
        .collect();

    // Collect tested-and-failed (dead/timeout) servers in the active view that are safe to delete
    let dead_ids: Vec<String> = filtered
        .iter()
        .filter(|s| {
            let is_active = !auto_effective
                && snap.persisted.active_server_id.as_deref() == Some(s.id.as_str());
            let delete_locked = running
                && (is_active
                    || snap.tunnel.auto_select_active
                    || snap.tunnel.server_id.as_deref() == Some(s.id.as_str()));
            !delete_locked && matches!(latencies.get(&s.id), Some(None))
        })
        .map(|s| s.id.clone())
        .collect();

    // Favorites ALWAYS float cleanly to the top within the chosen sort order!
    match app.server_sort {
        ServerSortMode::Default => {
            filtered.sort_by_key(|s| !s.favorite);
        }
        ServerSortMode::FastestPing => {
            filtered.sort_by_key(|s| {
                let ping_key = match latencies.get(&s.id).copied() {
                    Some(Some(ms)) => (0u8, ms),
                    None => (1u8, u64::MAX),
                    Some(None) => (2u8, u64::MAX),
                };
                (!s.favorite, ping_key)
            });
        }
        ServerSortMode::Name => {
            filtered.sort_by(|a, b| {
                (!a.favorite).cmp(&(!b.favorite)).then_with(|| {
                    let (_, na) = extract_country_and_clean_name(&a.name);
                    let (_, nb) = extract_country_and_clean_name(&b.name);
                    na.to_ascii_lowercase().cmp(&nb.to_ascii_lowercase())
                })
            });
        }
    }

    let mut select_id: Option<String> = None;
    let mut fav_toggle_id: Option<String> = None;
    let mut test_id: Option<String> = None;
    let mut speed_id: Option<String> = None;
    let mut share_node: Option<(String, String)> = None;
    let mut edit_node: Option<ServerNode> = None;
    let mut ask_delete_id: Option<String> = None;
    let mut ask_delete_dead = false;
    let mut open_add = false;
    let mut do_paste = false;

    static_page(ui, |ui| {
        page_banner(
            ui,
            t!("servers-title").to_string(),
            t!("servers-subtitle").to_string(),
            |ui| {
                if ui
                    .button(t!("nav-add-connection"))
                    .icon(IconName::Plus)
                    .primary()
                    .small()
                    .clicked()
                {
                    open_add = true;
                }
                if ui
                    .button(t!("servers-paste"))
                    .icon(IconName::Clipboard)
                    .icon_only()
                    .outline()
                    .small()
                    .tooltip(t!("servers-paste-tip"))
                    .clicked()
                {
                    do_paste = true;
                }
                if !snap.persisted.subscriptions.is_empty()
                    && ui
                        .button(t!("servers-update-all"))
                        .icon(IconName::Refresh)
                        .outline()
                        .small()
                        .loading(app.is_busy("refresh-all"))
                        .clicked()
                {
                    app.trigger_refresh_all_subs();
                }
                if !snap.persisted.servers.is_empty() {
                    let test_all_busy = app.is_busy("test-all");
                    let fastest_busy = app.is_busy("fastest");
                    if ui
                        .button(t!("servers-test-all"))
                        .icon(IconName::Zap)
                        .outline()
                        .small()
                        .disabled(fastest_busy)
                        .loading(test_all_busy)
                        .clicked()
                    {
                        app.trigger_test_all();
                    }
                    if ui
                        .button(t!("servers-use-fastest"))
                        .icon(IconName::Sparkle)
                        .outline()
                        .small()
                        .disabled(transitioning || test_all_busy)
                        .loading(fastest_busy)
                        .clicked()
                    {
                        app.trigger_select_fastest();
                    }
                }
                if !dead_ids.is_empty()
                    && ui
                        .button(t!("servers-remove-dead", count = dead_ids.len()))
                        .icon(IconName::Trash)
                        .icon_only()
                        .danger()
                        .small()
                        .tooltip(t!("servers-remove-dead", count = dead_ids.len()))
                        .clicked()
                {
                    ask_delete_dead = true;
                }
            },
        );

        // Unified Sleek Filter, Ping Mode & View Mode Toolbar (2 clean compact rows when multi-protocol)
        ui.column()
            .w_fill()
            .px(10)
            .py(8)
            .gap(6)
            .bg(pal.surface)
            .border(1, pal.border)
            .rounded(12)
            .items_stretch()
            .children(|ui| {
                ui.row().w_fill().gap(7).items_center().children(|ui| {
                    let draw_search = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.text_input(&mut app.server_search)
                            .placeholder(t!("servers-search-placeholder"))
                            .w_fill();
                    };

                    let draw_controls = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.row().items_center().gap(7).children(|ui| {
                            let draw_ping_mode = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                                let mut ping_mode = snap.persisted.settings.ping_mode;
                                if ui.segmented(&mut ping_mode).small().children(|g| {
                                    if rtl {
                                        g.item(PingMode::Tcp, t!("ping-mode-tcp"));
                                        g.item(PingMode::RealDelay, t!("ping-mode-http"));
                                    } else {
                                        g.item(PingMode::RealDelay, t!("ping-mode-http"));
                                        g.item(PingMode::Tcp, t!("ping-mode-tcp"));
                                    }
                                }) {
                                    app.update_settings(|s| s.ping_mode = ping_mode);
                                }
                            };

                            let draw_sort = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                                let sort_lbl = match app.server_sort {
                                    ServerSortMode::Default => t!("servers-sort-default").to_string(),
                                    ServerSortMode::FastestPing => t!("servers-sort-ping").to_string(),
                                    ServerSortMode::Name => t!("servers-sort-name").to_string(),
                                };
                                let sort_btn = ui.button(&sort_lbl).icon(IconName::Sort).small();
                                let sort_resp = if app.server_sort != ServerSortMode::Default {
                                    sort_btn.outline()
                                } else {
                                    sort_btn.ghost()
                                };
                                if sort_resp.clicked() {
                                    app.server_sort = match app.server_sort {
                                        ServerSortMode::Default => ServerSortMode::FastestPing,
                                        ServerSortMode::FastestPing => ServerSortMode::Name,
                                        ServerSortMode::Name => ServerSortMode::Default,
                                    };
                                }
                            };

                            let draw_view = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                                ui.row().items_center().gap(2).children(|ui| {
                                    let cards_btn = ui
                                        .button(t!("servers-view-cards"))
                                        .icon(IconName::Modules)
                                        .icon_only()
                                        .small()
                                        .tooltip(t!("servers-view-cards"));
                                    let cards_resp = if app.server_view == ServerViewMode::Cards {
                                        cards_btn.primary()
                                    } else {
                                        cards_btn.ghost()
                                    };
                                    if cards_resp.clicked() {
                                        app.server_view = ServerViewMode::Cards;
                                    }

                                    let list_btn = ui
                                        .button(t!("servers-view-list"))
                                        .icon(IconName::List)
                                        .icon_only()
                                        .small()
                                        .tooltip(t!("servers-view-list"));
                                    let list_resp = if app.server_view == ServerViewMode::List {
                                        list_btn.primary()
                                    } else {
                                        list_btn.ghost()
                                    };
                                    if list_resp.clicked() {
                                        app.server_view = ServerViewMode::List;
                                    }
                                });
                            };

                            let draw_auto = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                                if snap.persisted.servers.len() >= 2 {
                                    let mut auto_on = snap.persisted.settings.auto_select_fastest;
                                    if ui
                                        .switch(&mut auto_on, t!("tray-auto-fastest"))
                                        .disabled(transitioning)
                                        .changed()
                                    {
                                        app.trigger_set_auto_select(auto_on);
                                    }
                                }
                            };

                            if rtl {
                                if snap.persisted.servers.len() >= 2 {
                                    draw_auto(ui, app);
                                    v_hairline(ui, 18.0);
                                }
                                draw_view(ui, app);
                                v_hairline(ui, 18.0);
                                draw_sort(ui, app);
                                v_hairline(ui, 18.0);
                                draw_ping_mode(ui, app);
                            } else {
                                draw_ping_mode(ui, app);
                                v_hairline(ui, 18.0);
                                draw_sort(ui, app);
                                v_hairline(ui, 18.0);
                                draw_view(ui, app);
                                if snap.persisted.servers.len() >= 2 {
                                    v_hairline(ui, 18.0);
                                    draw_auto(ui, app);
                                }
                            }
                        });
                    };

                    if rtl {
                        draw_controls(ui, app);
                        draw_search(ui, app);
                    } else {
                        draw_search(ui, app);
                        draw_controls(ui, app);
                    }
                });

                let show_group_tabs = has_subs || fav_count > 0;
                let show_proto_chips = proto_list.len() > 1;
                if show_group_tabs || show_proto_chips {
                    hairline(ui);
                    ui.flow().w_fill().gap(6).children(|ui| {
                        let draw_groups = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                            if !show_group_tabs {
                                return;
                            }
                            ui.flow().gap(4).children(|ui| {
                                let mut items: Vec<(ServerGroupFilter, String, bool)> = vec![(
                                    ServerGroupFilter::All,
                                    format!(
                                        "{} ({})",
                                        t!("logs-filter-all"),
                                        snap.persisted.servers.len()
                                    ),
                                    false,
                                )];
                                if fav_count > 0 {
                                    items.push((
                                        ServerGroupFilter::Favorites,
                                        format!(
                                            "{} ({fav_count})",
                                            t!("servers-filter-favorites")
                                        ),
                                        true,
                                    ));
                                }
                                for sub in &snap.persisted.subscriptions {
                                    let cnt = snap
                                        .persisted
                                        .servers
                                        .iter()
                                        .filter(|s| {
                                            s.subscription_id.as_deref()
                                                == Some(sub.id.as_str())
                                        })
                                        .count();
                                    items.push((
                                        ServerGroupFilter::Subscription(sub.id.clone()),
                                        format!("{} ({cnt})", sub.name),
                                        false,
                                    ));
                                }
                                if has_subs && manual_count > 0 {
                                    items.push((
                                        ServerGroupFilter::Manual,
                                        format!(
                                            "{} ({manual_count})",
                                            t!("servers-filter-manual")
                                        ),
                                        false,
                                    ));
                                }

                                let draw_g_btn = |ui: &mut Ui<'_>,
                                                  app: &mut LoneShieldApp,
                                                  filt: &ServerGroupFilter,
                                                  lbl: &str,
                                                  star: bool| {
                                    let active = app.server_group_filter == *filt;
                                    let btn = ui.button(lbl).small();
                                    let btn = if star {
                                        if rtl {
                                            btn.icon_end(IconName::Star)
                                        } else {
                                            btn.icon(IconName::Star)
                                        }
                                    } else {
                                        btn
                                    };
                                    let resp = if active { btn.primary() } else { btn.ghost() };
                                    if resp.clicked() {
                                        app.server_group_filter = filt.clone();
                                    }
                                };
                                if rtl {
                                    for (f, lbl, star) in items.iter().rev() {
                                        draw_g_btn(ui, app, f, lbl, *star);
                                    }
                                } else {
                                    for (f, lbl, star) in &items {
                                        draw_g_btn(ui, app, f, lbl, *star);
                                    }
                                }
                            });
                        };

                        let draw_protos = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                            if !show_proto_chips {
                                return;
                            }
                            ui.flow().gap(3).children(|ui| {
                                let draw_all = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                                    let all_btn = ui.button(t!("logs-filter-all")).small();
                                    let all_resp = if app.server_proto_filter.is_empty() {
                                        all_btn.outline()
                                    } else {
                                        all_btn.ghost()
                                    };
                                    if all_resp.clicked() {
                                        app.server_proto_filter.clear();
                                    }
                                };
                                let draw_proto_btn =
                                    |ui: &mut Ui<'_>, app: &mut LoneShieldApp, proto: &String| {
                                        let active = app.server_proto_filter == *proto;
                                        let btn = ui.button(proto).small();
                                        let resp = if active {
                                            btn.outline()
                                        } else {
                                            btn.ghost()
                                        };
                                        if resp.clicked() {
                                            app.server_proto_filter = proto.clone();
                                        }
                                    };
                                if rtl {
                                    for proto in proto_list.iter().rev() {
                                        draw_proto_btn(ui, app, proto);
                                    }
                                    draw_all(ui, app);
                                } else {
                                    draw_all(ui, app);
                                    for proto in &proto_list {
                                        draw_proto_btn(ui, app, proto);
                                    }
                                }
                            });
                        };

                        if rtl {
                            draw_protos(ui, app);
                            draw_groups(ui, app);
                        } else {
                            draw_groups(ui, app);
                            draw_protos(ui, app);
                        }
                    });
                }
            });

        // Slim live progress strip during batch ping or subscription refresh (0px height when idle)
        let probing = app.is_busy("test-all") || app.is_busy("fastest");
        let refreshing_subs = app.is_busy("refresh-all");
        if probing || refreshing_subs {
            let (done, total) = app.ctrl.ping_progress();
            let (label, frac) = if probing && total > 0 {
                let clamped = done.min(total);
                (
                    t!("servers-ping-progress", done = clamped, total = total).to_string(),
                    Some(clamped as f64 / total as f64),
                )
            } else if probing {
                (t!("servers-ping-starting").to_string(), None)
            } else {
                (t!("servers-subs-refreshing").to_string(), None)
            };
            ui.row()
                .w_fill()
                .px(12)
                .py(6)
                .gap(10)
                .bg(pal.primary.alpha(if dark { 0.10 } else { 0.07 }))
                .border(1, pal.primary.alpha(0.28))
                .rounded(10)
                .items_center()
                .children(|ui| {
                    let draw_lbl = |ui: &mut Ui<'_>| {
                        ui.row().items_center().gap(6).children(|ui| {
                            if rtl {
                                ui.text(&label)
                                    .text_sm()
                                    .font_medium()
                                    .text_color(pal.primary_hover)
                                    .tabular_nums(true);
                                ui.icon(if probing {
                                    IconName::Zap
                                } else {
                                    IconName::Refresh
                                })
                                .text_color(pal.primary_hover);
                            } else {
                                ui.icon(if probing {
                                    IconName::Zap
                                } else {
                                    IconName::Refresh
                                })
                                .text_color(pal.primary_hover);
                                ui.text(&label)
                                    .text_sm()
                                    .font_medium()
                                    .text_color(pal.primary_hover)
                                    .tabular_nums(true);
                            }
                        });
                    };
                    if rtl {
                        ui.progress(frac).w_fill();
                        draw_lbl(ui);
                    } else {
                        draw_lbl(ui);
                        ui.progress(frac).w_fill();
                    }
                });
        }

        // Dedicated Server Viewport (fills remaining height; internal scroll ONLY when needed)
        if snap.persisted.servers.is_empty() {
            card_fill(ui, |ui| {
                ui.column()
                    .fill()
                    .gap(12)
                    .items_center()
                    .justify_center()
                    .children(|ui| {
                        ui.icon(IconName::Server).text_color(pal.text_faint);
                        ui.text(t!("servers-empty"))
                            .text_sm()
                            .muted()
                            .text_align(Align::Center);
                        if ui
                            .button(t!("nav-add-connection"))
                            .icon(IconName::Plus)
                            .primary()
                            .clicked()
                        {
                            open_add = true;
                        }
                    });
            });
        } else if filtered.is_empty() {
            card_fill(ui, |ui| {
                ui.column()
                    .fill()
                    .gap(12)
                    .items_center()
                    .justify_center()
                    .children(|ui| {
                        ui.icon(IconName::Search).text_color(pal.text_faint);
                        ui.text(t!("servers-no-matches"))
                            .text_sm()
                            .muted()
                            .text_align(Align::Center);
                        if ui
                            .button(t!("action-clear-filters"))
                            .outline()
                            .small()
                            .clicked()
                        {
                            app.server_search.clear();
                            app.server_proto_filter.clear();
                            app.server_group_filter = ServerGroupFilter::All;
                        }
                    });
            });
        } else {
            match app.server_view {
                ServerViewMode::Cards => {
                    ui.scroll().fill().children(|ui| {
                        ui.grid(320).gap(10).children(|ui| {
                            for s in &filtered {
                                let is_active = !auto_effective
                                    && snap.persisted.active_server_id.as_deref()
                                        == Some(s.id.as_str());
                                let delete_locked = running
                                    && (is_active
                                        || snap.tunnel.auto_select_active
                                        || snap.tunnel.server_id.as_deref()
                                            == Some(s.id.as_str()));
                                let lat_entry = latencies.get(&s.id).copied();
                                let spd_entry = speeds.get(&s.id).cloned();
                                let (flag_code, display_name) =
                                    extract_country_and_clean_name(&s.name);
                                let card_bg = if is_active {
                                    pal.success.alpha(if dark { 0.09 } else { 0.07 })
                                } else {
                                    pal.surface
                                };
                                let hover_bg = if is_active {
                                    pal.success.alpha(if dark { 0.13 } else { 0.11 })
                                } else {
                                    pal.surface_elevated
                                };

                                ui.key(&s.id, |ui| {
                                    let (_, card_resp) = ui
                                        .row()
                                        .w_fill()
                                        .p(12)
                                        .gap(10)
                                        .bg(card_bg)
                                        .border(
                                            1,
                                            if is_active {
                                                pal.success.alpha(0.36)
                                            } else {
                                                pal.border
                                            },
                                        )
                                        .rounded(12)
                                        .items_stretch()
                                        .hover(move |st| st.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            let draw_accent = |ui: &mut Ui<'_>| {
                                                if is_active {
                                                    ui.column()
                                                        .w(3)
                                                        .h_fill()
                                                        .bg(pal.success)
                                                        .rounded(99)
                                                        .children(|_| {});
                                                }
                                            };
                                            let mut draw_body = |ui: &mut Ui<'_>| {
                                                ui.column()
                                                    .w_fill()
                                                    .gap(8)
                                                    .items_stretch()
                                                    .children(|ui| {
                                                        // Row 1: Flag + Bold Name + Protocol tag | Signal + Ping
                                                        ui.row()
                                                            .w_fill()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(8)
                                                            .children(|ui| {
                                                                let mut draw_name = |ui: &mut Ui<'_>| {
                                                                    let r = ui
                                                                        .row()
                                                                        .w_fill()
                                                                        .items_center()
                                                                        .gap(6);
                                                                    let r = if rtl {
                                                                        r.justify_end()
                                                                    } else {
                                                                        r
                                                                    };
                                                                    r.children(|ui| {
                                                                        if rtl {
                                                                            ui.text(
                                                                                s.protocol
                                                                                    .protocol_label(
                                                                                    ),
                                                                            )
                                                                            .text_size(11)
                                                                            .text_color(
                                                                                pal.route_proxy,
                                                                            );
                                                                            ui.text(&display_name)
                                                                                .font_semibold()
                                                                                .truncate();
                                                                            if let Some(cc) =
                                                                                &flag_code
                                                                            {
                                                                                country_flag_canvas(
                                                                                    ui, cc,
                                                                                );
                                                                            }
                                                                            if favorite_star_btn(
                                                                                ui,
                                                                                s.favorite,
                                                                            ) {
                                                                                fav_toggle_id =
                                                                                    Some(s.id.clone());
                                                                            }
                                                                        } else {
                                                                            if favorite_star_btn(
                                                                                ui,
                                                                                s.favorite,
                                                                            ) {
                                                                                fav_toggle_id =
                                                                                    Some(s.id.clone());
                                                                            }
                                                                            if let Some(cc) =
                                                                                &flag_code
                                                                            {
                                                                                country_flag_canvas(
                                                                                    ui, cc,
                                                                                );
                                                                            }
                                                                            ui.text(&display_name)
                                                                                .font_semibold()
                                                                                .truncate();
                                                                            ui.text(
                                                                                s.protocol
                                                                                    .protocol_label(
                                                                                    ),
                                                                            )
                                                                            .text_size(11)
                                                                            .text_color(
                                                                                pal.route_proxy,
                                                                            );
                                                                        }
                                                                    });
                                                                };
                                                                let draw_sig = |ui: &mut Ui<'_>| {
                                                                    ui.row()
                                                                        .items_center()
                                                                        .gap(6)
                                                                        .children(|ui| {
                                                                            signal_bars(
                                                                                ui, lat_entry,
                                                                            );
                                                                            match lat_entry {
                                                                                Some(Some(ms)) => {
                                                                                    pill(
                                                                                        ui,
                                                                                        format!("{ms} ms"),
                                                                                        theme::latency_color(ms),
                                                                                    );
                                                                                }
                                                                                Some(None) => {
                                                                                    pill(
                                                                                        ui,
                                                                                        t!("dash-no-answer").to_string(),
                                                                                        pal.danger,
                                                                                    );
                                                                                }
                                                                                None => {}
                                                                            }
                                                                        });
                                                                };
                                                                if rtl {
                                                                    draw_sig(ui);
                                                                    draw_name(ui);
                                                                } else {
                                                                    draw_name(ui);
                                                                    draw_sig(ui);
                                                                }
                                                            });

                                                        // Row 2: Muted mono endpoint + speed | Compact inline actions
                                                        ui.row()
                                                            .w_fill()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(8)
                                                            .children(|ui| {
                                                                let draw_addr = |ui: &mut Ui<'_>| {
                                                                    let r = ui
                                                                        .row()
                                                                        .w_fill()
                                                                        .items_center()
                                                                        .gap(8);
                                                                    let r = if rtl {
                                                                        r.justify_end()
                                                                    } else {
                                                                        r
                                                                    };
                                                                    r.children(|ui| {
                                                                        if let Some(sp) = &spd_entry
                                                                        {
                                                                            ui.text(format!(
                                                                                "↓{:.0}\u{00A0}↑{:.0}M",
                                                                                sp.download_mbps,
                                                                                sp.upload_mbps
                                                                            ))
                                                                            .text_size(11)
                                                                            .text_color(
                                                                                pal.route_direct,
                                                                            )
                                                                            .tabular_nums(true);
                                                                        }
                                                                        ui.text(s.address_display())
                                                                            .text_sm()
                                                                            .mono()
                                                                            .muted()
                                                                            .truncate();
                                                                    });
                                                                };
                                                                let mut draw_ops =
                                                                    |ui: &mut Ui<'_>| {
                                                                        render_server_row_actions(
                                                                            ui,
                                                                            app,
                                                                            s,
                                                                            &display_name,
                                                                            is_active,
                                                                            transitioning,
                                                                            delete_locked,
                                                                            rtl,
                                                                            &mut select_id,
                                                                            &mut test_id,
                                                                            &mut speed_id,
                                                                            &mut share_node,
                                                                            &mut edit_node,
                                                                            &mut ask_delete_id,
                                                                        );
                                                                    };
                                                                if rtl {
                                                                    draw_ops(ui);
                                                                    draw_addr(ui);
                                                                } else {
                                                                    draw_addr(ui);
                                                                    draw_ops(ui);
                                                                }
                                                            });
                                                    });
                                            };

                                            if rtl {
                                                draw_body(ui);
                                                draw_accent(ui);
                                            } else {
                                                draw_accent(ui);
                                                draw_body(ui);
                                            }
                                        });

                                    if !is_active && !transitioning {
                                        if card_resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if card_resp.clicked() {
                                            select_id = Some(s.id.clone());
                                        }
                                    }
                                });
                            }
                        });
                    });
                }

                ServerViewMode::List => {
                    // Compact v2rayN-style High-Density Scannable List View
                    card_fill(ui, |ui| {
                        // Header row (exact matching widths & horizontal anchors as data rows!)
                        ui.row()
                            .w_fill()
                            .px(10)
                            .py(2)
                            .gap(10)
                            .items_center()
                            .children(|ui| {
                                let draw_h_srv = |ui: &mut Ui<'_>| {
                                    let r = ui.row().w_fill().items_center();
                                    let r = if rtl { r.justify_end() } else { r };
                                    r.children(|ui| {
                                        ui.text(t!("servers-col-server")).text_sm().muted();
                                    });
                                };
                                let draw_h_proto = |ui: &mut Ui<'_>| {
                                    let r = ui.row().w(78).items_center();
                                    let r = if rtl { r.justify_end() } else { r };
                                    r.children(|ui| {
                                        ui.text(t!("servers-col-proto")).text_sm().muted();
                                    });
                                };
                                let draw_h_addr = |ui: &mut Ui<'_>| {
                                    // Match LTR monospace endpoint anchor in both LTR & RTL
                                    ui.row().w(182).items_center().justify_start().children(|ui| {
                                        ui.text(t!("servers-col-address")).text_sm().muted();
                                    });
                                };
                                let draw_h_ping = |ui: &mut Ui<'_>| {
                                    ui.row().w(104).items_center().justify_center().children(|ui| {
                                        ui.text(t!("servers-col-ping")).text_sm().muted();
                                    });
                                };
                                let draw_h_ops = |ui: &mut Ui<'_>| {
                                    let r = ui.row().w(146).items_center();
                                    let r = if rtl { r.justify_start() } else { r.justify_end() };
                                    r.children(|ui| {
                                        ui.text(t!("servers-col-actions")).text_sm().muted();
                                    });
                                };
                                if rtl {
                                    draw_h_ops(ui);
                                    draw_h_ping(ui);
                                    draw_h_addr(ui);
                                    draw_h_proto(ui);
                                    draw_h_srv(ui);
                                } else {
                                    draw_h_srv(ui);
                                    draw_h_proto(ui);
                                    draw_h_addr(ui);
                                    draw_h_ping(ui);
                                    draw_h_ops(ui);
                                }
                            });

                        hairline(ui);

                        ui.scroll().fill().children(|ui| {
                            ui.column()
                                .w_fill()
                                .gap(2)
                                .items_stretch()
                                .children(|ui| {
                                    for (idx, s) in filtered.iter().enumerate() {
                                        if idx > 0 {
                                            hairline(ui);
                                        }
                                        let is_active = !auto_effective
                                            && snap.persisted.active_server_id.as_deref()
                                                == Some(s.id.as_str());
                                        let delete_locked = running
                                            && (is_active
                                                || snap.tunnel.auto_select_active
                                                || snap.tunnel.server_id.as_deref()
                                                    == Some(s.id.as_str()));
                                        let lat_entry = latencies.get(&s.id).copied();
                                        let (flag_code, display_name) =
                                            extract_country_and_clean_name(&s.name);
                                        let row_bg = if is_active {
                                            pal.success.alpha(if dark { 0.11 } else { 0.08 })
                                        } else {
                                            cpui::Color::hex(0x000000).alpha(0.0)
                                        };
                                        let hover_bg = if is_active {
                                            pal.success.alpha(if dark { 0.15 } else { 0.12 })
                                        } else {
                                            pal.surface_elevated
                                        };

                                        ui.key(&s.id, |ui| {
                                            let (_, resp) = ui
                                                .row()
                                                .w_fill()
                                                .h(42)
                                                .px(10)
                                                .gap(10)
                                                .bg(row_bg)
                                                .rounded(8)
                                                .items_center()
                                                .hover(move |st| st.bg(hover_bg))
                                                .children_with_response(|ui| {
                                                    let mut draw_srv = |ui: &mut Ui<'_>| {
                                                        let r = ui
                                                            .row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(6);
                                                        let r = if rtl { r.justify_end() } else { r };
                                                        r.children(|ui| {
                                                            if rtl {
                                                                ui.text(&display_name)
                                                                    .font_semibold()
                                                                    .truncate();
                                                                if let Some(cc) = &flag_code {
                                                                    country_flag_canvas(ui, cc);
                                                                }
                                                                if favorite_star_btn(ui, s.favorite)
                                                                {
                                                                    fav_toggle_id =
                                                                        Some(s.id.clone());
                                                                }
                                                            } else {
                                                                if favorite_star_btn(ui, s.favorite)
                                                                {
                                                                    fav_toggle_id =
                                                                        Some(s.id.clone());
                                                                }
                                                                if let Some(cc) = &flag_code {
                                                                    country_flag_canvas(ui, cc);
                                                                }
                                                                ui.text(&display_name)
                                                                    .font_semibold()
                                                                    .truncate();
                                                            }
                                                        });
                                                    };
                                                    let draw_proto = |ui: &mut Ui<'_>| {
                                                        let r = ui.row().w(78).items_center();
                                                        let r = if rtl { r.justify_end() } else { r };
                                                        r.children(|ui| {
                                                            pill(
                                                                ui,
                                                                s.protocol
                                                                    .protocol_label()
                                                                    .to_string(),
                                                                pal.route_proxy,
                                                            );
                                                        });
                                                    };
                                                    let draw_addr = |ui: &mut Ui<'_>| {
                                                        ui.row()
                                                            .w(182)
                                                            .items_center()
                                                            .justify_start()
                                                            .children(|ui| {
                                                                ui.text(s.address_display())
                                                                    .text_sm()
                                                                    .mono()
                                                                    .muted()
                                                                    .truncate();
                                                            });
                                                    };
                                                    let draw_ping = |ui: &mut Ui<'_>| {
                                                        ui.row()
                                                            .w(104)
                                                            .items_center()
                                                            .justify_center()
                                                            .gap(6)
                                                            .children(|ui| {
                                                            signal_bars(ui, lat_entry);
                                                            match lat_entry {
                                                                Some(Some(ms)) => {
                                                                    ui.text(format!("{ms} ms"))
                                                                        .text_sm()
                                                                        .font_semibold()
                                                                        .text_color(
                                                                            theme::latency_color(
                                                                                ms,
                                                                            ),
                                                                        )
                                                                        .tabular_nums(true);
                                                                }
                                                                Some(None) => {
                                                                    ui.text("—")
                                                                        .text_sm()
                                                                        .text_color(pal.danger);
                                                                }
                                                                None => {
                                                                    ui.text("—")
                                                                        .text_sm()
                                                                        .muted();
                                                                }
                                                            }
                                                        });
                                                    };
                                                    let mut draw_ops = |ui: &mut Ui<'_>| {
                                                        let r = ui.row().w(146).items_center();
                                                        let r = if rtl {
                                                            r.justify_start()
                                                        } else {
                                                            r.justify_end()
                                                        };
                                                        r.children(|ui| {
                                                            render_server_row_actions(
                                                                ui,
                                                                app,
                                                                s,
                                                                &display_name,
                                                                is_active,
                                                                transitioning,
                                                                delete_locked,
                                                                rtl,
                                                                &mut select_id,
                                                                &mut test_id,
                                                                &mut speed_id,
                                                                &mut share_node,
                                                                &mut edit_node,
                                                                &mut ask_delete_id,
                                                            );
                                                        });
                                                    };

                                                    if rtl {
                                                        draw_ops(ui);
                                                        draw_ping(ui);
                                                        draw_addr(ui);
                                                        draw_proto(ui);
                                                        draw_srv(ui);
                                                    } else {
                                                        draw_srv(ui);
                                                        draw_proto(ui);
                                                        draw_addr(ui);
                                                        draw_ping(ui);
                                                        draw_ops(ui);
                                                    }
                                                });

                                            if !is_active && !transitioning {
                                                if resp.hovered() {
                                                    ui.set_cursor(CursorIcon::Pointer);
                                                }
                                                if resp.clicked() {
                                                    select_id = Some(s.id.clone());
                                                }
                                            }
                                        });
                                    }
                                });
                        });
                    });
                }
            }
        }

        // Slim Pinned Subscriptions Strip (only rendered when subscriptions exist)
        if !snap.persisted.subscriptions.is_empty() {
            render_subscriptions_strip(ui, app, snap);
        }
    });

    if open_add {
        app.open_add_page(Page::Servers);
    }
    if do_paste {
        app.trigger_paste_import(ui);
    }
    if let Some(id) = fav_toggle_id {
        if let Err(e) = app.ctrl.toggle_server_favorite(&id) {
            ui.toast(e);
        }
    }
    if let Some(id) = select_id {
        app.trigger_switch_server(id);
    }
    if let Some(id) = test_id {
        app.trigger_test_server(id);
    }
    if let Some(id) = speed_id {
        app.trigger_speed_test(id);
    }
    if let Some(shared) = share_node {
        app.share_server_node = Some(shared);
        ui.open_dialog("share-server");
    }
    if let Some(node) = edit_node {
        app.edit_server_draft = Some((
            node.id.clone(),
            node.name.clone(),
            node.server.clone(),
            node.port,
        ));
        ui.open_dialog("edit-server");
    }
    if let Some(id) = ask_delete_id {
        app.pending_delete_server = Some(id);
        ui.open_dialog("delete-server");
    }
    if ask_delete_dead && !dead_ids.is_empty() {
        app.pending_delete_dead_ids = dead_ids;
        ui.open_dialog("delete-dead-servers");
    }

    render_server_dialogs(ui, app, snap);
}

fn favorite_star_btn(ui: &mut Ui<'_>, favorite: bool) -> bool {
    let pal = theme::palette();
    let tip = if favorite {
        t!("servers-unfavorite-tip").to_string()
    } else {
        t!("servers-favorite-tip").to_string()
    };
    let bg = if favorite {
        pal.warning.alpha(0.14)
    } else {
        cpui::Color::hex(0x000000).alpha(0.0)
    };
    let hover_bg = if favorite {
        pal.warning.alpha(0.22)
    } else {
        pal.surface_elevated
    };
    let icon_col = if favorite {
        pal.warning
    } else {
        pal.text_faint.alpha(0.65)
    };
    let (_, resp) = ui
        .row()
        .w(24)
        .h(24)
        .bg(bg)
        .rounded(6)
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.icon(IconName::Star).text_color(icon_col).tooltip(&tip);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn render_server_row_actions(
    ui: &mut Ui<'_>,
    app: &LoneShieldApp,
    s: &ServerNode,
    display_name: &str,
    is_active: bool,
    transitioning: bool,
    delete_locked: bool,
    rtl: bool,
    select_id: &mut Option<String>,
    test_id: &mut Option<String>,
    speed_id: &mut Option<String>,
    share_node: &mut Option<(String, String)>,
    edit_node: &mut Option<ServerNode>,
    ask_delete_id: &mut Option<String>,
) {
    let pal = theme::palette();
    ui.row().items_center().gap(3).children(|ui| {
        let mut draw_use = |ui: &mut Ui<'_>| {
            if is_active {
                pill(ui, t!("servers-active-tag").to_string(), pal.success);
            } else if ui
                .button(t!("action-use"))
                .outline()
                .small()
                .disabled(transitioning)
                .clicked()
            {
                *select_id = Some(s.id.clone());
            }
        };

        let mut draw_test = |ui: &mut Ui<'_>| {
            if ui
                .button(t!("action-test"))
                .icon(IconName::Zap)
                .icon_only()
                .ghost()
                .small()
                .loading(app.is_busy(&format!("test-{}", s.id)))
                .tooltip(t!("action-test"))
                .clicked()
            {
                *test_id = Some(s.id.clone());
            }
        };

        let mut draw_share = |ui: &mut Ui<'_>| {
            if ui
                .button(t!("servers-share-qr"))
                .icon(IconName::Share)
                .icon_only()
                .ghost()
                .small()
                .tooltip(t!("servers-share-qr"))
                .clicked()
            {
                *share_node = Some((display_name.to_string(), encode_uri(s)));
            }
        };

        let mut draw_more = |ui: &mut Ui<'_>| {
            let more = ui
                .button(t!("servers-col-actions"))
                .icon(IconName::More)
                .icon_only()
                .ghost()
                .small()
                .tooltip(t!("servers-col-actions"))
                .response();
            ui.dropdown_menu(&more)
                .align(if rtl { Align::Start } else { Align::End })
                .children(|ui| {
                    if ui
                        .menu_item(t!("servers-speed-test"))
                        .icon(IconName::Zap)
                        .clicked()
                    {
                        *speed_id = Some(s.id.clone());
                    }
                    if ui
                        .menu_item(t!("action-edit"))
                        .icon(IconName::Edit)
                        .clicked()
                    {
                        *edit_node = Some(s.clone());
                    }
                    if ui
                        .menu_item(t!("action-delete"))
                        .icon(IconName::Trash)
                        .disabled(delete_locked)
                        .clicked()
                    {
                        *ask_delete_id = Some(s.id.clone());
                    }
                });
        };

        if rtl {
            draw_more(ui);
            draw_share(ui);
            draw_test(ui);
            draw_use(ui);
        } else {
            draw_use(ui);
            draw_test(ui);
            draw_share(ui);
            draw_more(ui);
        }
    });
}

fn render_subscriptions_strip(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let running = snap.tunnel.state.is_active();
    let mut refresh_sub: Option<String> = None;
    let mut start_rename: Option<(String, String)> = None;
    let mut cancel_rename = false;
    let mut save_rename: Option<(String, String)> = None;
    let mut ask_remove_sub: Option<String> = None;

    let draw_sub_rows = |ui: &mut Ui<'_>,
                         app: &mut LoneShieldApp,
                         refresh_sub: &mut Option<String>,
                         start_rename: &mut Option<(String, String)>,
                         cancel_rename: &mut bool,
                         save_rename: &mut Option<(String, String)>,
                         ask_remove_sub: &mut Option<String>| {
        for (idx, sub) in snap.persisted.subscriptions.iter().enumerate() {
            if idx > 0 {
                hairline(ui);
            }
            let editing = app
                .renaming_sub
                .as_ref()
                .is_some_and(|(id, _)| id == &sub.id);
            let sub_holds_running = running
                && (snap.tunnel.auto_select_active
                    || snap.persisted.servers.iter().any(|srv| {
                        srv.subscription_id.as_deref() == Some(sub.id.as_str())
                            && (snap.tunnel.server_id.as_deref() == Some(srv.id.as_str())
                                || snap.persisted.active_server_id.as_deref()
                                    == Some(srv.id.as_str()))
                    }));

            if editing {
                if let Some((id, name_buf)) = &mut app.renaming_sub {
                    let id_clone = id.clone();
                    ui.row().gap(6).w_fill().items_center().children(|ui| {
                        if rtl {
                            if ui.button(t!("action-save")).primary().small().clicked() {
                                *save_rename = Some((id_clone.clone(), name_buf.clone()));
                            }
                            if ui.button(t!("action-cancel")).ghost().small().clicked() {
                                *cancel_rename = true;
                            }
                            if ui
                                .text_input(name_buf)
                                .placeholder(t!("subs-rename-placeholder"))
                                .w_fill()
                                .submitted()
                            {
                                *save_rename = Some((id_clone, name_buf.clone()));
                            }
                        } else {
                            if ui
                                .text_input(name_buf)
                                .placeholder(t!("subs-rename-placeholder"))
                                .w_fill()
                                .submitted()
                            {
                                *save_rename = Some((id_clone.clone(), name_buf.clone()));
                            }
                            if ui.button(t!("action-save")).primary().small().clicked() {
                                *save_rename = Some((id_clone, name_buf.clone()));
                            }
                            if ui.button(t!("action-cancel")).ghost().small().clicked() {
                                *cancel_rename = true;
                            }
                        }
                    });
                }
                continue;
            }

            ui.column().w_fill().gap(6).items_stretch().children(|ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .gap(12)
                    .children(|ui| {
                        let draw_meta = |ui: &mut Ui<'_>| {
                            ui.row().items_center().gap(8).children(|ui| {
                                let draw_name = |ui: &mut Ui<'_>| {
                                    ui.text(&sub.name).font_semibold().truncate();
                                };
                                let draw_badge = |ui: &mut Ui<'_>| {
                                    if let Some(err) = &sub.last_error {
                                        let short = if err.chars().count() > 22 {
                                            format!("{}…", err.chars().take(22).collect::<String>())
                                        } else {
                                            err.clone()
                                        };
                                        pill_with_tooltip(ui, short, pal.danger, err);
                                    } else if sub.is_expired() {
                                        pill(ui, t!("dash-sub-expired").to_string(), pal.danger);
                                    } else if sub.is_low_data() {
                                        pill(ui, t!("dash-sub-low").to_string(), pal.warning);
                                    } else {
                                        pill(ui, t!("dash-sub-active").to_string(), pal.success);
                                    }
                                };
                                if rtl {
                                    draw_badge(ui);
                                    draw_name(ui);
                                } else {
                                    draw_name(ui);
                                    draw_badge(ui);
                                }
                            });
                        };

                        let draw_quota = |ui: &mut Ui<'_>| {
                            let count_txt = t!("subs-server-count", count = sub.profile_count).to_string();
                            if let Some(total) = sub.total.filter(|t| *t > 0) {
                                let used = sub.used_bytes();
                                let frac = (used as f64 / total as f64).clamp(0.0, 1.0);
                                let bytes_txt = format!("{} / {}", format_bytes(used), format_bytes(total));
                                ui.row().w_fill().items_center().gap(8).children(|ui| {
                                    if rtl {
                                        ui.text(&bytes_txt).text_sm().muted().tabular_nums(true);
                                        ui.text("·").text_sm().muted();
                                        ui.text(&count_txt).text_sm().muted().tabular_nums(true);
                                        ui.progress(Some(frac)).w_fill();
                                    } else {
                                        ui.progress(Some(frac)).w_fill();
                                        ui.text(&bytes_txt).text_sm().muted().tabular_nums(true);
                                        ui.text("·").text_sm().muted();
                                        ui.text(&count_txt).text_sm().muted().tabular_nums(true);
                                    }
                                });
                            } else {
                                ui.text(&count_txt).text_sm().muted().tabular_nums(true);
                            }
                        };

                        let mut draw_ops = |ui: &mut Ui<'_>| {
                            ui.row().items_center().gap(3).children(|ui| {
                                let mut draw_ref = |ui: &mut Ui<'_>| {
                                    if ui
                                        .button(t!("action-refresh"))
                                        .icon(IconName::Refresh)
                                        .ghost()
                                        .small()
                                        .loading(app.is_busy(&format!("sub-{}", sub.id)))
                                        .clicked()
                                    {
                                        *refresh_sub = Some(sub.id.clone());
                                    }
                                };
                                let mut draw_ed = |ui: &mut Ui<'_>| {
                                    if ui
                                        .button(t!("action-edit"))
                                        .icon(IconName::Edit)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(t!("action-edit"))
                                        .clicked()
                                    {
                                        *start_rename = Some((sub.id.clone(), sub.name.clone()));
                                    }
                                };
                                let mut draw_del = |ui: &mut Ui<'_>| {
                                    if ui
                                        .button(t!("action-delete"))
                                        .icon(IconName::Trash)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .disabled(sub_holds_running)
                                        .tooltip(t!("action-delete"))
                                        .clicked()
                                    {
                                        *ask_remove_sub = Some(sub.id.clone());
                                    }
                                };
                                if rtl {
                                    draw_del(ui);
                                    draw_ed(ui);
                                    draw_ref(ui);
                                } else {
                                    draw_ref(ui);
                                    draw_ed(ui);
                                    draw_del(ui);
                                }
                            });
                        };

                        if rtl {
                            draw_ops(ui);
                            draw_quota(ui);
                            draw_meta(ui);
                        } else {
                            draw_meta(ui);
                            draw_quota(ui);
                            draw_ops(ui);
                        }
                    });

                if !sub.info_notices.is_empty() {
                    render_subscription_notices_row(ui, &sub.info_notices, rtl);
                }
            });
        }
    };

    ui.column()
        .w_fill()
        .px(14)
        .py(10)
        .gap(8)
        .bg(pal.surface)
        .border(1, pal.border)
        .rounded(12)
        .items_stretch()
        .children(|ui| {
            let any_notices = snap
                .persisted
                .subscriptions
                .iter()
                .any(|s| !s.info_notices.is_empty());
            if snap.persisted.subscriptions.len() > 2 {
                ui.scroll()
                    .w_fill()
                    .h(if any_notices { 126 } else { 96 })
                    .children(|ui| {
                    ui.column().w_fill().gap(8).items_stretch().children(|ui| {
                        draw_sub_rows(
                            ui,
                            app,
                            &mut refresh_sub,
                            &mut start_rename,
                            &mut cancel_rename,
                            &mut save_rename,
                            &mut ask_remove_sub,
                        );
                    });
                });
            } else {
                draw_sub_rows(
                    ui,
                    app,
                    &mut refresh_sub,
                    &mut start_rename,
                    &mut cancel_rename,
                    &mut save_rename,
                    &mut ask_remove_sub,
                );
            }
        });

    if let Some(id) = refresh_sub {
        app.trigger_refresh_sub(id);
    }
    if cancel_rename {
        app.renaming_sub = None;
    }
    if let Some(pair) = start_rename {
        app.renaming_sub = Some(pair);
    }
    if let Some((id, new_name)) = save_rename {
        match app.ctrl.rename_subscription(&id, &new_name) {
            Ok(()) => {
                app.renaming_sub = None;
                ui.toast(t!("action-saved"));
            }
            Err(e) => {
                ui.toast(e);
            }
        }
    }
    if let Some(id) = ask_remove_sub {
        app.pending_remove_sub = Some(id);
        ui.open_dialog("remove-sub");
    }
}

/// Highlights subscription version/update notices (e.g. `v3.3.1 | آپدیت کنید`) in warm amber
/// so users spot provider version alerts immediately without false positives on app names (`v2rayNG`, `v2box`).
pub fn is_update_or_version_notice(text: &str) -> bool {
    let lower = text.to_lowercase();
    if [
        "آپدیت",
        "اپدیت",
        "بروزرسانی",
        "نسخه",
        "update",
        "upgrade",
        "version",
        "منقضی",
        "تمام شد",
        "expired",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return true;
    }
    // Match explicit semantic version tokens like `v2.0`, `v3.3.1` (must contain `.<digit>` after `v<digit>`
    // and be bounded so `v2rayNG`, `v2box`, `ipv6`, etc. never trigger false positives).
    let bytes = lower.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'v' {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if !prev_ok {
                continue;
            }
            let mut j = i + 1;
            let digits_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > digits_start
                && bytes.get(j) == Some(&b'.')
                && bytes.get(j + 1).is_some_and(u8::is_ascii_digit)
            {
                return true;
            }
        }
    }
    false
}

/// Renders extracted subscription info/version/expiry notices as crisp, non-overflowing pills
/// (grouped into rows of up to 3 items with full-text tooltips).
pub fn render_subscription_notices_row(ui: &mut Ui<'_>, notices: &[String], rtl: bool) {
    let pal = theme::palette();
    ui.column().w_fill().gap(4).items_stretch().children(|ui| {
        for (chunk_idx, chunk) in notices.chunks(3).enumerate() {
            let r = ui.row().w_fill().items_center().gap(6);
            let r = if rtl { r.justify_end() } else { r };
            r.children(|ui| {
                let draw_icon = |ui: &mut Ui<'_>| {
                    if chunk_idx == 0 {
                        let has_alert = notices.iter().any(|n| is_update_or_version_notice(n));
                        ui.icon(IconName::Info).text_color(if has_alert {
                            pal.warning
                        } else {
                            pal.route_direct
                        });
                    }
                };
                let draw_pill = |ui: &mut Ui<'_>, notice: &String| {
                    let accent = if is_update_or_version_notice(notice) {
                        pal.warning
                    } else {
                        pal.route_direct
                    };
                    let short = if notice.chars().count() > 38 {
                        format!("{}…", notice.chars().take(38).collect::<String>())
                    } else {
                        notice.clone()
                    };
                    pill_with_tooltip(ui, short, accent, notice);
                };
                if rtl {
                    for notice in chunk.iter().rev() {
                        draw_pill(ui, notice);
                    }
                    draw_icon(ui);
                } else {
                    draw_icon(ui);
                    for notice in chunk {
                        draw_pill(ui, notice);
                    }
                }
            });
        }
    });
}

fn render_server_dialogs(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    if ui
        .alert_dialog("delete-server", t!("servers-delete-title"))
        .description(t!("servers-delete-desc"))
        .confirm(t!("action-delete"))
        .danger()
        .confirmed()
    {
        if let Some(id) = app.pending_delete_server.take() {
            if let Err(e) = app.ctrl.delete_server(&id) {
                ui.toast(e);
            }
        }
    }
    if ui.dialog_dismissed("delete-server") {
        app.pending_delete_server = None;
    }

    let dead_cnt = app.pending_delete_dead_ids.len();
    if ui
        .alert_dialog("delete-dead-servers", t!("servers-remove-dead-title"))
        .description(t!("servers-remove-dead-desc", count = dead_cnt))
        .confirm(t!("action-delete"))
        .danger()
        .confirmed()
    {
        let ids = std::mem::take(&mut app.pending_delete_dead_ids);
        match app.ctrl.delete_servers_bulk(&ids) {
            Ok(removed) => {
                if removed > 0 {
                    ui.toast(t!("toast-dead-removed", count = removed));
                }
            }
            Err(e) => {
                ui.toast(e);
            }
        }
    }
    if ui.dialog_dismissed("delete-dead-servers") {
        app.pending_delete_dead_ids.clear();
    }

    if ui
        .alert_dialog("remove-sub", t!("subs-remove-title"))
        .description(t!("subs-remove-desc"))
        .confirm(t!("action-delete"))
        .danger()
        .confirmed()
    {
        if let Some(id) = app.pending_remove_sub.take() {
            if let Err(e) = app.ctrl.remove_subscription(&id) {
                ui.toast(e);
            }
        }
    }
    if ui.dialog_dismissed("remove-sub") {
        app.pending_remove_sub = None;
    }

    let rtl = is_rtl();
    ui.dialog("share-server")
        .title(t!("servers-share-title"))
        .children(|ui| {
            if let Some((name, uri)) = app.share_server_node.clone() {
                ui.column().w(440).gap(12).items_center().children(|ui| {
                    ui.heading(&name).font_semibold();
                    ui.text(t!("servers-share-desc"))
                        .text_sm()
                        .muted()
                        .text_align(Align::Center);
                    qr_code_canvas(ui, &uri, 210.0);
                    let mut uri_ro = uri.clone();
                    ui.text_input(&mut uri_ro).read_only().mono().w_fill();
                    rtl_dialog_actions(ui, |ui| {
                        let mut draw_close = |ui: &mut Ui<'_>| {
                            if ui.button(t!("action-close")).outline().clicked() {
                                app.share_server_node = None;
                                ui.close_dialog("share-server");
                            }
                        };
                        let draw_copy = |ui: &mut Ui<'_>| {
                            if ui
                                .button(t!("action-copy"))
                                .icon(IconName::Copy)
                                .primary()
                                .clicked()
                            {
                                ui.copy_text(&uri);
                                ui.toast(t!("action-copied"));
                            }
                        };
                        if rtl {
                            draw_copy(ui);
                            draw_close(ui);
                        } else {
                            draw_close(ui);
                            draw_copy(ui);
                        }
                    });
                });
            }
        });
    if ui.dialog_dismissed("share-server") {
        app.share_server_node = None;
    }

    let mut save_edit = false;
    let mut cancel_edit = false;
    ui.dialog("edit-server")
        .title(t!("servers-edit-title"))
        .children(|ui| {
            if let Some((_, name, host, port)) = &mut app.edit_server_draft {
                ui.column().w(400).gap(12).items_stretch().children(|ui| {
                    rtl_field(ui, t!("servers-field-name"), |ui| {
                        if ui.text_input(name).w_fill().submitted() {
                            save_edit = true;
                        }
                    });
                    rtl_field(ui, t!("servers-field-host"), |ui| {
                        if ui.text_input(host).w_fill().submitted() {
                            save_edit = true;
                        }
                    });
                    rtl_field(ui, t!("servers-field-port"), |ui| {
                        ui.number_input(port, 1..=65535);
                    });
                    rtl_dialog_actions(ui, |ui| {
                        let mut draw_cancel = |ui: &mut Ui<'_>| {
                            if ui.button(t!("action-cancel")).outline().clicked() {
                                cancel_edit = true;
                                ui.close_dialog("edit-server");
                            }
                        };
                        let mut draw_save = |ui: &mut Ui<'_>| {
                            if ui.button(t!("action-save")).primary().clicked() {
                                save_edit = true;
                            }
                        };
                        if rtl {
                            draw_save(ui);
                            draw_cancel(ui);
                        } else {
                            draw_cancel(ui);
                            draw_save(ui);
                        }
                    });
                });
            }
        });
    if cancel_edit || ui.dialog_dismissed("edit-server") {
        app.edit_server_draft = None;
    }

    if save_edit {
        if let Some((id, name, host, port)) = app.edit_server_draft.clone() {
            if let Some(mut node) = snap.persisted.servers.iter().find(|s| s.id == id).cloned() {
                node.name = name;
                node.server = host;
                node.port = port;
                match app.ctrl.update_server(node) {
                    Ok(()) => {
                        app.edit_server_draft = None;
                        ui.close_dialog("edit-server");
                        ui.toast(t!("action-saved"));
                    }
                    Err(e) => {
                        ui.toast(e);
                    }
                }
            }
        }
    }
}

/// Static unified Add Connection page: auto-detects subscription URL vs links / Clash YAML / V2Ray JSON.
pub fn render_add_connection(ui: &mut Ui<'_>, app: &mut LoneShieldApp, _snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();

    let mut input_changed = false;
    let mut submit_now = false;

    static_page(ui, |ui| {
        page_banner(
            ui,
            t!("add-title").to_string(),
            t!("add-subtitle").to_string(),
            |ui| {
                let back_btn = ui.button(t!("action-back")).outline().small();
                let back_resp = if rtl {
                    back_btn.icon_end(IconName::ChevronRight)
                } else {
                    back_btn.icon(IconName::ChevronLeft)
                };
                if back_resp.clicked() {
                    app.page = app.add_return_page;
                }
            },
        );

        if let Some(msg) = app.add_feedback.clone() {
            card(ui, |ui| {
                ui.alert(&msg).success().title(t!("add-success-title"));
                let r = ui.row().w_fill().gap(8);
                let r = if rtl { r.justify_end() } else { r };
                r.children(|ui| {
                    if rtl {
                        if ui.button(t!("add-go-servers")).outline().clicked() {
                            app.page = Page::Servers;
                        }
                        if ui.button(t!("add-go-dashboard")).primary().clicked() {
                            app.page = Page::Home;
                        }
                    } else {
                        if ui.button(t!("add-go-dashboard")).primary().clicked() {
                            app.page = Page::Home;
                        }
                        if ui.button(t!("add-go-servers")).outline().clicked() {
                            app.page = Page::Servers;
                        }
                    }
                });
            });
        }

        card_fill(ui, |ui| {
            rtl_field(ui, t!("add-input-label"), |ui| {
                let resp = ui
                    .text_input(&mut app.add_input)
                    .placeholder(t!("add-input-placeholder"))
                    .multiline(8)
                    .h(190)
                    .w_fill()
                    .response();
                input_changed = resp.changed();
            });

            // Only handle window-level dropped text if the textarea itself did not already consume
            // the drop (prevents double-inserting dropped URLs when dropped directly over the input).
            if !input_changed {
                if let Some(dropped) = ui.dropped_text() {
                    let trimmed_drop = dropped.trim();
                    if !trimmed_drop.is_empty() && !app.add_input.trim_end().ends_with(trimmed_drop) {
                        if !app.add_input.is_empty() && !app.add_input.ends_with('\n') {
                            app.add_input.push('\n');
                        }
                        app.add_input.push_str(trimmed_drop);
                    }
                }
            }

            let is_sub = looks_like_subscription_url(&app.add_input);
            // Cache parsed import preview keyed on `add_input` so large paste lists aren't reparsed every frame.
            if is_sub || app.add_input.trim().is_empty() {
                app.add_preview_cache = None;
            } else if app
                .add_preview_cache
                .as_ref()
                .is_none_or(|(cached_text, _)| cached_text != &app.add_input)
            {
                let rep = parse_import_text(&app.add_input, None);
                app.add_preview_cache = Some((app.add_input.clone(), rep));
            }
            let preview_nodes_len = app
                .add_preview_cache
                .as_ref()
                .map(|(_, rep)| rep.nodes.len())
                .unwrap_or(0);
            let preview_first_err = app
                .add_preview_cache
                .as_ref()
                .and_then(|(_, rep)| rep.errors.first().cloned());

            if is_sub {
                let pr = ui.row().w_fill().items_center();
                let pr = if rtl { pr.justify_end() } else { pr };
                pr.children(|ui| {
                    pill(ui, t!("add-detected-sub").to_string(), pal.route_direct);
                });
                rtl_field(ui, t!("add-sub-name-label"), |ui| {
                    if ui
                        .text_input(&mut app.add_sub_name)
                        .placeholder(t!("add-sub-name-placeholder"))
                        .w_fill()
                        .submitted()
                    {
                        submit_now = true;
                    }
                });
                let cr = ui.row().w_fill().items_center();
                let cr = if rtl { cr.justify_end() } else { cr };
                cr.children(|ui| {
                    ui.checkbox(&mut app.add_sub_auto_update, t!("add-sub-auto-update"));
                });
            } else if app.add_preview_cache.is_some() {
                if preview_nodes_len > 0 {
                    let pr = ui.row().w_fill().items_center();
                    let pr = if rtl { pr.justify_end() } else { pr };
                    pr.children(|ui| {
                        pill(
                            ui,
                            t!("add-detected-nodes", count = preview_nodes_len).to_string(),
                            pal.success,
                        );
                    });
                }
                if let Some(first_err) = &preview_first_err {
                    let t = ui.text(first_err).text_sm().text_color(pal.warning);
                    if rtl {
                        t.text_align(rtl_right_align(first_err));
                    }
                }
            }

            let submit_disabled =
                app.add_input.trim().is_empty() || (!is_sub && preview_nodes_len == 0);
            rtl_dialog_actions(ui, |ui| {
                if ui
                    .button(if is_sub {
                        t!("add-submit-sub")
                    } else {
                        t!("add-submit-links")
                    })
                    .icon(IconName::Plus)
                    .primary()
                    .disabled(submit_disabled)
                    .loading(app.is_busy("add-sub"))
                    .clicked()
                {
                    submit_now = true;
                }
            });

            if submit_now && !submit_disabled && !app.is_busy("add-sub") {
                if is_sub {
                    app.trigger_add_subscription();
                } else {
                    match app.ctrl.import_links(&app.add_input) {
                        Ok((added, skipped, _)) => {
                            app.add_input.clear();
                            app.add_preview_cache = None;
                            app.add_feedback = Some(
                                t!(
                                    "servers-import-summary",
                                    added = added,
                                    skipped = skipped
                                )
                                .to_string(),
                            );
                        }
                        Err(e) => {
                            ui.toast(e);
                        }
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::is_update_or_version_notice;

    #[test]
    fn version_notice_detects_semver_without_app_name_false_positives() {
        assert!(is_update_or_version_notice("v3.3.1 | آپدیت کنید"));
        assert!(is_update_or_version_notice("v2.0"));
        assert!(is_update_or_version_notice("نسخه جدید منتشر شد"));
        assert!(!is_update_or_version_notice("v2rayNG"));
        assert!(!is_update_or_version_notice("v2box"));
        assert!(!is_update_or_version_notice("IPv6 support"));
        assert!(!is_update_or_version_notice("نام سرویس: LoneShield_Special1"));
    }
}
