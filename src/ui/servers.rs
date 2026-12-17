//! LoneShield v2.2 Decluttered Minimal Servers Page + Subscriptions Modal + Add Connection sheet.
//! Crisp 2-row scannable server cards with vector country flags, realistic ping badges,
//! internal viewport scroll, and a dedicated Subscriptions Manager modal so 100% of the page
//! belongs cleanly to your servers.

use crate::core::ConnectionState;
use crate::parser::uri::encode_uri;
use crate::parser::{looks_like_subscription_url, parse_import_text};
use crate::service::AppSnapshot;
use crate::state::ServerNode;
use crate::ui::components::{
    card, card_fill, inset, page_banner, pill, pill_with_tooltip, qr_code_canvas,
    rtl_dialog_actions, rtl_field, signal_bars, static_page,
};
use crate::ui::flags::{country_flag_canvas, extract_country_and_clean_name};
use crate::ui::locale::{format_bytes, is_rtl};
use crate::ui::{theme, LoneShieldApp, Page};
use cpui::{t, Align, IconName, Ui};

pub fn render_servers(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let running = snap.tunnel.state.is_active();
    let transitioning = app.is_tunnel_busy()
        || matches!(
            snap.tunnel.state,
            ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
        );
    let latencies = app.ctrl.latencies_snapshot();
    let speeds = app.ctrl.speeds_snapshot();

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
    let query = app.server_search.trim().to_ascii_lowercase();
    let proto_filter = app.server_proto_filter.clone();
    let filtered: Vec<ServerNode> = snap
        .persisted
        .servers
        .iter()
        .filter(|s| {
            let matches_proto = proto_filter.is_empty()
                || s.protocol
                    .protocol_label()
                    .eq_ignore_ascii_case(&proto_filter);
            let matches_text = query.is_empty()
                || s.name.to_ascii_lowercase().contains(&query)
                || s.server.to_ascii_lowercase().contains(&query)
                || s.protocol
                    .protocol_label()
                    .to_ascii_lowercase()
                    .contains(&query);
            matches_proto && matches_text
        })
        .cloned()
        .collect();

    let mut select_id: Option<String> = None;
    let mut test_id: Option<String> = None;
    let mut speed_id: Option<String> = None;
    let mut share_node: Option<(String, String)> = None;
    let mut edit_node: Option<ServerNode> = None;
    let mut ask_delete_id: Option<String> = None;
    let mut open_add = false;
    let mut open_subs_dialog = false;

    static_page(ui, |ui| {
        page_banner(
            ui,
            t!("servers-title").to_string(),
            String::new(),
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
                if !snap.persisted.servers.is_empty() {
                    if ui
                        .button(t!("servers-test-all"))
                        .icon(IconName::Zap)
                        .outline()
                        .small()
                        .loading(app.is_busy("test-all"))
                        .clicked()
                    {
                        app.trigger_test_all();
                    }
                    if ui
                        .button(t!("servers-use-fastest"))
                        .icon(IconName::Zap)
                        .outline()
                        .small()
                        .disabled(transitioning)
                        .loading(app.is_busy("fastest"))
                        .clicked()
                    {
                        app.trigger_select_fastest();
                    }
                }
                if !snap.persisted.subscriptions.is_empty()
                    && ui
                        .button(t!(
                            "subs-manage-btn",
                            count = snap.persisted.subscriptions.len()
                        ))
                        .icon(IconName::Refresh)
                        .outline()
                        .small()
                        .loading(app.is_busy("refresh-all"))
                        .clicked()
                {
                    open_subs_dialog = true;
                }
            },
        );

        // Clean borderless-feel Search & Protocol Filter bar
        ui.row()
            .w_fill()
            .px(12)
            .py(8)
            .bg(pal.surface)
            .border(1, pal.border.alpha(0.70))
            .rounded_lg()
            .items_center()
            .gap(10)
            .children(|ui| {
                ui.text_input(&mut app.server_search)
                    .placeholder(t!("servers-search-placeholder"))
                    .w_fill();
                if proto_list.len() > 1 {
                    ui.row().items_center().gap(4).children(|ui| {
                        let all_btn = ui.button(t!("logs-filter-all")).small();
                        let all_resp = if app.server_proto_filter.is_empty() {
                            all_btn.primary()
                        } else {
                            all_btn.ghost()
                        };
                        if all_resp.clicked() {
                            app.server_proto_filter.clear();
                        }
                        for proto in &proto_list {
                            let active = app.server_proto_filter == *proto;
                            let btn = ui.button(proto).small();
                            let resp = if active { btn.primary() } else { btn.ghost() };
                            if resp.clicked() {
                                app.server_proto_filter = proto.clone();
                            }
                        }
                    });
                }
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
            });

        // Full-height Server Cards Grid (100% dedicated space, internal scroll only!)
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
                        }
                    });
            });
        } else {
            ui.scroll().fill().children(|ui| {
                ui.grid(350).gap(10).children(|ui| {
                    for s in &filtered {
                        let is_active = !auto_effective
                            && snap.persisted.active_server_id.as_deref() == Some(s.id.as_str());
                        let delete_locked = running
                            && (is_active
                                || snap.tunnel.auto_select_active
                                || snap.tunnel.server_id.as_deref() == Some(s.id.as_str()));
                        let lat_entry = latencies.get(&s.id).copied();
                        let spd_entry = speeds.get(&s.id).cloned();
                        let (flag_code, display_name) = extract_country_and_clean_name(&s.name);
                        let addr_tip = s.address_display();

                        ui.key(&s.id, |ui| {
                            ui.column()
                                .w_fill()
                                .px(14)
                                .py(11)
                                .gap(8)
                                .bg(if is_active {
                                    pal.surface_elevated
                                } else {
                                    pal.surface
                                })
                                .border(
                                    if is_active { 2 } else { 1 },
                                    if is_active {
                                        pal.success
                                    } else {
                                        pal.border.alpha(0.75)
                                    },
                                )
                                .rounded_lg()
                                .items_stretch()
                                .children(|ui| {
                                    // Row 1: Vector Flag + Clean Name (+ Active tag)  <--->  Signal + Ping
                                    ui.row()
                                        .w_fill()
                                        .items_center()
                                        .justify_between()
                                        .gap(8)
                                        .children(|ui| {
                                            let draw_name = |ui: &mut Ui<'_>| {
                                                let row = ui.row().w_fill().items_center().gap(8);
                                                let row =
                                                    if rtl { row.justify_end() } else { row };
                                                row.children(|ui| {
                                                    if rtl {
                                                        if is_active {
                                                            pill(
                                                                ui,
                                                                t!("servers-active-tag")
                                                                    .to_string(),
                                                                pal.success,
                                                            );
                                                        }
                                                        ui.text(&display_name)
                                                            .font_semibold()
                                                            .truncate()
                                                            .tooltip(addr_tip.clone());
                                                        if let Some(cc) = &flag_code {
                                                            country_flag_canvas(ui, cc);
                                                        }
                                                    } else {
                                                        if let Some(cc) = &flag_code {
                                                            country_flag_canvas(ui, cc);
                                                        }
                                                        ui.text(&display_name)
                                                            .font_semibold()
                                                            .truncate()
                                                            .tooltip(addr_tip.clone());
                                                        if is_active {
                                                            pill(
                                                                ui,
                                                                t!("servers-active-tag")
                                                                    .to_string(),
                                                                pal.success,
                                                            );
                                                        }
                                                    }
                                                });
                                            };
                                            let draw_sig = |ui: &mut Ui<'_>| {
                                                ui.row().items_center().gap(6).children(|ui| {
                                                    signal_bars(ui, lat_entry);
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

                                    // Row 2: Quiet protocol/speed caption  <--->  Use + Test + More menu
                                    ui.row()
                                        .w_fill()
                                        .items_center()
                                        .justify_between()
                                        .gap(8)
                                        .children(|ui| {
                                            let draw_meta = |ui: &mut Ui<'_>| {
                                                let meta_str = match &spd_entry {
                                                    Some(sp) => format!(
                                                        "{} · ↓{:.1} ↑{:.1}M",
                                                        s.protocol.protocol_label(),
                                                        sp.download_mbps,
                                                        sp.upload_mbps
                                                    ),
                                                    None => {
                                                        s.protocol.protocol_label().to_string()
                                                    }
                                                };
                                                ui.text(&meta_str)
                                                    .text_sm()
                                                    .muted()
                                                    .tabular_nums(true)
                                                    .truncate()
                                                    .tooltip(addr_tip.clone());
                                            };
                                            let mut draw_ops = |ui: &mut Ui<'_>| {
                                                ui.row().items_center().gap(4).children(|ui| {
                                                    if !is_active
                                                        && ui
                                                            .button(t!("action-use"))
                                                            .primary()
                                                            .small()
                                                            .disabled(transitioning)
                                                            .clicked()
                                                    {
                                                        select_id = Some(s.id.clone());
                                                    }
                                                    if ui
                                                        .button(t!("action-test"))
                                                        .icon(IconName::Zap)
                                                        .icon_only()
                                                        .ghost()
                                                        .small()
                                                        .loading(
                                                            app.is_busy(&format!("test-{}", s.id)),
                                                        )
                                                        .tooltip(t!("action-test"))
                                                        .clicked()
                                                    {
                                                        test_id = Some(s.id.clone());
                                                    }
                                                    let more = ui
                                                        .button(t!("servers-col-actions"))
                                                        .icon(IconName::More)
                                                        .icon_only()
                                                        .ghost()
                                                        .small()
                                                        .tooltip(t!("servers-col-actions"))
                                                        .response();
                                                    ui.dropdown_menu(&more)
                                                        .align(if rtl {
                                                            Align::Start
                                                        } else {
                                                            Align::End
                                                        })
                                                        .children(|ui| {
                                                            if ui
                                                                .menu_item(t!("servers-speed-test"))
                                                                .icon(IconName::Zap)
                                                                .clicked()
                                                            {
                                                                speed_id = Some(s.id.clone());
                                                            }
                                                            if ui
                                                                .menu_item(t!("servers-share-qr"))
                                                                .icon(IconName::Share)
                                                                .clicked()
                                                            {
                                                                share_node = Some((
                                                                    display_name.clone(),
                                                                    encode_uri(s),
                                                                ));
                                                            }
                                                            if ui
                                                                .menu_item(t!("action-edit"))
                                                                .icon(IconName::Edit)
                                                                .clicked()
                                                            {
                                                                edit_node = Some(s.clone());
                                                            }
                                                            if ui
                                                                .menu_item(t!("action-delete"))
                                                                .icon(IconName::Trash)
                                                                .disabled(delete_locked)
                                                                .clicked()
                                                            {
                                                                ask_delete_id = Some(s.id.clone());
                                                            }
                                                        });
                                                });
                                            };
                                            if rtl {
                                                draw_ops(ui);
                                                draw_meta(ui);
                                            } else {
                                                draw_meta(ui);
                                                draw_ops(ui);
                                            }
                                        });
                                });
                        });
                    }
                });
            });
        }
    });

    if open_add {
        app.open_add_page(Page::Servers);
    }
    if open_subs_dialog {
        ui.open_dialog("manage-subs");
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

    render_subscriptions_dialog(ui, app, snap);
    render_server_dialogs(ui, app, snap);
}

