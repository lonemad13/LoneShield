//! LoneShield v3.0 Modern Routing Rules Workspace:
//! Compact unified Routing Mode & Priority strip on top, followed by a balanced full-height
//! 2-column body (Left/Right mirrored: Curated Rule Packs + Live Route Tester | Custom Rules Manager).

use crate::service::AppSnapshot;
use crate::state::packs::{evaluate_route, RouteMatchReason, BUILTIN_PACKS};
use crate::state::{
    new_id, AppSplitMode, RoutingMode, RoutingRule, RuleAction, RuleKind, RulePriority, TunnelMode,
};
use crate::ui::components::{
    action_color, action_label, card_fill, card_header, hairline, inset, page_banner, pill,
    reconnect_banner, rtl_dialog_actions, static_page, status_dot, v_hairline,
};
use crate::ui::dashboard::app_process_badge;
use crate::ui::locale::{is_rtl, normalize_search, rtl_right_align};
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, IconName, TableColumn, Ui};

pub fn render_rules(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let running = snap.tunnel.state.is_active();
    let rtl = is_rtl();

    let mut open_split_picker = false;
    let split_active_count = if snap.persisted.settings.app_split_mode == AppSplitMode::OnlySelected
    {
        snap.persisted.settings.split_tunnel_apps.len()
    } else {
        0
    };

    static_page(ui, |ui| {
        page_banner(
            ui,
            t!("rules-title").to_string(),
            t!("rules-subtitle").to_string(),
            |ui| {
                let split_btn_lbl = if split_active_count > 0 {
                    t!("rules-split-btn-active", count = split_active_count).to_string()
                } else {
                    t!("rules-split-btn").to_string()
                };
                let split_btn = ui.button(&split_btn_lbl).icon(IconName::Layers).small();
                let split_resp = if split_active_count > 0 {
                    split_btn.primary()
                } else {
                    split_btn.outline()
                };
                if split_resp.clicked() {
                    open_split_picker = true;
                }
                if snap.datasets.ready {
                    pill(ui, t!("rules-datasets-ready").to_string(), pal.success);
                } else {
                    pill(ui, t!("rules-datasets-missing").to_string(), pal.warning);
                }
                let ds_locked = running
                    && snap.persisted.settings.routing_mode == RoutingMode::Smart;
                if ui
                    .button(t!("action-update-now"))
                    .icon(IconName::Download)
                    .outline()
                    .small()
                    .disabled(ds_locked)
                    .loading(app.is_busy("datasets"))
                    .clicked()
                {
                    app.trigger_update_datasets();
                }
            },
        );

        if snap.config_diverged {
            let busy = app.is_tunnel_busy();
            reconnect_banner(ui, t!("reconnect-apply-banner"), busy, || {
                app.trigger_connect();
            });
        }

        // Top Unified Routing Mode & Custom Rules Priority Strip
        ui.row()
            .w_fill()
            .px(14)
            .py(10)
            .gap(14)
            .bg(pal.surface)
            .border(1, pal.border)
            .rounded(12)
            .items_center()
            .justify_between()
            .children(|ui| {
                let draw_mode = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.row().items_center().gap(10).children(|ui| {
                        let cur_mode = snap.persisted.settings.routing_mode;
                        let mut next_mode: Option<RoutingMode> = None;
                        let mut draw_pills = |ui: &mut Ui<'_>| {
                            ui.row()
                                .p(3)
                                .gap(4)
                                .bg(pal.surface_elevated)
                                .border(1, pal.border)
                                .rounded(9)
                                .items_center()
                                .children(|ui| {
                                    let mut draw_btn = |ui: &mut Ui<'_>, m: RoutingMode, lbl: String| {
                                        let active = cur_mode == m;
                                        let btn = ui.button(&lbl).small().disabled(running && !active);
                                        let resp = if active { btn.primary() } else { btn.ghost() };
                                        if resp.clicked() && !running && !active {
                                            next_mode = Some(m);
                                        }
                                    };
                                    if rtl {
                                        draw_btn(ui, RoutingMode::Global, t!("routing-global").to_string());
                                        draw_btn(ui, RoutingMode::Smart, t!("routing-smart").to_string());
                                    } else {
                                        draw_btn(ui, RoutingMode::Smart, t!("routing-smart").to_string());
                                        draw_btn(ui, RoutingMode::Global, t!("routing-global").to_string());
                                    }
                                });
                        };
                        if rtl {
                            draw_pills(ui);
                            ui.text(t!("rules-mode-card")).font_semibold();
                        } else {
                            ui.text(t!("rules-mode-card")).font_semibold();
                            draw_pills(ui);
                        }
                        if let Some(rmode) = next_mode {
                            app.update_settings(|s| s.routing_mode = rmode);
                        }
                    });
                };

                let draw_priority = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    if snap.persisted.settings.routing_mode == RoutingMode::Smart {
                        let mut priority = snap.persisted.settings.rule_priority;
                        let opts = [
                            (
                                RulePriority::AfterIran,
                                t!("rules-priority-after").to_string(),
                            ),
                            (
                                RulePriority::BeforeIran,
                                t!("rules-priority-before").to_string(),
                            ),
                        ];
                        ui.row().items_center().gap(8).children(|ui| {
                            if rtl {
                                if ui
                                    .select(&mut priority, &opts)
                                    .disabled(running)
                                    .w(215)
                                    .changed()
                                {
                                    app.update_settings(|s| s.rule_priority = priority);
                                }
                                ui.text(t!("rules-priority-label")).text_sm().muted();
                            } else {
                                ui.text(t!("rules-priority-label")).text_sm().muted();
                                if ui
                                    .select(&mut priority, &opts)
                                    .disabled(running)
                                    .w(215)
                                    .changed()
                                {
                                    app.update_settings(|s| s.rule_priority = priority);
                                }
                            }
                        });
                    } else {
                        let gdesc = t!("routing-global-desc").to_string();
                        let txt = ui.text(&gdesc).text_sm().muted();
                        if rtl {
                            txt.text_align(rtl_right_align(&gdesc));
                        }
                    }
                };

                if rtl {
                    draw_priority(ui, app);
                    v_hairline(ui, 22.0);
                    draw_mode(ui, app);
                } else {
                    draw_mode(ui, app);
                    v_hairline(ui, 22.0);
                    draw_priority(ui, app);
                }
            });

        // Balanced Full-Height 2-Column Workspace (Packs + Route Tester | Custom Rules)
        let rules = snap.persisted.rules.clone();
        let mut remove_idx: Option<usize> = None;
        let mut toggle_idx: Option<usize> = None;
        let mut cycle_idx: Option<usize> = None;

        ui.row()
            .fill()
            .gap(14)
            .items_stretch()
            .children(|ui| {
                // Column A (348px): Built-in Rule Packs (all 5 fit cleanly!) + Live Route Tester
                let draw_packs_and_tester = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    ui.column()
                        .w(348)
                        .h_fill()
                        .gap(10)
                        .items_stretch()
                        .children(|ui| {
                            // Built-in Curated Rule Packs — compact rhythm so all 5 packs fit with zero cutoff!
                            ui.column()
                                .fill()
                                .p(13)
                                .gap(8)
                                .bg(pal.surface)
                                .border(1, pal.border)
                                .rounded_lg()
                                .shadow_sm()
                                .items_stretch()
                                .children(|ui| {
                                    card_header(
                                        ui,
                                        t!("rules-packs-card").to_string(),
                                        None,
                                        |_| {},
                                    );
                                    hairline(ui);
                                    let enabled_packs = &snap.persisted.settings.enabled_packs;
                                    ui.scroll().fill().children(|ui| {
                                        ui.column()
                                            .w_fill()
                                            .gap(6)
                                            .items_stretch()
                                            .children(|ui| {
                                                for (idx, pack) in BUILTIN_PACKS.iter().enumerate() {
                                                    if idx > 0 {
                                                        hairline(ui);
                                                    }
                                                    let mut is_on =
                                                        enabled_packs.iter().any(|p| p == pack.id);
                                                    let title = pack_display_name(pack.id);
                                                    let desc = match pack.id {
                                                        "iran_apps" => {
                                                            t!("pack-iran-apps-desc").to_string()
                                                        }
                                                        "adblock" => {
                                                            t!("pack-adblock-desc").to_string()
                                                        }
                                                        "ai" => t!("pack-ai-desc").to_string(),
                                                        "dev" => t!("pack-dev-desc").to_string(),
                                                        "gaming_stores" => {
                                                            t!("pack-gaming-desc").to_string()
                                                        }
                                                        _ => String::new(),
                                                    };
                                                    ui.column()
                                                        .w_fill()
                                                        .gap(2)
                                                        .items_stretch()
                                                        .children(|ui| {
                                                            ui.row()
                                                                .w_fill()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap(8)
                                                                .children(|ui| {
                                                                    let draw_head = |ui: &mut Ui<'_>| {
                                                                        ui.row()
                                                                            .items_center()
                                                                            .gap(6)
                                                                            .children(|ui| {
                                                                                if rtl {
                                                                                    pill(
                                                                                        ui,
                                                                                        action_label(
                                                                                            pack.action,
                                                                                        ),
                                                                                        action_color(
                                                                                            pack.action,
                                                                                        ),
                                                                                    );
                                                                                    ui.text(format!(
                                                                                        "{title} ({})",
                                                                                        pack.item_count()
                                                                                    ))
                                                                                    .text_size(12.5)
                                                                                    .font_semibold()
                                                                                    .truncate();
                                                                                } else {
                                                                                    ui.text(format!(
                                                                                        "{title} ({})",
                                                                                        pack.item_count()
                                                                                    ))
                                                                                    .text_size(12.5)
                                                                                    .font_semibold()
                                                                                    .truncate();
                                                                                    pill(
                                                                                        ui,
                                                                                        action_label(
                                                                                            pack.action,
                                                                                        ),
                                                                                        action_color(
                                                                                            pack.action,
                                                                                        ),
                                                                                    );
                                                                                }
                                                                            });
                                                                    };
                                                                    let mut draw_sw =
                                                                        |ui: &mut Ui<'_>| {
                                                                            if ui
                                                                                .switch(&mut is_on, "")
                                                                                .changed()
                                                                            {
                                                                                if let Err(e) = app
                                                                                    .ctrl
                                                                                    .toggle_rule_pack(
                                                                                        pack.id, is_on,
                                                                                    )
                                                                                {
                                                                                    ui.toast(e);
                                                                                }
                                                                            }
                                                                        };
                                                                    if rtl {
                                                                        draw_sw(ui);
                                                                        draw_head(ui);
                                                                    } else {
                                                                        draw_head(ui);
                                                                        draw_sw(ui);
                                                                    }
                                                                });
                                                            let d = ui
                                                                .text(&desc)
                                                                .text_size(10.5)
                                                                .muted()
                                                                .truncate()
                                                                .tooltip(&desc);
                                                            if rtl {
                                                                d.text_align(rtl_right_align(&desc));
                                                            }
                                                        });
                                                }
                                            });
                                    });
                                });

                            // Instant Live Route Tester (always visible right below Rule Packs)
                            ui.column()
                                .w_fill()
                                .p(13)
                                .gap(8)
                                .bg(pal.surface)
                                .border(1, pal.border)
                                .rounded_lg()
                                .shadow_sm()
                                .items_stretch()
                                .children(|ui| {
                                    card_header(ui, t!("rules-tester-card").to_string(), None, |_| {});
                                    ui.row().w_fill().items_center().gap(6).children(|ui| {
                                        if rtl {
                                            ui.text_input(&mut app.route_test_app)
                                                .placeholder(t!("rules-tester-app"))
                                                .w(124);
                                            ui.text_input(&mut app.route_test_host)
                                                .placeholder(t!("rules-tester-host"))
                                                .w_fill();
                                        } else {
                                            ui.text_input(&mut app.route_test_host)
                                                .placeholder(t!("rules-tester-host"))
                                                .w_fill();
                                            ui.text_input(&mut app.route_test_app)
                                                .placeholder(t!("rules-tester-app"))
                                                .w(124);
                                        }
                                    });
                                    if !app.route_test_host.trim().is_empty()
                                        || !app.route_test_app.trim().is_empty()
                                    {
                                        let s = &snap.persisted.settings;
                                        let res = evaluate_route(
                                            &app.route_test_host,
                                            if app.route_test_app.trim().is_empty() {
                                                None
                                            } else {
                                                Some(app.route_test_app.as_str())
                                            },
                                            s.tunnel_mode,
                                            s.block_ipv6_leaks,
                                            s.routing_mode,
                                            s.rule_priority,
                                            &snap.persisted.rules,
                                            &s.enabled_packs,
                                            &s.games,
                                            s.app_split_mode,
                                            &s.split_tunnel_apps,
                                        );
                                        let reason_text = format_route_reason(&res.reason);
                                        inset(ui, |ui| {
                                            ui.row()
                                                .w_fill()
                                                .items_center()
                                                .justify_between()
                                                .gap(8)
                                                .children(|ui| {
                                                    let draw_badge = |ui: &mut Ui<'_>| {
                                                        pill(
                                                            ui,
                                                            action_label(res.action),
                                                            action_color(res.action),
                                                        );
                                                    };
                                                    let draw_reason = |ui: &mut Ui<'_>| {
                                                        let t = ui
                                                            .text(&reason_text)
                                                            .text_size(11.5)
                                                            .muted()
                                                            .w_fill();
                                                        if rtl {
                                                            t.text_align(rtl_right_align(&reason_text));
                                                        }
                                                    };
                                                    if rtl {
                                                        draw_reason(ui);
                                                        draw_badge(ui);
                                                    } else {
                                                        draw_badge(ui);
                                                        draw_reason(ui);
                                                    }
                                                });
                                        });
                                    }
                                });
                        });
                };

                // Column B (fill): Custom Rules Editor
                let mut draw_custom_rules = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    card_fill(ui, |ui| {
                        card_header(
                            ui,
                            t!("rules-custom-card", count = rules.len()).to_string(),
                            None,
                            |ui| {
                                if ui
                                    .button(t!("action-export"))
                                    .icon(IconName::Copy)
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    let json = app.ctrl.export_rules_json();
                                    ui.copy_text(&json);
                                    ui.toast(t!("action-copied"));
                                }
                                if ui
                                    .button(t!("action-import"))
                                    .icon(IconName::Upload)
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    app.import_rules_text.clear();
                                    ui.open_dialog("import-rules");
                                }
                            },
                        );

                        let kind_opts = [
                            (RuleKind::DomainSuffix, t!("rules-kind-suffix").to_string()),
                            (RuleKind::Domain, t!("rules-kind-domain").to_string()),
                            (RuleKind::Ip, t!("rules-kind-ip").to_string()),
                            (RuleKind::Cidr, t!("rules-kind-cidr").to_string()),
                            (RuleKind::ProcessName, t!("rules-kind-process").to_string()),
                        ];
                        let action_opts = [
                            (RuleAction::Direct, t!("rules-action-direct").to_string()),
                            (RuleAction::Proxy, t!("rules-action-proxy").to_string()),
                            (RuleAction::Block, t!("rules-action-block").to_string()),
                        ];

                        // Sleek 2-row inline add strip so inputs never cramp at 1040px–1160px
                        let mut do_add = false;
                        ui.column().w_fill().gap(8).items_stretch().children(|ui| {
                            ui.row().w_fill().items_center().gap(6).children(|ui| {
                                let mut draw_kind = |ui: &mut Ui<'_>| {
                                    ui.select(&mut app.new_rule_kind, &kind_opts).w(134);
                                };
                                let mut draw_val = |ui: &mut Ui<'_>| {
                                    let resp = ui
                                        .text_input(&mut app.new_rule_value)
                                        .placeholder(t!("rules-add-placeholder"))
                                        .w_fill()
                                        .response();
                                    if resp.changed() {
                                        app.rule_error = None;
                                    }
                                    if resp.submitted() {
                                        do_add = true;
                                    }
                                };
                                if rtl {
                                    draw_val(ui);
                                    draw_kind(ui);
                                } else {
                                    draw_kind(ui);
                                    draw_val(ui);
                                }
                            });
                            ui.row().w_fill().items_center().gap(6).children(|ui| {
                                let draw_scope = |ui: &mut Ui<'_>, app: &mut LoneShieldApp, submit: &mut bool| {
                                    if app.new_rule_kind != RuleKind::ProcessName {
                                        if ui
                                            .text_input(&mut app.new_rule_scope)
                                            .placeholder(t!("rules-scope-placeholder"))
                                            .w_fill()
                                            .submitted()
                                        {
                                            *submit = true;
                                        }
                                    } else {
                                        ui.column().w_fill().children(|_| {});
                                    }
                                };
                                let draw_action = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                                    ui.select(&mut app.new_rule_action, &action_opts).w(96);
                                };
                                let draw_btn = |ui: &mut Ui<'_>, submit: &mut bool| {
                                    if ui
                                        .button(t!("action-add"))
                                        .icon(IconName::Plus)
                                        .primary()
                                        .small()
                                        .clicked()
                                    {
                                        *submit = true;
                                    }
                                };
                                if rtl {
                                    draw_btn(ui, &mut do_add);
                                    draw_action(ui, app);
                                    draw_scope(ui, app, &mut do_add);
                                } else {
                                    draw_scope(ui, app, &mut do_add);
                                    draw_action(ui, app);
                                    draw_btn(ui, &mut do_add);
                                }
                            });
                        });
                        if do_add {
                            let candidate = RoutingRule {
                                id: new_id(),
                                kind: app.new_rule_kind,
                                value: app.new_rule_value.clone(),
                                action: app.new_rule_action,
                                enabled: true,
                                program: if app.new_rule_scope.trim().is_empty() {
                                    None
                                } else {
                                    Some(app.new_rule_scope.clone())
                                },
                            };
                            match candidate.normalize() {
                                Ok(clean) => {
                                    let mut next = rules.clone();
                                    next.insert(0, clean);
                                    if let Err(e) = app.ctrl.save_rules(next) {
                                        app.rule_error = Some(e);
                                    } else {
                                        app.new_rule_value.clear();
                                        app.new_rule_scope.clear();
                                        app.rule_error = None;
                                    }
                                }
                                Err(e) => app.rule_error = Some(e),
                            }
                        }

                        if let Some(err) = &app.rule_error {
                            let t = ui.text(err).text_sm().text_color(pal.danger);
                            if rtl {
                                t.text_align(rtl_right_align(err));
                            }
                        }

                        hairline(ui);

                        if rules.is_empty() {
                            ui.column()
                                .fill()
                                .items_center()
                                .justify_center()
                                .gap(6)
                                .px(18)
                                .children(|ui| {
                                    ui.icon(IconName::GitBranch).text_color(pal.text_faint);
                                    ui.text(t!("rules-empty")).text_sm().font_medium().muted();
                                    ui.text(t!("rules-empty-hint"))
                                        .text_size(11.5)
                                        .muted()
                                        .text_align(cpui::Align::Center);
                                });
                        } else {
                            let c_on = t!("rules-col-on").to_string();
                            let c_type = t!("rules-col-type").to_string();
                            let c_match = t!("rules-col-match").to_string();
                            let c_app = t!("rules-col-app").to_string();
                            let c_action = t!("rules-col-action").to_string();
                            let c_ops = t!("servers-col-actions").to_string();
                            let cols = if rtl {
                                [
                                    TableColumn::new(&c_ops).w(34),
                                    TableColumn::new(&c_action).w(68),
                                    TableColumn::new(&c_app).w(66),
                                    TableColumn::new(&c_match).w_fill(),
                                    TableColumn::new(&c_type).w(68),
                                    TableColumn::new(&c_on).w(32),
                                ]
                            } else {
                                [
                                    TableColumn::new(&c_on).w(32),
                                    TableColumn::new(&c_type).w(68),
                                    TableColumn::new(&c_match).w_fill(),
                                    TableColumn::new(&c_app).w(66),
                                    TableColumn::new(&c_action).w(68),
                                    TableColumn::new(&c_ops).w(34),
                                ]
                            };
                            ui.table(&cols, rules.len()).h_fill().show(|row, idx| {
                                let r = &rules[idx];
                                let kind_lbl = match r.kind {
                                    RuleKind::Domain => t!("rules-kind-domain").to_string(),
                                    RuleKind::DomainSuffix => {
                                        t!("rules-kind-suffix").to_string()
                                    }
                                    RuleKind::Ip => t!("rules-kind-ip").to_string(),
                                    RuleKind::Cidr => t!("rules-kind-cidr").to_string(),
                                    RuleKind::ProcessName => {
                                        t!("rules-kind-process").to_string()
                                    }
                                };
                                let act_col = action_color(r.action);
                                let mut draw_on = |ui: &mut Ui<'_>| {
                                    let mut en = r.enabled;
                                    if ui.checkbox(&mut en, "").changed() {
                                        toggle_idx = Some(idx);
                                    }
                                };
                                let mut draw_act = |ui: &mut Ui<'_>| {
                                    ui.row().items_center().gap(3).children(|ui| {
                                        if !rtl {
                                            status_dot(ui, act_col);
                                        }
                                        if ui
                                            .button(action_label(r.action))
                                            .small()
                                            .ghost()
                                            .tooltip(t!("rules-action-cycle-tip"))
                                            .clicked()
                                        {
                                            cycle_idx = Some(idx);
                                        }
                                        if rtl {
                                            status_dot(ui, act_col);
                                        }
                                    });
                                };
                                let mut draw_del = |ui: &mut Ui<'_>| {
                                    if ui
                                        .button(t!("action-delete"))
                                        .icon(IconName::Trash)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(t!("action-delete"))
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                };
                                let draw_val = |ui: &mut Ui<'_>| {
                                    ui.text(&r.value)
                                        .text_sm()
                                        .mono()
                                        .truncate()
                                        .tooltip(&r.value);
                                };
                                let draw_app = |ui: &mut Ui<'_>| {
                                    let p = r.program.as_deref().unwrap_or("—");
                                    let t = ui.text(p).text_sm().muted().truncate();
                                    if r.program.is_some() {
                                        t.tooltip(p);
                                    }
                                };
                                let draw_kind = |ui: &mut Ui<'_>| {
                                    ui.text(&kind_lbl).text_sm().muted().truncate();
                                };
                                if rtl {
                                    row.cell(|ui| draw_del(ui));
                                    row.cell(|ui| draw_act(ui));
                                    row.cell(|ui| draw_app(ui));
                                    row.cell(|ui| draw_val(ui));
                                    row.cell(|ui| draw_kind(ui));
                                    row.cell(|ui| draw_on(ui));
                                } else {
                                    row.cell(|ui| draw_on(ui));
                                    row.cell(|ui| draw_kind(ui));
                                    row.cell(|ui| draw_val(ui));
                                    row.cell(|ui| draw_app(ui));
                                    row.cell(|ui| draw_act(ui));
                                    row.cell(|ui| draw_del(ui));
                                }
                            });
                        }
                    });
                };

                if rtl {
                    draw_custom_rules(ui, app);
                    draw_packs_and_tester(ui, app);
                } else {
                    draw_packs_and_tester(ui, app);
                    draw_custom_rules(ui, app);
                }
            });

        if let Some(idx) = toggle_idx {
            let mut next = rules.clone();
            next[idx].enabled = !next[idx].enabled;
            if let Err(e) = app.ctrl.save_rules(next) {
                ui.toast(e);
            }
        }
        if let Some(idx) = cycle_idx {
            let mut next = rules.clone();
            next[idx].action = match next[idx].action {
                RuleAction::Direct => RuleAction::Proxy,
                RuleAction::Proxy => RuleAction::Block,
                RuleAction::Block => RuleAction::Direct,
            };
            if let Err(e) = app.ctrl.save_rules(next) {
                ui.toast(e);
            }
        }
        if let Some(idx) = remove_idx {
            let mut next = rules.clone();
            next.remove(idx);
            if let Err(e) = app.ctrl.save_rules(next) {
                ui.toast(e);
            }
        }
    });

    if open_split_picker {
        app.refresh_split_apps();
        app.split_search.clear();
        app.split_custom_exe.clear();
        ui.open_dialog("split-tunnel");
    }

    render_split_tunnel_dialog(ui, app, snap);

    // Import rules JSON dialog
    let mut do_import = false;
    ui.dialog("import-rules")
        .title(t!("rules-import-title"))
        .children(|ui| {
            ui.column().w(460).gap(12).items_stretch().children(|ui| {
                ui.text_input(&mut app.import_rules_text)
                    .placeholder(t!("rules-import-placeholder"))
                    .multiline(8)
                    .h(180)
                    .w_fill();
                let import_empty = app.import_rules_text.trim().is_empty();
                rtl_dialog_actions(ui, |ui| {
                    let mut draw_cancel = |ui: &mut Ui<'_>| {
                        if ui.button(t!("action-cancel")).outline().clicked() {
                            app.import_rules_text.clear();
                            ui.close_dialog("import-rules");
                        }
                    };
                    let mut draw_confirm = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("action-import"))
                            .primary()
                            .disabled(import_empty)
                            .clicked()
                        {
                            do_import = true;
                        }
                    };
                    if rtl {
                        draw_confirm(ui);
                        draw_cancel(ui);
                    } else {
                        draw_cancel(ui);
                        draw_confirm(ui);
                    }
                });
            });
        });

    if ui.dialog_dismissed("import-rules") {
        app.import_rules_text.clear();
    }

    if do_import {
        match app.ctrl.import_rules_json(&app.import_rules_text) {
            Ok(count) => {
                app.import_rules_text.clear();
                ui.close_dialog("import-rules");
                ui.toast(t!("rules-imported-count", count = count));
            }
            Err(e) => {
                ui.toast(e);
            }
        }
    }
}

