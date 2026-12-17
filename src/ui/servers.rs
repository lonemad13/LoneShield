//! Servers & Subscriptions management page + unified Add Connection page (reachable in BOTH Simple and Advanced modes).

use crate::core::ConnectionState;
use crate::parser::uri::encode_uri;
use crate::parser::{looks_like_subscription_url, parse_import_text};
use crate::service::AppSnapshot;
use crate::state::ServerNode;
use crate::ui::components::{card, card_header, page_container, page_header, pill, qr_code_canvas};
use crate::ui::{theme, LoneShieldApp, Page};
use cpui::{t, IconName, TableColumn, Ui};

pub fn render_servers(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let mut toggle_lang = false;
    let running = snap.tunnel.state.is_active();
    let transitioning = matches!(
        snap.tunnel.state,
        ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
    );
    let latencies = app.ctrl.latencies_snapshot();
    let speeds = app.ctrl.speeds_snapshot();

    let query = app.server_search.trim().to_ascii_lowercase();
    let filtered: Vec<ServerNode> = snap
        .persisted
        .servers
        .iter()
        .filter(|s| {
            query.is_empty()
                || s.name.to_ascii_lowercase().contains(&query)
                || s.server.to_ascii_lowercase().contains(&query)
                || s.protocol
                    .protocol_label()
                    .to_ascii_lowercase()
                    .contains(&query)
        })
        .cloned()
        .collect();

    let mut select_id: Option<String> = None;
    let mut test_id: Option<String> = None;
    let mut speed_id: Option<String> = None;
    let mut share_node: Option<(String, String)> = None;
    let mut edit_node: Option<ServerNode> = None;
    let mut ask_delete_id: Option<String> = None;

    page_container(ui, |ui| {
        page_header(
            ui,
            t!("servers-title").to_string(),
            t!("servers-subtitle").to_string(),
            snap.persisted.settings.language,
            &mut toggle_lang,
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
                        .disabled(running)
                        .loading(app.is_busy("fastest"))
                        .clicked()
                    {
                        app.trigger_select_fastest();
                    }
                }
            },
        );

        // Search input + Servers table card
        card(ui, |ui| {
            ui.text_input(&mut app.server_search)
                .placeholder(t!("servers-search-placeholder"))
                .w_fill();

            if filtered.is_empty() {
                ui.empty(t!("servers-empty"));
            } else {
                let c_name = t!("servers-col-name").to_string();
                let c_proto = t!("servers-col-protocol").to_string();
                let c_addr = t!("servers-col-address").to_string();
                let c_lat = t!("servers-col-latency").to_string();
                let c_spd = t!("servers-col-speed").to_string();
                let c_act = t!("servers-col-actions").to_string();
                let cols = [
                    TableColumn::new(&c_name).w(175),
                    TableColumn::new(&c_proto).w(92),
                    TableColumn::new(&c_addr).w(165),
                    TableColumn::new(&c_lat).w(76),
                    TableColumn::new(&c_spd).w(88),
                    TableColumn::new(&c_act).w_fill(),
                ];
                ui.table(&cols, filtered.len()).show(|row, idx| {
                    let s = &filtered[idx];
                    let is_active = snap.persisted.active_server_id.as_deref() == Some(s.id.as_str());

                    row.cell(|ui| {
                        ui.row().items_center().gap(6).children(|ui| {
                            ui.text(&s.name).font_medium();
                            if is_active {
                                pill(ui, t!("servers-active-tag").to_string(), theme::SUCCESS);
                            }
                        });
                    });
                    row.cell(|ui| {
                        pill(
                            ui,
                            s.protocol.protocol_label().to_string(),
                            theme::PRIMARY_HOVER,
                        );
                    });
                    row.text(s.address_display());
                    row.cell(|ui| match latencies.get(&s.id) {
                        Some(Some(ms)) => {
                            pill(ui, format!("{ms} ms"), theme::latency_color(*ms));
                        }
                        Some(None) => {
                            pill(ui, t!("dash-no-answer").to_string(), theme::DANGER);
                        }
                        None => {
                            ui.text("—").muted();
                        }
                    });
                    row.cell(|ui| {
                        if let Some(sp) = speeds.get(&s.id) {
                            ui.text(format!("↓{:.1} ↑{:.1}M", sp.download_mbps, sp.upload_mbps))
                                .text_sm()
                                .tabular_nums(true);
                        } else {
                            ui.text("—").muted();
                        }
                    });
                    row.cell(|ui| {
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
                                .outline()
                                .small()
                                .loading(app.is_busy(&format!("test-{}", s.id)))
                                .clicked()
                            {
                                test_id = Some(s.id.clone());
                            }
                            let more = ui
                                .button("")
                                .icon(IconName::More)
                                .ghost()
                                .small()
                                .response();
                            ui.dropdown_menu(&more).children(|ui| {
                                if ui
                                    .menu_item(t!("servers-share-qr"))
                                    .icon(IconName::Share)
                                    .clicked()
                                {
                                    share_node = Some((s.name.clone(), encode_uri(s)));
                                }
                                if ui
                                    .menu_item(t!("servers-speed-test"))
                                    .icon(IconName::Zap)
                                    .clicked()
                                {
                                    speed_id = Some(s.id.clone());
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
                                    .disabled(running && is_active)
                                    .clicked()
                                {
                                    ask_delete_id = Some(s.id.clone());
                                }
                            });
                        });
                    });
                });
            }
        });

        // Subscriptions card
        render_subscriptions_card(ui, app, snap);
    });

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
        app.edit_server_draft = Some((node.id.clone(), node.name.clone(), node.server.clone(), node.port));
        ui.open_dialog("edit-server");
    }
    if let Some(id) = ask_delete_id {
        app.pending_delete_server = Some(id);
        ui.open_dialog("delete-server");
    }

    render_server_dialogs(ui, app, snap);

    if toggle_lang {
        app.toggle_language(ui);
    }
}