fn render_subscriptions_dialog(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let running = snap.tunnel.state.is_active();
    let mut refresh_sub: Option<String> = None;
    let mut start_rename: Option<(String, String)> = None;
    let mut cancel_rename = false;
    let mut save_rename: Option<(String, String)> = None;
    let mut ask_remove_sub: Option<String> = None;

    ui.dialog("manage-subs")
        .title(t!("subs-section-title"))
        .children(|ui| {
            ui.column().w(540).gap(10).items_stretch().children(|ui| {
                if snap.persisted.subscriptions.is_empty() {
                    ui.text(t!("subs-empty")).text_sm().muted();
                } else {
                    for sub in &snap.persisted.subscriptions {
                        let editing = app
                            .renaming_sub
                            .as_ref()
                            .is_some_and(|(id, _)| id == &sub.id);
                        let sub_holds_running = running
                            && (snap.tunnel.auto_select_active
                                || snap.persisted.servers.iter().any(|srv| {
                                    srv.subscription_id.as_deref() == Some(sub.id.as_str())
                                        && (snap.tunnel.server_id.as_deref()
                                            == Some(srv.id.as_str())
                                            || snap.persisted.active_server_id.as_deref()
                                                == Some(srv.id.as_str()))
                                }));

                        inset(ui, |ui| {
                            ui.row()
                                .w_fill()
                                .items_center()
                                .justify_between()
                                .gap(8)
                                .children(|ui| {
                                    if editing {
                                        if let Some((id, name_buf)) = &mut app.renaming_sub {
                                            let id_clone = id.clone();
                                            ui.row()
                                                .gap(6)
                                                .w_fill()
                                                .items_center()
                                                .children(|ui| {
                                                    ui.text_input(name_buf)
                                                        .placeholder(t!("subs-rename-placeholder"))
                                                        .w_fill();
                                                    if ui
                                                        .button(t!("action-save"))
                                                        .primary()
                                                        .small()
                                                        .clicked()
                                                    {
                                                        save_rename =
                                                            Some((id_clone, name_buf.clone()));
                                                    }
                                                    if ui
                                                        .button(t!("action-cancel"))
                                                        .ghost()
                                                        .small()
                                                        .clicked()
                                                    {
                                                        cancel_rename = true;
                                                    }
                                                });
                                        }
                                    } else {
                                        let draw_meta = |ui: &mut Ui<'_>| {
                                            ui.row().items_center().gap(8).children(|ui| {
                                                ui.text(&sub.name).font_semibold().truncate();
                                                if let Some(err) = &sub.last_error {
                                                    let short = if err.chars().count() > 22 {
                                                        format!(
                                                            "{}…",
                                                            err.chars()
                                                                .take(22)
                                                                .collect::<String>()
                                                        )
                                                    } else {
                                                        err.clone()
                                                    };
                                                    pill_with_tooltip(ui, short, pal.danger, err);
                                                } else if sub.is_expired() {
                                                    pill(
                                                        ui,
                                                        t!("dash-sub-expired").to_string(),
                                                        pal.danger,
                                                    );
                                                } else if sub.is_low_data() {
                                                    pill(
                                                        ui,
                                                        t!("dash-sub-low").to_string(),
                                                        pal.warning,
                                                    );
                                                } else {
                                                    pill(
                                                        ui,
                                                        t!("dash-sub-active").to_string(),
                                                        pal.success,
                                                    );
                                                }
                                            });
                                        };
                                        let mut draw_ops = |ui: &mut Ui<'_>| {
                                            ui.row().items_center().gap(4).children(|ui| {
                                                if ui
                                                    .button(t!("action-refresh"))
                                                    .icon(IconName::Refresh)
                                                    .outline()
                                                    .small()
                                                    .loading(
                                                        app.is_busy(&format!("sub-{}", sub.id)),
                                                    )
                                                    .clicked()
                                                {
                                                    refresh_sub = Some(sub.id.clone());
                                                }
                                                if ui
                                                    .button(t!("action-edit"))
                                                    .icon(IconName::Edit)
                                                    .icon_only()
                                                    .ghost()
                                                    .small()
                                                    .tooltip(t!("action-edit"))
                                                    .clicked()
                                                {
                                                    start_rename =
                                                        Some((sub.id.clone(), sub.name.clone()));
                                                }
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
                                                    ask_remove_sub = Some(sub.id.clone());
                                                }
                                            });
                                        };
                                        if rtl {
                                            draw_ops(ui);
                                            draw_meta(ui);
                                        } else {
                                            draw_meta(ui);
                                            draw_ops(ui);
                                        }
                                    }
                                });

                            if let Some(total) = sub.total.filter(|t| *t > 0) {
                                let used = sub.used_bytes();
                                let frac = (used as f64 / total as f64).clamp(0.0, 1.0);
                                ui.progress(Some(frac)).w_fill();
                                ui.text(format!(
                                    "{} / {} · {} {}",
                                    format_bytes(used),
                                    format_bytes(total),
                                    sub.profile_count,
                                    t!("subs-col-count")
                                ))
                                .text_sm()
                                .muted()
                                .tabular_nums(true);
                            } else {
                                ui.text(format!(
                                    "{} {}",
                                    sub.profile_count,
                                    t!("subs-col-count")
                                ))
                                .text_sm()
                                .muted();
                            }
                        });
                    }
                }

                rtl_dialog_actions(ui, |ui| {
                    if !snap.persisted.subscriptions.is_empty()
                        && ui
                            .button(t!("servers-update-all"))
                            .icon(IconName::Refresh)
                            .primary()
                            .small()
                            .loading(app.is_busy("refresh-all"))
                            .clicked()
                    {
                        app.trigger_refresh_all_subs();
                    }
                    if ui.button(t!("action-close")).outline().small().clicked() {
                        app.renaming_sub = None;
                        ui.close_dialog("manage-subs");
                    }
                });
            });
        });

    if ui.dialog_dismissed("manage-subs") {
        app.renaming_sub = None;
    }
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
        ui.close_dialog("manage-subs");
        ui.open_dialog("remove-sub");
    }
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
                        if ui
                            .button(t!("action-copy"))
                            .icon(IconName::Copy)
                            .primary()
                            .clicked()
                        {
                            ui.copy_text(&uri);
                            ui.toast(t!("action-copied"));
                        }
                        if ui.button(t!("action-close")).outline().clicked() {
                            app.share_server_node = None;
                            ui.close_dialog("share-server");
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
                        ui.text_input(name).w_fill();
                    });
                    rtl_field(ui, t!("servers-field-host"), |ui| {
                        ui.text_input(host).w_fill();
                    });
                    rtl_field(ui, t!("servers-field-port"), |ui| {
                        ui.number_input(port, 1..=65535);
                    });
                    rtl_dialog_actions(ui, |ui| {
                        if ui.button(t!("action-cancel")).outline().clicked() {
                            cancel_edit = true;
                            ui.close_dialog("edit-server");
                        }
                        if ui.button(t!("action-save")).primary().clicked() {
                            save_edit = true;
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

    if let Some(dropped) = ui.dropped_text() {
        if !dropped.trim().is_empty() {
            if !app.add_input.is_empty() && !app.add_input.ends_with('\n') {
                app.add_input.push('\n');
            }
            app.add_input.push_str(dropped.trim());
        }
    }

    let is_sub = looks_like_subscription_url(&app.add_input);
    let preview = if !is_sub && !app.add_input.trim().is_empty() {
        Some(parse_import_text(&app.add_input, None))
    } else {
        None
    };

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
                ui.row().gap(8).children(|ui| {
                    if ui.button(t!("add-go-dashboard")).primary().clicked() {
                        app.page = Page::Home;
                    }
                    if ui.button(t!("add-go-servers")).outline().clicked() {
                        app.page = Page::Servers;
                    }
                });
            });
        }

        card_fill(ui, |ui| {
            rtl_field(ui, t!("add-input-label"), |ui| {
                ui.text_input(&mut app.add_input)
                    .placeholder(t!("add-input-placeholder"))
                    .multiline(8)
                    .h(180)
                    .w_fill();
            });

            if is_sub {
                pill(ui, t!("add-detected-sub").to_string(), pal.route_direct);
                rtl_field(ui, t!("add-sub-name-label"), |ui| {
                    ui.text_input(&mut app.add_sub_name)
                        .placeholder(t!("add-sub-name-placeholder"))
                        .w_fill();
                });
                ui.checkbox(&mut app.add_sub_auto_update, t!("add-sub-auto-update"));
            } else if let Some(rep) = &preview {
                if !rep.nodes.is_empty() {
                    pill(
                        ui,
                        t!("add-detected-nodes", count = rep.nodes.len()).to_string(),
                        pal.success,
                    );
                }
                if let Some(first_err) = rep.errors.first() {
                    ui.text(first_err).text_sm().text_color(pal.warning);
                }
            }

            let submit_disabled = app.add_input.trim().is_empty()
                || (!is_sub && preview.as_ref().is_none_or(|p| p.nodes.is_empty()));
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
                    if is_sub {
                        app.trigger_add_subscription();
                    } else {
                        match app.ctrl.import_links(&app.add_input) {
                            Ok((added, skipped, _)) => {
                                app.add_input.clear();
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
    });
}