fn pack_display_name(pack_id: &str) -> String {
    match pack_id {
        "iran_apps" => t!("pack-iran-apps-name").to_string(),
        "adblock" => t!("pack-adblock-name").to_string(),
        "ai" => t!("pack-ai-name").to_string(),
        "dev" => t!("pack-dev-name").to_string(),
        "gaming_stores" => t!("pack-gaming-name").to_string(),
        other => other.to_string(),
    }
}

fn format_route_reason(reason: &RouteMatchReason) -> String {
    match reason {
        RouteMatchReason::GamingBypass(app) => {
            t!("route-reason-gaming", app = app.as_str()).to_string()
        }
        RouteMatchReason::PrivateIp => t!("route-reason-private").to_string(),
        RouteMatchReason::Ipv6LeakBlock => t!("route-reason-ipv6").to_string(),
        RouteMatchReason::PackRule { pack_id, value } => {
            let pack_name = pack_display_name(pack_id);
            t!(
                "route-reason-pack",
                pack = pack_name.as_str(),
                value = value.as_str()
            )
            .to_string()
        }
        RouteMatchReason::CustomRule(val) => {
            t!("route-reason-custom", value = val.as_str()).to_string()
        }
        RouteMatchReason::IranTld => t!("route-reason-iran").to_string(),
        RouteMatchReason::SplitTunnelProxy(app) => {
            t!("route-reason-split-proxy", app = app.as_str()).to_string()
        }
        RouteMatchReason::SplitTunnelBypass => t!("route-reason-split-bypass").to_string(),
        RouteMatchReason::GlobalDefault => t!("route-reason-global").to_string(),
        RouteMatchReason::SmartDefault => t!("route-reason-smart").to_string(),
    }
}