fn render_subscriptions_card(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let mut refresh_sub: Option<String> = None;
    let mut start_rename: Option<(String, String)> = None;
    let mut save_rename: Option<(String, String)> = None;
    let mut ask_remove_sub: Option<String> = None;

    card(ui, |ui| {
        card_header(ui, t!("subs-section-title").to_string(), None, |_| {});
        if snap.persisted.subscriptions.is_empty() {
            ui.text(t!("subs-empty")).text_sm().muted();
            return;
        }
        let sc_name = t!("subs-col-name").to_string();
        let sc_cnt = t!("subs-col-count").to_string();
        let sc_st = t!("subs-col-status").to_string();
        let sc_act = t!("subs-col-actions").to_string();
        let cols = [
            TableColumn::new(&sc_name).w(220),
            TableColumn::new(&sc_cnt).w(90),
            TableColumn::new(&sc_st).w(180),
            TableColumn::new(&sc_act).w_fill(),
        ];
        ui.table(&cols, snap.persisted.subscriptions.len())
            .show(|row, idx| {
                let sub = &snap.persisted.subscriptions[idx];
                let editing = app
                    .renaming_sub
                    .as_ref()
                    .is_some_and(|(id, _)| id == &sub.id);

                row.cell(|ui| {
                    if editing {
                        if let Some((id, name_buf)) = &mut app.renaming_sub {
                            let id_clone = id.clone();
                            ui.row().gap(6).children(|ui| {
                                ui.text_input(name_buf)
                                    .placeholder(t!("subs-rename-placeholder"))
                                    .w(150);
                                if ui.button(t!("action-save")).primary().small().clicked() {
                                    save_rename = Some((id_clone, name_buf.clone()));
                                }
                            });
                        }
                    } else {
                        ui.text(&sub.name).font_medium();
                    }
                });
                row.text(sub.profile_count.to_string());
                row.cell(|ui| {
                    if let Some(err) = &sub.last_error {
                        pill(ui, err.chars().take(28).collect::<String>(), theme::DANGER);
                    } else if sub.is_expired() {
                        pill(ui, t!("dash-sub-expired").to_string(), theme::DANGER);
                    } else if sub.is_low_data() {
                        pill(ui, t!("dash-sub-low").to_string(), theme::WARNING);
                    } else {
                        pill(ui, t!("dash-sub-active").to_string(), theme::SUCCESS);
                    }
                });
                row.cell(|ui| {
                    ui.row().gap(6).children(|ui| {
                        if ui
                            .button(t!("action-refresh"))
                            .outline()
                            .small()
                            .loading(app.is_busy(&format!("sub-{}", sub.id)))
                            .clicked()
                        {
                            refresh_sub = Some(sub.id.clone());
                        }
                        if !editing && ui.button(t!("action-edit")).ghost().small().clicked() {
                            start_rename = Some((sub.id.clone(), sub.name.clone()));
                        }
                        if ui.button(t!("action-delete")).ghost().small().clicked() {
                            ask_remove_sub = Some(sub.id.clone());
                        }
                    });
                });
            });
    });

    if let Some(id) = refresh_sub {
        app.trigger_refresh_sub(id);
    }
    if let Some(pair) = start_rename {
        app.renaming_sub = Some(pair);
    }
    if let Some((id, new_name)) = save_rename {
        match app.ctrl.rename_subscription(&id, &new_name) {
            Ok(()) => {
                app.renaming_sub = None;
                ui.toast(t!("action-save"));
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

fn render_server_dialogs(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    // Delete server confirm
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

    // Remove subscription confirm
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

    // Share server QR & URI modal
    ui.dialog("share-server")
        .title(t!("servers-share-title"))
        .children(|ui| {
            if let Some((name, uri)) = app.share_server_node.clone() {
                ui.column().w(440).gap(12).items_center().children(|ui| {
                    ui.heading(&name).font_semibold();
                    ui.text(t!("servers-share-desc")).text_sm().muted();
                    qr_code_canvas(ui, &uri, 210.0);
                    let mut uri_ro = uri.clone();
                    ui.text_input(&mut uri_ro).w_fill();
                    ui.row().w_fill().justify_end().gap(8).children(|ui| {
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
                            ui.close_dialog("share-server");
                        }
                    });
                });
            }
        });

    // Edit server modal
    let mut save_edit = false;
    ui.dialog("edit-server")
        .title(t!("servers-edit-title"))
        .children(|ui| {
            if let Some((_, name, host, port)) = &mut app.edit_server_draft {
                ui.column().w(400).gap(12).children(|ui| {
                    ui.field(t!("servers-field-name")).children(|ui| {
                        ui.text_input(name).w_fill();
                    });
                    ui.field(t!("servers-field-host")).children(|ui| {
                        ui.text_input(host).w_fill();
                    });
                    ui.field(t!("servers-field-port")).children(|ui| {
                        ui.number_input(port, 1..=65535);
                    });
                    ui.row().w_fill().justify_end().gap(8).children(|ui| {
                        if ui.button(t!("action-cancel")).outline().clicked() {
                            ui.close_dialog("edit-server");
                        }
                        if ui.button(t!("action-save")).primary().clicked() {
                            save_edit = true;
                        }
                    });
                });
            }
        });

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
                        ui.toast(t!("action-save"));
                    }
                    Err(e) => {
                        ui.toast(e);
                    }
                }
            }
        }
    }
}

