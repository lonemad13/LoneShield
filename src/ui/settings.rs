//! LoneShield v2.2 Categorized Sidebar Settings Page:
//! Calm, executive 4-category navigation (General, Protection, DNS & Core, Backup & About)
//! displaying only 4–7 spacious controls at a time with zero visual overwhelm and zero page scroll.

use crate::service::AppSnapshot;
use crate::state::backup::BACKUP_EXT;
use crate::state::{DnsProtocol, Language, RefreshInterval};
use crate::ui::components::{
    card_fill, card_header, inset, page_banner, pill, reconnect_banner, rtl_dialog_actions,
    rtl_field, setting_row, static_page,
};
use crate::ui::locale::is_rtl;
use crate::ui::{theme, HotkeyState, LoneShieldApp};
use cpui::{t, Align, FileDialog, IconName, Ui};
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsCategory {
    #[default]
    General,
    Protection,
    Network,
    Backup,
}

pub fn render_settings(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let running = snap.tunnel.state.is_active();

    if app.settings_draft.is_none() {
        app.settings_draft = Some(snap.persisted.settings.clone());
    }

    if let Some([path]) = ui.file_dialog_result("backup-export-file") {
        let mut target = path.clone();
        if target.extension().is_none() {
            target.set_extension(BACKUP_EXT);
        }
        app.backup_export_path = Some(target);
        app.backup_pw.zeroize();
        app.backup_pw_confirm.zeroize();
        ui.open_dialog("backup-export-pw");
    }
    if let Some([path]) = ui.file_dialog_result("backup-restore-file") {
        app.backup_restore_path = Some(path.clone());
        app.backup_pw.zeroize();
        ui.open_dialog("backup-restore-pw");
    }

    let mut save_draft_now = false;
    let mut discard_draft_now = false;
    let mut check_core_path: Option<String> = None;
    let mut open_expert_dialog = false;

    let draft_dirty = app.settings_draft.as_ref().is_some_and(|d| {
        let s = &snap.persisted.settings;
        d.direct_dns != s.direct_dns
            || d.proxy_dns != s.proxy_dns
            || d.singbox_path != s.singbox_path
            || d.proxy_port != s.proxy_port
            || d.mtu != s.mtu
            || d.geoip_url != s.geoip_url
            || d.geosite_url != s.geosite_url
            || d.log_level != s.log_level
            || d.failover_threshold != s.failover_threshold
    });

    static_page(ui, |ui| {
        ui.column()
            .fill()
            .items_center()
            .children(|ui| {
                ui.column()
                    .w(900)
                    .h_fill()
                    .gap(12)
                    .items_stretch()
                    .children(|ui| {
                        page_banner(
                            ui,
                            t!("settings-title").to_string(),
                            String::new(),
                            |ui| {
                                if draft_dirty {
                                    pill(ui, t!("settings-unsaved").to_string(), pal.warning);
                                    if ui.button(t!("action-discard")).outline().small().clicked() {
                                        discard_draft_now = true;
                                    }
                                    if ui.button(t!("action-save")).primary().small().clicked() {
                                        save_draft_now = true;
                                    }
                                }
                            },
                        );

                        if snap.config_diverged {
                            let busy = app.is_tunnel_busy();
                            reconnect_banner(ui, t!("reconnect-apply-banner"), busy, || {
                                app.trigger_connect();
                            });
                        }

                        // Clean 2-Column Categorized Workspace: Sidebar Categories (220px) | Calm Focused Panel (fill)
                        ui.row()
                            .fill()
                            .gap(14)
                            .items_stretch()
                            .children(|ui| {
                let mut next_cat: Option<SettingsCategory> = None;
                let cur_cat = app.settings_category;

                let mut draw_sidebar = |ui: &mut Ui<'_>| {
                    let categories = [
                        (
                            SettingsCategory::General,
                            IconName::Settings,
                            t!("settings-cat-general").to_string(),
                        ),
                        (
                            SettingsCategory::Protection,
                            IconName::ShieldCheck,
                            t!("settings-cat-protection").to_string(),
                        ),
                        (
                            SettingsCategory::Network,
                            IconName::Globe,
                            t!("settings-cat-network").to_string(),
                        ),
                        (
                            SettingsCategory::Backup,
                            IconName::Download,
                            t!("settings-cat-backup").to_string(),
                        ),
                    ];
                    ui.column()
                        .w(220)
                        .h_fill()
                        .p(10)
                        .gap(6)
                        .bg(pal.surface)
                        .border(1, pal.border.alpha(0.80))
                        .rounded_lg()
                        .items_stretch()
                        .children(|ui| {
                            for (cat, icon, label) in categories {
                                let active = cur_cat == cat;
                                let btn = ui.button(&label).icon(icon).w_fill();
                                let resp = if active { btn.primary() } else { btn.ghost() };
                                if resp.clicked() {
                                    next_cat = Some(cat);
                                }
                            }
                        });
                };

                let mut draw_panel = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                    card_fill(ui, |ui| {
                        // Constrain form column comfortably so wide 1920px screens remain readable & calm!
                        ui.column()
                            .w_fill()
                            .gap(14)
                            .items_stretch()
                            .children(|ui| match cur_cat {
                                SettingsCategory::General => {
                                    card_header(
                                        ui,
                                        t!("settings-cat-general").to_string(),
                                        None,
                                        |_| {},
                                    );
                                    ui.separator();

                                    let mut dark = snap.persisted.settings.dark_mode;
                                    setting_row(ui, t!("settings-theme").to_string(), None, |ui| {
                                        if ui.segmented(&mut dark).children(|g| {
                                            g.item(true, t!("theme-dark"));
                                            g.item(false, t!("theme-light"));
                                        }) {
                                            app.request_dark_mode(dark);
                                        }
                                    });

                                    let mut lang = snap.persisted.settings.language;
                                    let lang_opts = [
                                        (Language::En, "English".to_string()),
                                        (Language::Fa, "فارسی".to_string()),
                                    ];
                                    setting_row(
                                        ui,
                                        t!("settings-language").to_string(),
                                        None,
                                        |ui| {
                                            if ui.select(&mut lang, &lang_opts).changed() {
                                                app.request_language(lang);
                                            }
                                        },
                                    );

                                    let mut cadence = snap.persisted.settings.subscription_refresh;
                                    let cadence_opts = [
                                        (RefreshInterval::Minutes30, t!("interval-30m").to_string()),
                                        (RefreshInterval::Hours1, t!("interval-1h").to_string()),
                                        (RefreshInterval::Hours3, t!("interval-3h").to_string()),
                                        (RefreshInterval::Hours6, t!("interval-6h").to_string()),
                                        (RefreshInterval::Hours12, t!("interval-12h").to_string()),
                                        (RefreshInterval::Hours24, t!("interval-24h").to_string()),
                                        (RefreshInterval::Off, t!("interval-off").to_string()),
                                    ];
                                    setting_row(
                                        ui,
                                        t!("settings-sub-interval").to_string(),
                                        None,
                                        |ui| {
                                            if ui.select(&mut cadence, &cadence_opts).changed() {
                                                app.update_settings(|s| {
                                                    s.subscription_refresh = cadence
                                                });
                                            }
                                        },
                                    );

                                    let mut auto_ds = snap.persisted.settings.auto_update_datasets;
                                    setting_row(
                                        ui,
                                        t!("settings-auto-datasets").to_string(),
                                        None,
                                        |ui| {
                                            if ui.switch(&mut auto_ds, "").changed() {
                                                app.update_settings(|s| {
                                                    s.auto_update_datasets = auto_ds
                                                });
                                            }
                                        },
                                    );

                                    ui.separator();

                                    let mut autostart = snap.persisted.settings.autostart;
                                    setting_row(
                                        ui,
                                        t!("settings-autostart").to_string(),
                                        None,
                                        |ui| {
                                            let sw =
                                                ui.switch(&mut autostart, "").disabled(!snap.elevated);
                                            let resp = if !snap.elevated {
                                                sw.tooltip(t!("settings-admin-required"))
                                            } else {
                                                sw
                                            };
                                            if resp.changed() {
                                                app.update_settings(|s| s.autostart = autostart);
                                            }
                                        },
                                    );

                                    let mut tray = snap.persisted.settings.minimize_to_tray;
                                    setting_row(
                                        ui,
                                        t!("settings-minimize-tray").to_string(),
                                        None,
                                        |ui| {
                                            if ui.switch(&mut tray, "").changed() {
                                                app.update_settings(|s| s.minimize_to_tray = tray);
                                            }
                                        },
                                    );

                                    let mut hotkey = snap.persisted.settings.global_hotkey_enabled;
                                    let hotkey_conflict =
                                        matches!(app.hotkey_state, HotkeyState::Failed(_));
                                    setting_row(
                                        ui,
                                        t!("settings-global-hotkey").to_string(),
                                        if hotkey && hotkey_conflict {
                                            Some(t!("settings-hotkey-conflict").to_string())
                                        } else {
                                            None
                                        },
                                        |ui| {
                                            if ui.switch(&mut hotkey, "").changed() {
                                                app.hotkey_state = HotkeyState::Idle;
                                                app.update_settings(|s| {
                                                    s.global_hotkey_enabled = hotkey
                                                });
                                            }
                                        },
                                    );
                                }

                                SettingsCategory::Protection => {
                                    card_header(
                                        ui,
                                        t!("settings-cat-protection").to_string(),
                                        None,
                                        |ui| {
                                            if snap.kill_switch_file_present
                                                && ui
                                                    .button(t!("settings-unlock-network"))
                                                    .danger()
                                                    .small()
                                                    .loading(app.is_busy("unlock"))
                                                    .clicked()
                                            {
                                                app.trigger_unlock_network();
                                            }
                                        },
                                    );
                                    ui.separator();

                                    let mut ks = snap.persisted.settings.kill_switch;
                                    setting_row(
                                        ui,
                                        t!("settings-kill-switch").to_string(),
                                        None,
                                        |ui| {
                                            let sw =
                                                ui.switch(&mut ks, "").disabled(!snap.elevated);
                                            let resp = if !snap.elevated {
                                                sw.tooltip(t!("settings-admin-required"))
                                            } else {
                                                sw
                                            };
                                            if resp.changed() {
                                                app.update_settings(|s| s.kill_switch = ks);
                                            }
                                        },
                                    );

                                    let mut ipv6 = snap.persisted.settings.block_ipv6_leaks;
                                    setting_row(
                                        ui,
                                        t!("settings-block-ipv6").to_string(),
                                        None,
                                        |ui| {
                                            if ui.switch(&mut ipv6, "").disabled(running).changed()
                                            {
                                                app.update_settings(|s| s.block_ipv6_leaks = ipv6);
                                            }
                                        },
                                    );

                                    let mut sys_proxy = snap.persisted.settings.system_proxy;
                                    setting_row(
                                        ui,
                                        t!("settings-system-proxy").to_string(),
                                        None,
                                        |ui| {
                                            if ui
                                                .switch(&mut sys_proxy, "")
                                                .disabled(running)
                                                .changed()
                                            {
                                                app.update_settings(|s| s.system_proxy = sys_proxy);
                                            }
                                        },
                                    );

                                    ui.separator();

                                    let mut failover = snap.persisted.settings.auto_failover;
                                    setting_row(
                                        ui,
                                        t!("settings-auto-failover").to_string(),
                                        None,
                                        |ui| {
                                            if ui.switch(&mut failover, "").changed() {
                                                app.update_settings(|s| s.auto_failover = failover);
                                            }
                                        },
                                    );

                                    if let Some(d) = &mut app.settings_draft {
                                        setting_row(
                                            ui,
                                            t!("settings-failover-threshold").to_string(),
                                            None,
                                            |ui| {
                                                ui.number_input(&mut d.failover_threshold, 1..=20);
                                            },
                                        );
                                    }

                                    let mut frag = snap.persisted.settings.tls_fragment_default;
                                    setting_row(
                                        ui,
                                        t!("settings-tls-fragment").to_string(),
                                        None,
                                        |ui| {
                                            if ui.switch(&mut frag, "").disabled(running).changed()
                                            {
                                                app.update_settings(|s| {
                                                    s.tls_fragment_default = frag
                                                });
                                            }
                                        },
                                    );
                                }

                                SettingsCategory::Network => {
                                    card_header(
                                        ui,
                                        t!("settings-cat-network").to_string(),
                                        None,
                                        |ui| {
                                            if ui
                                                .button(t!("settings-expert-toggle"))
                                                .icon(IconName::Settings)
                                                .outline()
                                                .small()
                                                .clicked()
                                            {
                                                open_expert_dialog = true;
                                            }
                                        },
                                    );
                                    ui.separator();

                                    if let Some(d) = &mut app.settings_draft {
                                        ui.row().w_fill().gap(12).items_stretch().children(|ui| {
                                            ui.column().w_fill().children(|ui| {
                                                rtl_field(ui, t!("settings-direct-dns"), |ui| {
                                                    ui.text_input(&mut d.direct_dns).w_fill();
                                                });
                                            });
                                            ui.column().w_fill().children(|ui| {
                                                rtl_field(ui, t!("settings-proxy-dns"), |ui| {
                                                    ui.text_input(&mut d.proxy_dns).w_fill();
                                                });
                                            });
                                        });
                                    }

                                    let mut proto = snap.persisted.settings.proxy_dns_protocol;
                                    let proto_opts = [
                                        (DnsProtocol::Tls, "DNS-over-TLS (DoT)".to_string()),
                                        (DnsProtocol::Https, "DNS-over-HTTPS (DoH)".to_string()),
                                        (DnsProtocol::Udp, "UDP".to_string()),
                                    ];
                                    setting_row(
                                        ui,
                                        t!("settings-proxy-dns-proto").to_string(),
                                        None,
                                        |ui| {
                                            if ui
                                                .select(&mut proto, &proto_opts)
                                                .disabled(running)
                                                .changed()
                                            {
                                                app.update_settings(|s| {
                                                    s.proxy_dns_protocol = proto
                                                });
                                            }
                                        },
                                    );

                                    let mut priv_dns = snap.persisted.settings.dns_private;
                                    setting_row(
                                        ui,
                                        t!("settings-dns-private").to_string(),
                                        None,
                                        |ui| {
                                            if ui
                                                .switch(&mut priv_dns, "")
                                                .disabled(running)
                                                .changed()
                                            {
                                                app.update_settings(|s| s.dns_private = priv_dns);
                                            }
                                        },
                                    );

                                    ui.separator();

                                    let checking_core = app.is_busy("check-core");
                                    let sb_ver = app.singbox_version_text.clone();
                                    if let Some(d) = &mut app.settings_draft {
                                        ui.row().w_fill().items_end().gap(8).children(|ui| {
                                            let mut clicked_check = false;
                                            if rtl {
                                                if ui
                                                    .button(t!("settings-check-core"))
                                                    .outline()
                                                    .small()
                                                    .loading(checking_core)
                                                    .clicked()
                                                {
                                                    clicked_check = true;
                                                }
                                                ui.column().w_fill().children(|ui| {
                                                    rtl_field(
                                                        ui,
                                                        t!("settings-singbox-path"),
                                                        |ui| {
                                                            ui.text_input(&mut d.singbox_path)
                                                                .w_fill();
                                                        },
                                                    );
                                                });
                                            } else {
                                                ui.column().w_fill().children(|ui| {
                                                    rtl_field(
                                                        ui,
                                                        t!("settings-singbox-path"),
                                                        |ui| {
                                                            ui.text_input(&mut d.singbox_path)
                                                                .w_fill();
                                                        },
                                                    );
                                                });
                                                if ui
                                                    .button(t!("settings-check-core"))
                                                    .outline()
                                                    .small()
                                                    .loading(checking_core)
                                                    .clicked()
                                                {
                                                    clicked_check = true;
                                                }
                                            }
                                            if clicked_check {
                                                check_core_path = Some(d.singbox_path.clone());
                                            }
                                        });
                                        if let Some(ver) = &sb_ver {
                                            ui.text(ver).text_sm().text_color(pal.success);
                                        }
                                        setting_row(
                                            ui,
                                            t!("settings-proxy-port").to_string(),
                                            None,
                                            |ui| {
                                                ui.number_input(&mut d.proxy_port, 1024..=65535);
                                            },
                                        );
                                    }
                                }

                                SettingsCategory::Backup => {
                                    card_header(
                                        ui,
                                        t!("settings-cat-backup").to_string(),
                                        None,
                                        |_| {},
                                    );
                                    ui.separator();

                                    // Encrypted Backup Block
                                    inset(ui, |ui| {
                                        card_header(
                                            ui,
                                            t!("settings-section-backup").to_string(),
                                            None,
                                            |_| {},
                                        );
                                        if rtl {
                                            ui.text(t!("settings-backup-desc"))
                                                .text_sm()
                                                .muted()
                                                .text_align(Align::End);
                                        } else {
                                            ui.text(t!("settings-backup-desc")).text_sm().muted();
                                        }
                                        rtl_dialog_actions(ui, |ui| {
                                            if ui
                                                .button(t!("settings-backup-export"))
                                                .icon(IconName::Download)
                                                .primary()
                                                .small()
                                                .loading(app.is_busy("backup-export"))
                                                .clicked()
                                            {
                                                let dialog = FileDialog::save_file()
                                                    .file_name("loneshield-backup.lsbackup")
                                                    .filter("LoneShield Backup", &[BACKUP_EXT]);
                                                ui.show_file_dialog("backup-export-file", dialog);
                                            }
                                            if ui
                                                .button(t!("settings-backup-restore"))
                                                .icon(IconName::Upload)
                                                .outline()
                                                .small()
                                                .loading(app.is_busy("backup-restore"))
                                                .clicked()
                                            {
                                                let dialog = FileDialog::open_file()
                                                    .filter("LoneShield Backup", &[BACKUP_EXT]);
                                                ui.show_file_dialog("backup-restore-file", dialog);
                                            }
                                        });
                                    });

                                    // Updates & About Block
                                    inset(ui, |ui| {
                                        card_header(
                                            ui,
                                            t!("settings-section-updates").to_string(),
                                            Some(
                                                t!(
                                                    "settings-version-label",
                                                    version = env!("CARGO_PKG_VERSION")
                                                )
                                                .to_string(),
                                            ),
                                            |ui| {
                                                if ui
                                                    .button(t!("settings-check-updates"))
                                                    .icon(IconName::Refresh)
                                                    .outline()
                                                    .small()
                                                    .loading(app.is_busy("check-update"))
                                                    .clicked()
                                                {
                                                    app.trigger_check_update(false);
                                                }
                                            },
                                        );

                                        let mut auto_upd = snap.persisted.settings.auto_update;
                                        setting_row(
                                            ui,
                                            t!("settings-auto-update").to_string(),
                                            None,
                                            |ui| {
                                                if ui.switch(&mut auto_upd, "").changed() {
                                                    app.update_settings(|s| {
                                                        s.auto_update = auto_upd
                                                    });
                                                }
                                            },
                                        );

                                        if let Some(info) = app.update_info.clone() {
                                            if info.update_available {
                                                ui.row()
                                                    .w_fill()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(8)
                                                    .children(|ui| {
                                                        pill(
                                                            ui,
                                                            t!(
                                                                "settings-update-available",
                                                                version = info.latest.as_str()
                                                            )
                                                            .to_string(),
                                                            pal.success,
                                                        );
                                                        if info.installer_url.is_some()
                                                            && ui
                                                                .button(t!("action-update-now"))
                                                                .primary()
                                                                .small()
                                                                .clicked()
                                                        {
                                                            app.trigger_install_update(info);
                                                        }
                                                    });
                                            } else if rtl {
                                                ui.text(t!("settings-up-to-date"))
                                                    .text_sm()
                                                    .text_color(pal.success)
                                                    .text_align(Align::End);
                                            } else {
                                                ui.text(t!("settings-up-to-date"))
                                                    .text_sm()
                                                    .text_color(pal.success);
                                            }
                                        }

                                        if snap.elevated {
                                            if rtl {
                                                ui.text(t!("settings-elevation-ok"))
                                                    .text_sm()
                                                    .muted()
                                                    .text_align(Align::End);
                                            } else {
                                                ui.text(t!("settings-elevation-ok"))
                                                    .text_sm()
                                                    .muted();
                                            }
                                        } else if rtl {
                                            ui.text(t!("settings-elevation-warn"))
                                                .text_sm()
                                                .text_color(pal.warning)
                                                .text_align(Align::End);
                                        } else {
                                            ui.text(t!("settings-elevation-warn"))
                                                .text_sm()
                                                .text_color(pal.warning);
                                        }
                                    });
                                }
                            });
                    });
                };

                if rtl {
                    draw_panel(ui, app);
                    draw_sidebar(ui);
                } else {
                    draw_sidebar(ui);
                    draw_panel(ui, app);
                }

                if let Some(c) = next_cat {
                    app.settings_category = c;
                }
                            });
                    });
            });
    });

    if open_expert_dialog {
        ui.open_dialog("expert-settings");
    }

    // Expert Core & Dataset Options Modal Dialog
    ui.dialog("expert-settings")
        .title(t!("settings-expert-title"))
        .children(|ui| {
            if let Some(d) = &mut app.settings_draft {
                ui.column().w(460).gap(12).items_stretch().children(|ui| {
                    setting_row(ui, t!("settings-mtu").to_string(), None, |ui| {
                        ui.number_input(&mut d.mtu, 1280..=9000);
                    });
                    let levels = [
                        ("error".to_string(), "error".to_string()),
                        ("warn".to_string(), "warn".to_string()),
                        ("info".to_string(), "info".to_string()),
                        ("debug".to_string(), "debug".to_string()),
                    ];
                    setting_row(ui, t!("settings-log-level").to_string(), None, |ui| {
                        ui.select(&mut d.log_level, &levels);
                    });
                    rtl_field(ui, t!("settings-geoip-url"), |ui| {
                        ui.text_input(&mut d.geoip_url).w_fill();
                    });
                    rtl_field(ui, t!("settings-geosite-url"), |ui| {
                        ui.text_input(&mut d.geosite_url).w_fill();
                    });
                    rtl_dialog_actions(ui, |ui| {
                        if ui.button(t!("action-close")).outline().clicked() {
                            ui.close_dialog("expert-settings");
                        }
                        if ui.button(t!("action-save")).primary().clicked() {
                            save_draft_now = true;
                            ui.close_dialog("expert-settings");
                        }
                    });
                });
            }
        });

    // Backup Export Password Modal
    let mut do_export = false;
    ui.dialog("backup-export-pw")
        .title(t!("settings-backup-pw-title-export"))
        .children(|ui| {
            ui.column().w(400).gap(12).items_stretch().children(|ui| {
                rtl_field(ui, t!("settings-backup-pw-label"), |ui| {
                    ui.text_input(&mut app.backup_pw).password().w_fill();
                });
                rtl_field(ui, t!("settings-backup-pw-confirm"), |ui| {
                    ui.text_input(&mut app.backup_pw_confirm).password().w_fill();
                });
                let mismatch =
                    !app.backup_pw_confirm.is_empty() && app.backup_pw != app.backup_pw_confirm;
                if mismatch {
                    ui.text(t!("settings-backup-pw-mismatch"))
                        .text_sm()
                        .text_color(pal.danger);
                }
                let valid =
                    app.backup_pw.chars().count() >= 6 && app.backup_pw == app.backup_pw_confirm;
                rtl_dialog_actions(ui, |ui| {
                    if ui.button(t!("action-cancel")).outline().clicked() {
                        app.backup_pw.zeroize();
                        app.backup_pw_confirm.zeroize();
                        app.backup_export_path = None;
                        ui.close_dialog("backup-export-pw");
                    }
                    if ui
                        .button(t!("action-export"))
                        .primary()
                        .disabled(!valid)
                        .clicked()
                    {
                        do_export = true;
                    }
                });
            });
        });

    if ui.dialog_dismissed("backup-export-pw") {
        app.backup_pw.zeroize();
        app.backup_pw_confirm.zeroize();
        app.backup_export_path = None;
    }

    if do_export {
        if let Some(path) = app.backup_export_path.take() {
            let pw = std::mem::take(&mut app.backup_pw);
            app.backup_pw_confirm.zeroize();
            ui.close_dialog("backup-export-pw");
            app.trigger_export_backup(path, pw);
        }
    }

    // Backup Restore Password Modal
    let mut do_restore = false;
    ui.dialog("backup-restore-pw")
        .title(t!("settings-backup-pw-title-restore"))
        .children(|ui| {
            ui.column().w(400).gap(12).items_stretch().children(|ui| {
                rtl_field(ui, t!("settings-backup-pw-label"), |ui| {
                    ui.text_input(&mut app.backup_pw).password().w_fill();
                });
                rtl_dialog_actions(ui, |ui| {
                    if ui.button(t!("action-cancel")).outline().clicked() {
                        app.backup_pw.zeroize();
                        app.backup_restore_path = None;
                        ui.close_dialog("backup-restore-pw");
                    }
                    if ui
                        .button(t!("action-import"))
                        .primary()
                        .disabled(app.backup_pw.chars().count() < 6)
                        .clicked()
                    {
                        do_restore = true;
                    }
                });
            });
        });

    if ui.dialog_dismissed("backup-restore-pw") {
        app.backup_pw.zeroize();
        app.backup_restore_path = None;
    }

    if do_restore {
        if let Some(path) = app.backup_restore_path.take() {
            let pw = std::mem::take(&mut app.backup_pw);
            ui.close_dialog("backup-restore-pw");
            app.trigger_restore_backup(path, pw);
        }
    }

    if let Some(path) = check_core_path {
        app.trigger_check_singbox(Some(path));
    }

    if discard_draft_now {
        app.settings_draft = Some(snap.persisted.settings.clone());
    }

    if save_draft_now {
        if let Some(draft) = app.settings_draft.clone() {
            app.update_settings(|s| {
                s.direct_dns = draft.direct_dns;
                s.proxy_dns = draft.proxy_dns;
                s.singbox_path = draft.singbox_path;
                s.proxy_port = draft.proxy_port;
                s.mtu = draft.mtu;
                s.geoip_url = draft.geoip_url;
                s.geosite_url = draft.geosite_url;
                s.log_level = draft.log_level;
                s.failover_threshold = draft.failover_threshold;
            });
            ui.toast(t!("action-saved"));
        }
    }
}