/// Visual Per-App Split Tunneling Dialog:
/// - **All Apps (with exceptions):** 1-click Direct / Proxy / Default rule per Windows app.
/// - **Only Selected Apps (Whitelist):** ONLY toggled apps go through VPN; the rest of Windows stays Direct.
fn render_split_tunnel_dialog(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    if !ui.is_dialog_open("split-tunnel") {
        return;
    }

    let pal = theme::palette();
    let rtl = is_rtl();
    let s = &snap.persisted.settings;
    let cur_mode = s.app_split_mode;
    let selected_apps = s.split_tunnel_apps.clone();
    // First-match-wins: matches sing-box rule precedence when duplicate ProcessName rules exist.
    let mut proc_rules: std::collections::HashMap<String, RuleAction> =
        std::collections::HashMap::new();
    for r in &snap.persisted.rules {
        if r.enabled && r.kind == RuleKind::ProcessName {
            proc_rules
                .entry(r.value.to_ascii_lowercase())
                .or_insert(r.action);
        }
    }

    let mut next_mode: Option<AppSplitMode> = None;
    let mut toggle_whitelist: Option<(String, bool)> = None;
    let mut set_exception: Option<(String, Option<RuleAction>)> = None;
    let mut do_add_custom = false;
    let mut do_refresh = false;
    let mut do_close = false;
    let mut do_reconnect = false;

    // Merge discovered catalog + any custom user-selected/ruled apps so nothing is ever hidden.
    let mut catalog = app.split_apps_catalog.clone();
    for exe in &selected_apps {
        if !catalog.iter().any(|a| a.exe.eq_ignore_ascii_case(exe)) {
            catalog.push(crate::win::autostart::RunningApp {
                exe: exe.clone(),
                title: exe.clone(),
            });
        }
    }
    for exe in proc_rules.keys() {
        if !catalog.iter().any(|a| a.exe.eq_ignore_ascii_case(exe)) {
            catalog.push(crate::win::autostart::RunningApp {
                exe: exe.clone(),
                title: exe.clone(),
            });
        }
    }

    let q = normalize_search(&app.split_search);
    catalog.retain(|a| {
        q.is_empty()
            || normalize_search(&a.exe).contains(&q)
            || normalize_search(&a.title).contains(&q)
    });

    // Float active/selected apps cleanly to the top!
    catalog.sort_by(|a, b| {
        let a_pin = match cur_mode {
            AppSplitMode::OnlySelected => selected_apps.iter().any(|x| x.eq_ignore_ascii_case(&a.exe)),
            AppSplitMode::AllApps => proc_rules.contains_key(&a.exe.to_ascii_lowercase()),
        };
        let b_pin = match cur_mode {
            AppSplitMode::OnlySelected => selected_apps.iter().any(|x| x.eq_ignore_ascii_case(&b.exe)),
            AppSplitMode::AllApps => proc_rules.contains_key(&b.exe.to_ascii_lowercase()),
        };
        b_pin.cmp(&a_pin).then_with(|| a.exe.cmp(&b.exe))
    });

    ui.dialog("split-tunnel")
        .title(t!("split-dialog-title"))
        .children(|ui| {
            ui.column().w(540).gap(10).items_stretch().children(|ui| {
                // 1. Mode Switcher (All Apps vs Only Selected Whitelist)
                let mut mode_val = cur_mode;
                if ui.segmented(&mut mode_val).w_fill().children(|g| {
                    if rtl {
                        g.item(AppSplitMode::OnlySelected, t!("split-mode-only-selected"));
                        g.item(AppSplitMode::AllApps, t!("split-mode-all-apps"));
                    } else {
                        g.item(AppSplitMode::AllApps, t!("split-mode-all-apps"));
                        g.item(AppSplitMode::OnlySelected, t!("split-mode-only-selected"));
                    }
                }) {
                    next_mode = Some(mode_val);
                }

                let mode_desc = match cur_mode {
                    AppSplitMode::AllApps => t!("split-mode-all-desc").to_string(),
                    AppSplitMode::OnlySelected => t!("split-mode-only-desc").to_string(),
                };
                if rtl {
                    ui.text(&mode_desc)
                        .text_sm()
                        .muted()
                        .text_align(rtl_right_align(&mode_desc));
                } else {
                    ui.text(&mode_desc).text_sm().muted();
                }

                if cur_mode == AppSplitMode::OnlySelected && selected_apps.is_empty() {
                    ui.alert(t!("split-empty-whitelist-warn")).warning();
                }
                if s.tunnel_mode == TunnelMode::Gaming && !s.games.is_empty() {
                    ui.alert(t!("split-gaming-note"));
                }
                if snap.config_diverged {
                    let busy = app.is_tunnel_busy();
                    reconnect_banner(ui, t!("reconnect-apply-banner"), busy, || {
                        do_reconnect = true;
                    });
                }

                // 2. Search + Refresh + Manual .exe Quick Add
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    let mut draw_refresh = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("action-refresh"))
                            .icon(IconName::Refresh)
                            .icon_only()
                            .outline()
                            .small()
                            .tooltip(t!("action-refresh"))
                            .clicked()
                        {
                            do_refresh = true;
                        }
                    };
                    let draw_search = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        ui.text_input(&mut app.split_search)
                            .placeholder(t!("split-search-placeholder"))
                            .w_fill();
                    };
                    if rtl {
                        draw_refresh(ui);
                        draw_search(ui, app);
                    } else {
                        draw_search(ui, app);
                        draw_refresh(ui);
                    }
                });

                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    let draw_add = |ui: &mut Ui<'_>, app: &LoneShieldApp, submit: &mut bool| {
                        if ui
                            .button(t!("action-add"))
                            .icon(IconName::Plus)
                            .outline()
                            .small()
                            .disabled(app.split_custom_exe.trim().is_empty())
                            .clicked()
                        {
                            *submit = true;
                        }
                    };
                    let draw_in = |ui: &mut Ui<'_>, app: &mut LoneShieldApp, submit: &mut bool| {
                        if ui
                            .text_input(&mut app.split_custom_exe)
                            .placeholder(t!("split-custom-placeholder"))
                            .mono()
                            .w_fill()
                            .submitted()
                            && !app.split_custom_exe.trim().is_empty()
                        {
                            *submit = true;
                        }
                    };
                    if rtl {
                        draw_add(ui, app, &mut do_add_custom);
                        draw_in(ui, app, &mut do_add_custom);
                    } else {
                        draw_in(ui, app, &mut do_add_custom);
                        draw_add(ui, app, &mut do_add_custom);
                    }
                });

                hairline(ui);

                // 3. Scrollable Visual App Catalog
                ui.scroll().w_fill().h(260).children(|ui| {
                    ui.column().w_fill().gap(5).items_stretch().children(|ui| {
                        if catalog.is_empty() {
                            ui.column()
                                .w_fill()
                                .py(36)
                                .gap(6)
                                .items_center()
                                .children(|ui| {
                                    ui.icon(IconName::Search).text_color(pal.text_faint);
                                    ui.text(t!("split-search-empty")).text_sm().muted();
                                });
                            return;
                        }
                        for item in &catalog {
                            let (ico, ico_col) = app_process_badge(&item.exe);
                            let exe_lower = item.exe.to_ascii_lowercase();
                            let is_wl = selected_apps
                                .iter()
                                .any(|x| x.eq_ignore_ascii_case(&exe_lower));
                            let cur_rule = proc_rules.get(&exe_lower).copied();

                            ui.row()
                                .w_fill()
                                .px(10)
                                .py(7)
                                .gap(10)
                                .bg(pal.surface_elevated)
                                .border(
                                    1,
                                    if (cur_mode == AppSplitMode::OnlySelected && is_wl)
                                        || (cur_mode == AppSplitMode::AllApps && cur_rule.is_some())
                                    {
                                        pal.primary.alpha(0.35)
                                    } else {
                                        pal.border
                                    },
                                )
                                .rounded(9)
                                .items_center()
                                .justify_between()
                                .children(|ui| {
                                    let draw_app = |ui: &mut Ui<'_>| {
                                        ui.row().items_center().gap(8).children(|ui| {
                                            let draw_icon = |ui: &mut Ui<'_>| {
                                                ui.row()
                                                    .w(28)
                                                    .h(28)
                                                    .bg(ico_col.alpha(0.14))
                                                    .rounded(7)
                                                    .items_center()
                                                    .justify_center()
                                                    .children(|ui| {
                                                        ui.icon(ico).text_color(ico_col);
                                                    });
                                            };
                                            let draw_names = |ui: &mut Ui<'_>| {
                                                let col = ui.column().gap(1);
                                                let col = if rtl {
                                                    col.items_end()
                                                } else {
                                                    col.items_start()
                                                };
                                                col.children(|ui| {
                                                    ui.text(&item.title)
                                                        .text_sm()
                                                        .font_semibold()
                                                        .truncate();
                                                    ui.text(&item.exe)
                                                        .text_size(11)
                                                        .mono()
                                                        .muted()
                                                        .truncate();
                                                });
                                            };
                                            if rtl {
                                                draw_names(ui);
                                                draw_icon(ui);
                                            } else {
                                                draw_icon(ui);
                                                draw_names(ui);
                                            }
                                        });
                                    };

                                    let mut draw_ctrl = |ui: &mut Ui<'_>| match cur_mode {
                                        AppSplitMode::OnlySelected => {
                                            let mut checked = is_wl;
                                            if ui.switch(&mut checked, "").changed() {
                                                toggle_whitelist = Some((item.exe.clone(), checked));
                                            }
                                        }
                                        AppSplitMode::AllApps => {
                                            ui.row().items_center().gap(3).children(|ui| {
                                                let mut btn_state =
                                                    |ui: &mut Ui<'_>,
                                                     act: Option<RuleAction>,
                                                     lbl: String| {
                                                        let active = cur_rule == act;
                                                        let b = ui.button(&lbl).small();
                                                        let resp = if active {
                                                            b.primary()
                                                        } else {
                                                            b.ghost()
                                                        };
                                                        if resp.clicked() && !active {
                                                            set_exception =
                                                                Some((item.exe.clone(), act));
                                                        }
                                                    };
                                                if cur_rule == Some(RuleAction::Block) {
                                                    pill(
                                                        ui,
                                                        t!("rules-action-block").to_string(),
                                                        pal.route_block,
                                                    );
                                                }
                                                if rtl {
                                                    btn_state(
                                                        ui,
                                                        Some(RuleAction::Proxy),
                                                        t!("rules-action-proxy").to_string(),
                                                    );
                                                    btn_state(
                                                        ui,
                                                        Some(RuleAction::Direct),
                                                        t!("rules-action-direct").to_string(),
                                                    );
                                                    btn_state(
                                                        ui,
                                                        None,
                                                        t!("servers-sort-default").to_string(),
                                                    );
                                                } else {
                                                    btn_state(
                                                        ui,
                                                        None,
                                                        t!("servers-sort-default").to_string(),
                                                    );
                                                    btn_state(
                                                        ui,
                                                        Some(RuleAction::Direct),
                                                        t!("rules-action-direct").to_string(),
                                                    );
                                                    btn_state(
                                                        ui,
                                                        Some(RuleAction::Proxy),
                                                        t!("rules-action-proxy").to_string(),
                                                    );
                                                }
                                            });
                                        }
                                    };

                                    if rtl {
                                        draw_ctrl(ui);
                                        draw_app(ui);
                                    } else {
                                        draw_app(ui);
                                        draw_ctrl(ui);
                                    }
                                });
                        }
                    });
                });

                rtl_dialog_actions(ui, |ui| {
                    if ui.button(t!("action-close")).primary().clicked() {
                        do_close = true;
                    }
                });
            });
        });

    if let Some(mode) = next_mode {
        app.update_settings(|cfg| cfg.app_split_mode = mode);
    }
    if do_refresh {
        app.refresh_split_apps();
    }
    if let Some((exe, enabled)) = toggle_whitelist {
        if let Err(e) = app.ctrl.set_split_tunnel_app(&exe, enabled) {
            ui.toast(e);
        }
    }
    if let Some((exe, action)) = set_exception {
        if let Err(e) = app.ctrl.set_app_rule(&exe, action) {
            ui.toast(e);
        }
    }
    if do_add_custom {
        let raw = app.split_custom_exe.clone();
        match crate::state::normalize_program_name(&raw) {
            Ok(exe) => {
                if cur_mode == AppSplitMode::AllApps && proc_rules.contains_key(&exe) {
                    app.split_custom_exe.clear();
                    ui.toast(t!("split-rule-already-exists", app = exe.as_str()));
                } else {
                    let res = match cur_mode {
                        AppSplitMode::OnlySelected => app.ctrl.set_split_tunnel_app(&exe, true),
                        AppSplitMode::AllApps => {
                            app.ctrl.set_app_rule(&exe, Some(RuleAction::Direct))
                        }
                    };
                    match res {
                        Ok(()) => app.split_custom_exe.clear(),
                        Err(e) => {
                            ui.toast(e);
                        }
                    }
                }
            }
            Err(e) => {
                ui.toast(e);
            }
        }
    }
    if do_reconnect {
        app.trigger_connect();
    }
    if do_close {
        ui.close_dialog("split-tunnel");
    }
}