/// Unified Add Connection page: auto-detects subscription URL vs links / Clash YAML / V2Ray JSON.
/// Reachable in BOTH Simple and Advanced interface modes!
pub fn render_add_connection(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let mut toggle_lang = false;

    // Accept dragged-and-dropped proxy links or subscription URLs directly into the window!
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

    page_container(ui, |ui| {
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            if ui
                .button(t!("action-back"))
                .icon(IconName::ChevronLeft)
                .ghost()
                .small()
                .clicked()
            {
                app.page = Page::Servers;
            }
        });

        page_header(
            ui,
            t!("add-title").to_string(),
            t!("add-subtitle").to_string(),
            snap.persisted.settings.language,
            &mut toggle_lang,
            |_| {},
        );

        if let Some(msg) = app.add_feedback.clone() {
            card(ui, |ui| {
                ui.alert(&msg).success().title(t!("add-success-title"));
                ui.row().gap(8).children(|ui| {
                    if ui.button(t!("add-go-dashboard")).primary().clicked() {
                        app.page = Page::Dashboard;
                    }
                    if ui.button(t!("add-go-servers")).outline().clicked() {
                        app.page = Page::Servers;
                    }
                });
            });
        }

        card(ui, |ui| {
            ui.field(t!("add-input-label")).children(|ui| {
                ui.text_input(&mut app.add_input)
                    .placeholder(t!("add-input-placeholder"))
                    .multiline(6)
                    .h(140)
                    .w_fill();
            });

            if is_sub {
                pill(ui, t!("add-detected-sub").to_string(), theme::ROUTE_DIRECT);
                ui.field(t!("add-sub-name-label")).children(|ui| {
                    ui.text_input(&mut app.add_sub_name)
                        .placeholder(t!("add-sub-name-placeholder"))
                        .w_fill();
                });
                ui.switch(&mut app.add_sub_auto_update, t!("add-sub-auto-update"));
            } else if let Some(rep) = &preview {
                if !rep.nodes.is_empty() {
                    pill(
                        ui,
                        t!("add-detected-nodes", count = rep.nodes.len()).to_string(),
                        theme::SUCCESS,
                    );
                }
                if let Some(first_err) = rep.errors.first() {
                    ui.text(first_err).text_sm().text_color(theme::WARNING);
                }
            }

            ui.row().gap(10).items_center().children(|ui| {
                if is_sub {
                    if ui
                        .button(t!("add-submit-sub"))
                        .icon(IconName::Download)
                        .primary()
                        .loading(app.is_busy("add-sub"))
                        .clicked()
                    {
                        app.trigger_add_subscription();
                    }
                } else {
                    let count = preview.as_ref().map(|r| r.nodes.len()).unwrap_or(0);
                    if ui
                        .button(t!("add-submit-links"))
                        .icon(IconName::Plus)
                        .primary()
                        .disabled(count == 0)
                        .clicked()
                    {
                        match app.ctrl.import_links(&app.add_input) {
                            Ok((added, skipped, _)) => {
                                app.add_input.clear();
                                app.add_feedback = Some(format!(
                                    "{added} imported ({skipped} duplicate skipped)"
                                ));
                            }
                            Err(e) => {
                                ui.toast(e);
                            }
                        }
                    }
                }
                if !app.add_input.is_empty() && ui.button(t!("action-clear")).ghost().clicked() {
                    app.add_input.clear();
                }
            });
        });
    });

    if toggle_lang {
        app.toggle_language(ui);
    }
}
