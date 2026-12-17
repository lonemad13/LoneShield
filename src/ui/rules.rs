//! LoneShield v2.2 Decluttered Rules Page:
//! Single sleek Routing Mode bar, clean 2×2 Built-in Rule Packs, full-height Custom Rules
//! with internal scrolling, and a dedicated Instant Route Tester modal dialog.

use crate::service::AppSnapshot;
use crate::state::packs::{evaluate_route, RouteMatchReason, BUILTIN_PACKS};
use crate::state::{new_id, RoutingMode, RoutingRule, RuleAction, RuleKind, RulePriority};
use crate::ui::components::{
    action_color, action_label, card, card_fill, card_header, inset, page_banner, pill,
    reconnect_banner, rtl_dialog_actions, static_page,
};
use crate::ui::locale::is_rtl;
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, Align, IconName, TableColumn, Ui};

pub fn render_rules(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let running = snap.tunnel.state.is_active();
    let rtl = is_rtl();
    let mut open_tester = false;

    static_page(ui, |ui| {
        page_banner(
            ui,
            t!("rules-title").to_string(),
            String::new(),
            |ui| {
                if ui
                    .button(t!("rules-tester-card"))
                    .icon(IconName::Search)
                    .outline()
                    .small()
                    .clicked()
                {
                    open_tester = true;
                }
                if snap.datasets.ready {
                    pill(ui, t!("rules-datasets-ready").to_string(), pal.success);
                } else {
                    pill(ui, t!("rules-datasets-missing").to_string(), pal.warning);
                }
                if ui
                    .button(t!("action-update-now"))
                    .icon(IconName::Download)
                    .outline()
                    .small()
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

        // Compact Single-Row Routing Mode & Priority Bar
        ui.row()
            .w_fill()
            .px(16)
            .py(12)
            .gap(12)
            .bg(pal.surface)
            .border(1, pal.border.alpha(0.80))
            .rounded_lg()
            .items_center()
            .justify_between()
            .children(|ui| {
                let mut rmode = snap.persisted.settings.routing_mode;
                let mut rmode_changed = false;
                let mut priority = snap.persisted.settings.rule_priority;
                let mut priority_changed = false;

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

                let mut draw_mode = |ui: &mut Ui<'_>| {
                    ui.row().items_center().gap(10).children(|ui| {
                        let mut draw_seg = |ui: &mut Ui<'_>| {
                            ui.row().disabled(running).children(|ui| {
                                rmode_changed = ui.segmented(&mut rmode).children(|g| {
                                    g.item(RoutingMode::Smart, t!("routing-smart"));
                                    g.item(RoutingMode::Global, t!("routing-global"));
                                });
                            });
                        };
                        if rtl {
                            draw_seg(ui);
                            ui.text(t!("rules-mode-card")).font_semibold();
                        } else {
                            ui.text(t!("rules-mode-card")).font_semibold();
                            draw_seg(ui);
                        }
                    });
                };

                let mut draw_priority = |ui: &mut Ui<'_>| {
                    if snap.persisted.settings.routing_mode == RoutingMode::Smart {
                        ui.row().items_center().gap(8).children(|ui| {
                            if rtl {
                                if ui.select(&mut priority, &opts).disabled(running).changed() {
                                    priority_changed = true;
                                }
                                ui.text(t!("rules-priority-label")).text_sm().muted();
                            } else {
                                ui.text(t!("rules-priority-label")).text_sm().muted();
                                if ui.select(&mut priority, &opts).disabled(running).changed() {
                                    priority_changed = true;
                                }
                            }
                        });
                    }
                };

                if rtl {
                    draw_priority(ui);
                    draw_mode(ui);
                } else {
                    draw_mode(ui);
                    draw_priority(ui);
                }

                if rmode_changed {
                    app.update_settings(|s| s.routing_mode = rmode);
                }
                if priority_changed {
                    app.update_settings(|s| s.rule_priority = priority);
                }
            });

        // Clean 2×2 Built-in Rule Packs (calm borderless-feel tiles, highlighted only when ON)
        card(ui, |ui| {
            card_header(ui, t!("rules-packs-card").to_string(), None, |_| {});
            let enabled_packs = &snap.persisted.settings.enabled_packs;
            for chunk in BUILTIN_PACKS.chunks(2) {
                ui.row()
                    .w_fill()
                    .gap(10)
                    .items_stretch()
                    .children(|ui| {
                        for pack in chunk {
                            let mut is_on = enabled_packs.iter().any(|p| p == pack.id);
                            let title = pack_display_name(pack.id);
                            let desc = match pack.id {
                                "adblock" => t!("pack-adblock-desc").to_string(),
                                "ai" => t!("pack-ai-desc").to_string(),
                                "dev" => t!("pack-dev-desc").to_string(),
                                "gaming_stores" => t!("pack-gaming-desc").to_string(),
                                _ => String::new(),
                            };
                            ui.column()
                                .w_fill()
                                .p(12)
                                .gap(4)
                                .bg(pal.surface_elevated)
                                .border(
                                    1,
                                    if is_on {
                                        action_color(pack.action).alpha(0.45)
                                    } else {
                                        pal.border.alpha(0.25)
                                    },
                                )
                                .rounded_md()
                                .items_stretch()
                                .children(|ui| {
                                    ui.row()
                                        .w_fill()
                                        .items_center()
                                        .justify_between()
                                        .gap(8)
                                        .children(|ui| {
                                            let draw_head = |ui: &mut Ui<'_>| {
                                                ui.row().items_center().gap(7).children(|ui| {
                                                    ui.text(&title).font_semibold().truncate();
                                                    ui.text(format!("({})", pack.suffixes.len()))
                                                        .text_sm()
                                                        .muted();
                                                });
                                            };
                                            let mut draw_sw = |ui: &mut Ui<'_>| {
                                                if ui.switch(&mut is_on, "").changed() {
                                                    if let Err(e) =
                                                        app.ctrl.toggle_rule_pack(pack.id, is_on)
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
                                    if rtl {
                                        ui.text(&desc).text_sm().muted().text_align(Align::End);
                                    } else {
                                        ui.text(&desc).text_sm().muted();
                                    }
                                });
                        }
                    });
            }
        });

        // Full-height Custom Rules Editor Card (internal scroll only on the table!)
        let rules = snap.persisted.rules.clone();
        let mut remove_idx: Option<usize> = None;
        let mut toggle_idx: Option<usize> = None;
        let mut cycle_idx: Option<usize> = None;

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

            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.select(&mut app.new_rule_kind, &kind_opts).w(134);
                if ui
                    .text_input(&mut app.new_rule_value)
                    .placeholder(t!("rules-add-placeholder"))
                    .w_fill()
                    .changed()
                {
                    app.rule_error = None;
                }
                if app.new_rule_kind != RuleKind::ProcessName {
                    ui.text_input(&mut app.new_rule_scope)
                        .placeholder(t!("rules-scope-placeholder"))
                        .w(160);
                }
                ui.select(&mut app.new_rule_action, &action_opts).w(108);
                if ui
                    .button(t!("action-add"))
                    .icon(IconName::Plus)
                    .primary()
                    .clicked()
                {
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
            });

            if let Some(err) = &app.rule_error {
                ui.text(err).text_sm().text_color(pal.danger);
            }

            if rules.is_empty() {
                ui.column()
                    .fill()
                    .items_center()
                    .justify_center()
                    .gap(6)
                    .children(|ui| {
                        ui.icon(IconName::GitBranch).text_color(pal.text_faint);
                        ui.text(t!("rules-empty")).text_sm().muted();
                    });
            } else {
                ui.scroll().fill().children(|ui| {
                    let c_on = t!("rules-col-on").to_string();
                    let c_type = t!("rules-col-type").to_string();
                    let c_match = t!("rules-col-match").to_string();
                    let c_app = t!("rules-col-app").to_string();
                    let c_action = t!("rules-col-action").to_string();
                    let c_ops = t!("servers-col-actions").to_string();
                    let cols = [
                        TableColumn::new(&c_on).w(48),
                        TableColumn::new(&c_type).w(112),
                        TableColumn::new(&c_match).w_fill(),
                        TableColumn::new(&c_app).w(120),
                        TableColumn::new(&c_action).w(110),
                        TableColumn::new(&c_ops).w(84),
                    ];
                    ui.table(&cols, rules.len()).show(|row, idx| {
                        let r = &rules[idx];
                        row.cell(|ui| {
                            let mut en = r.enabled;
                            if ui.checkbox(&mut en, "").changed() {
                                toggle_idx = Some(idx);
                            }
                        });
                        row.text(match r.kind {
                            RuleKind::Domain => t!("rules-kind-domain").to_string(),
                            RuleKind::DomainSuffix => t!("rules-kind-suffix").to_string(),
                            RuleKind::Ip => t!("rules-kind-ip").to_string(),
                            RuleKind::Cidr => t!("rules-kind-cidr").to_string(),
                            RuleKind::ProcessName => t!("rules-kind-process").to_string(),
                        });
                        row.text(&r.value);
                        row.text(r.program.as_deref().unwrap_or("—"));
                        row.cell(|ui| {
                            if ui
                                .button(action_label(r.action))
                                .small()
                                .outline()
                                .clicked()
                            {
                                cycle_idx = Some(idx);
                            }
                        });
                        row.cell(|ui| {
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
                        });
                    });
                });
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

    if open_tester {
        ui.open_dialog("route-tester");
    }

    // Instant Route Tester Modal Dialog
    ui.dialog("route-tester")
        .title(t!("rules-tester-card"))
        .children(|ui| {
            ui.column().w(500).gap(12).items_stretch().children(|ui| {
                if rtl {
                    ui.text(t!("rules-tester-desc"))
                        .text_sm()
                        .muted()
                        .text_align(Align::End);
                } else {
                    ui.text(t!("rules-tester-desc")).text_sm().muted();
                }
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.text_input(&mut app.route_test_host)
                        .placeholder(t!("rules-tester-host"))
                        .w_fill();
                    ui.text_input(&mut app.route_test_app)
                        .placeholder(t!("rules-tester-app"))
                        .w(160);
                });
                if !app.route_test_host.trim().is_empty() || !app.route_test_app.trim().is_empty() {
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
                    );
                    let reason_text = format_route_reason(&res.reason);
                    inset(ui, |ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(10)
                            .children(|ui| {
                                let draw_result = |ui: &mut Ui<'_>| {
                                    ui.row().items_center().gap(8).children(|ui| {
                                        if rtl {
                                            pill(
                                                ui,
                                                action_label(res.action),
                                                action_color(res.action),
                                            );
                                            ui.text(t!("rules-tester-result")).text_sm().muted();
                                        } else {
                                            ui.text(t!("rules-tester-result")).text_sm().muted();
                                            pill(
                                                ui,
                                                action_label(res.action),
                                                action_color(res.action),
                                            );
                                        }
                                    });
                                };
                                let draw_reason = |ui: &mut Ui<'_>| {
                                    ui.text(&reason_text).text_sm().muted().truncate();
                                };
                                if rtl {
                                    draw_reason(ui);
                                    draw_result(ui);
                                } else {
                                    draw_result(ui);
                                    draw_reason(ui);
                                }
                            });
                    });
                }
                rtl_dialog_actions(ui, |ui| {
                    if ui.button(t!("action-close")).outline().small().clicked() {
                        ui.close_dialog("route-tester");
                    }
                });
            });
        });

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
                rtl_dialog_actions(ui, |ui| {
                    if ui.button(t!("action-cancel")).outline().clicked() {
                        app.import_rules_text.clear();
                        ui.close_dialog("import-rules");
                    }
                    if ui
                        .button(t!("action-import"))
                        .primary()
                        .disabled(app.import_rules_text.trim().is_empty())
                        .clicked()
                    {
                        do_import = true;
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
        RouteMatchReason::GlobalDefault => t!("route-reason-global").to_string(),
        RouteMatchReason::SmartDefault => t!("route-reason-smart").to_string(),
    }
}
