//! LoneShield v2.0 Settings Bento Page:
//! Two-column organized preferences, Dark/Light theme selector, IPv6 leak blocking,
//! global hotkey, Smart DNS, collapsible Expert fields, Encrypted Backup (.lsbackup), & Updates.

use crate::service::AppSnapshot;
use crate::state::backup::BACKUP_EXT;
use crate::state::{DnsProtocol, Language, RefreshInterval, RoutingMode, TunnelMode};
use crate::ui::components::{card, card_header, page_banner, page_container, pill, setting_row};
use crate::ui::{theme, LoneShieldApp};
use cpui::{t, FileDialog, IconName, Ui};

pub fn render_settings(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let running = snap.tunnel.state.is_active();

    if app.settings_draft.is_none() {
        app.settings_draft = Some(snap.persisted.settings.clone());
    }

    // Handle native FileDialog results for encrypted backup export & restore
    if let Some([path]) = ui.file_dialog_result("backup-export-file") {
        let mut target = path.clone();
        if target.extension().is_none() {
            target.set_extension(BACKUP_EXT);
        }
        app.backup_export_path = Some(target);
        app.backup_pw.clear();
        app.backup_pw_confirm.clear();
        ui.open_dialog("backup-export-pw");
    }
    if let Some([path]) = ui.file_dialog_result("backup-restore-file") {
        app.backup_restore_path = Some(path.clone());
        app.backup_pw.clear();
        ui.open_dialog("backup-restore-pw");
    }

    let mut save_draft_now = false;
    let mut discard_draft_now = false;
    let mut check_core_path: Option<String> = None;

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

    page_container(ui, |ui| {
        page_banner(
            ui,
            t!("settings-title").to_string(),
            t!("settings-subtitle").to_string(),
            |ui| {
                if draft_dirty {
                    if ui.button(t!("action-discard")).outline().small().clicked() {
                        discard_draft_now = true;
                    }
                    if ui.button(t!("action-save")).primary().small().clicked() {
                        save_draft_now = true;
                    }
                }
            },
        );

        if draft_dirty {
            card(ui, |ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .gap(12)
                    .children(|ui| {
                        ui.text(t!("settings-unsaved"))
                            .font_medium()
                            .text_color(pal.warning);
                        ui.row().gap(8).children(|ui| {
                            if ui.button(t!("action-discard")).outline().small().clicked() {
                                discard_draft_now = true;
                            }
                            if ui.button(t!("action-save")).primary().small().clicked() {
                                save_draft_now = true;
                            }
                        });
                    });
            });
        }

        // Row 1: Two-Column Bento (Appearance & Defaults | Protection & Startup)
        ui.grid(460).gap(16).children(|ui| {
            // 1. Appearance, Language & Modes
            card(ui, |ui| {
                card_header(ui, t!("settings-section-interface").to_string(), None, |_| {});

                let mut dark = snap.persisted.settings.dark_mode;
                setting_row(ui, t!("settings-theme").to_string(), None, |ui| {
                    if ui.segmented(&mut dark).children(|g| {
                        g.item(true, t!("theme-dark"));
                        g.item(false, t!("theme-light"));
                    }) {
                        app.set_dark_mode(ui, dark);
                    }
                });

                let mut lang = snap.persisted.settings.language;
                let lang_opts = [
                    (Language::En, "English".to_string()),
                    (Language::Fa, "فارسی".to_string()),
                ];
                setting_row(ui, t!("settings-language").to_string(), None, |ui| {
                    if ui.select(&mut lang, &lang_opts).changed() {
                        app.set_language(ui, lang);
                    }
                });

                let mut tmode = snap.persisted.settings.tunnel_mode;
                let tmode_opts = [
                    (TunnelMode::Vpn, t!("mode-vpn").to_string()),
                    (TunnelMode::Gaming, t!("mode-gaming").to_string()),
                    (TunnelMode::Proxy, t!("mode-proxy").to_string()),
                ];
                setting_row(ui, t!("settings-tunnel-mode").to_string(), None, |ui| {
                    if ui.select(&mut tmode, &tmode_opts).disabled(running).changed() {
                        app.update_settings(|s| s.tunnel_mode = tmode);
                    }
                });

                let mut rmode = snap.persisted.settings.routing_mode;
                let rmode_opts = [
                    (RoutingMode::Smart, t!("routing-smart").to_string()),
                    (RoutingMode::Global, t!("routing-global").to_string()),
                ];
                setting_row(ui, t!("settings-routing-mode").to_string(), None, |ui| {
                    if ui.select(&mut rmode, &rmode_opts).disabled(running).changed() {
                        app.update_settings(|s| s.routing_mode = rmode);
                    }
                });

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
                setting_row(ui, t!("settings-sub-interval").to_string(), None, |ui| {
                    if ui.select(&mut cadence, &cadence_opts).changed() {
                        app.update_settings(|s| s.subscription_refresh = cadence);
                    }
                });

                let mut auto_ds = snap.persisted.settings.auto_update_datasets;
                setting_row(ui, t!("settings-auto-datasets").to_string(), None, |ui| {
                    if ui.switch(&mut auto_ds, "").changed() {
                        app.update_settings(|s| s.auto_update_datasets = auto_ds);
                    }
                });
            });

            // 2. Protection & Startup
            card(ui, |ui| {
                card_header(ui, t!("settings-section-protection").to_string(), None, |_| {});

                let mut autostart = snap.persisted.settings.autostart;
                setting_row(ui, t!("settings-autostart").to_string(), None, |ui| {
                    if ui.switch(&mut autostart, "").changed() {
                        app.update_settings(|s| s.autostart = autostart);
                    }
                });

                let mut tray = snap.persisted.settings.minimize_to_tray;
                setting_row(ui, t!("settings-minimize-tray").to_string(), None, |ui| {
                    if ui.switch(&mut tray, "").changed() {
                        app.update_settings(|s| s.minimize_to_tray = tray);
                    }
                });

                let mut hotkey = snap.persisted.settings.global_hotkey_enabled;
                setting_row(ui, t!("settings-global-hotkey").to_string(), None, |ui| {
                    if ui.switch(&mut hotkey, "").changed() {
                        app.update_settings(|s| s.global_hotkey_enabled = hotkey);
                    }
                });

                let mut sys_proxy = snap.persisted.settings.system_proxy;
                setting_row(ui, t!("settings-system-proxy").to_string(), None, |ui| {
                    if ui.switch(&mut sys_proxy, "").disabled(running).changed() {
                        app.update_settings(|s| s.system_proxy = sys_proxy);
                    }
                });

                let mut ipv6 = snap.persisted.settings.block_ipv6_leaks;
                setting_row(ui, t!("settings-block-ipv6").to_string(), None, |ui| {
                    if ui.switch(&mut ipv6, "").disabled(running).changed() {
                        app.update_settings(|s| s.block_ipv6_leaks = ipv6);
                    }
                });

                let mut ks = snap.persisted.settings.kill_switch;
                setting_row(ui, t!("settings-kill-switch").to_string(), None, |ui| {
                    ui.row().items_center().gap(8).children(|ui| {
                        if ui.switch(&mut ks, "").disabled(!snap.elevated).changed() {
                            app.update_settings(|s| s.kill_switch = ks);
                        }
                        if snap.kill_switch_file_present
                            && ui
                                .button(t!("settings-unlock-network"))
                                .danger()
                                .small()
                                .clicked()
                        {
                            app.trigger_unlock_network();
                        }
                    });
                });

                let mut failover = snap.persisted.settings.auto_failover;
                setting_row(ui, t!("settings-auto-failover").to_string(), None, |ui| {
                    if ui.switch(&mut failover, "").changed() {
                        app.update_settings(|s| s.auto_failover = failover);
                    }
                });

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
                setting_row(ui, t!("settings-tls-fragment").to_string(), None, |ui| {
                    if ui.switch(&mut frag, "").disabled(running).changed() {
                        app.update_settings(|s| s.tls_fragment_default = frag);
                    }
                });
            });
        });

        // Row 2: Two-Column Bento (Smart DNS | Core & Collapsible Expert Options)
        ui.grid(460).gap(16).children(|ui| {
            // 3. Smart DNS
            card(ui, |ui| {
                card_header(ui, t!("settings-section-dns").to_string(), None, |_| {});
                if let Some(d) = &mut app.settings_draft {
                    ui.field(t!("settings-direct-dns")).children(|ui| {
                        ui.text_input(&mut d.direct_dns).w_fill();
                    });
                    ui.field(t!("settings-proxy-dns")).children(|ui| {
                        ui.text_input(&mut d.proxy_dns).w_fill();
                    });
                }
                let mut proto = snap.persisted.settings.proxy_dns_protocol;
                let proto_opts = [
                    (DnsProtocol::Tls, "DNS-over-TLS (DoT)".to_string()),
                    (DnsProtocol::Https, "DNS-over-HTTPS (DoH)".to_string()),
                    (DnsProtocol::Udp, "UDP".to_string()),
                ];
                setting_row(ui, t!("settings-proxy-dns-proto").to_string(), None, |ui| {
                    if ui.select(&mut proto, &proto_opts).disabled(running).changed() {
                        app.update_settings(|s| s.proxy_dns_protocol = proto);
                    }
                });

                let mut priv_dns = snap.persisted.settings.dns_private;
                setting_row(ui, t!("settings-dns-private").to_string(), None, |ui| {
                    if ui.switch(&mut priv_dns, "").disabled(running).changed() {
                        app.update_settings(|s| s.dns_private = priv_dns);
                    }
                });
            });

            // 4. sing-box Core & Collapsible Expert Options
            card(ui, |ui| {
                card_header(ui, t!("settings-section-core").to_string(), None, |_| {});
                let checking_core = app.is_busy("check-core");
                let sb_ver = app.singbox_version_text.clone();
                if let Some(d) = &mut app.settings_draft {
                    ui.row().w_fill().items_end().gap(8).children(|ui| {
                        ui.column().w_fill().children(|ui| {
                            ui.field(t!("settings-singbox-path")).children(|ui| {
                                ui.text_input(&mut d.singbox_path).w_fill();
                            });
                        });
                        if ui
                            .button(t!("settings-check-core"))
                            .outline()
                            .loading(checking_core)
                            .clicked()
                        {
                            check_core_path = Some(d.singbox_path.clone());
                        }
                    });
                    if let Some(ver) = &sb_ver {
                        ui.text(ver).text_sm().text_color(pal.success);
                    }
                    setting_row(ui, t!("settings-proxy-port").to_string(), None, |ui| {
                        ui.number_input(&mut d.proxy_port, 1024..=65535);
                    });
                }

                ui.collapsible(t!("settings-expert-toggle")).children(|ui| {
                    if let Some(d) = &mut app.settings_draft {
                        ui.column().w_fill().gap(10).pt(8).children(|ui| {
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
                            ui.field(t!("settings-geoip-url")).children(|ui| {
                                ui.text_input(&mut d.geoip_url).w_fill();
                            });
                            ui.field(t!("settings-geosite-url")).children(|ui| {
                                ui.text_input(&mut d.geosite_url).w_fill();
                            });
                        });
                    }
                });
            });
        });

        // Row 3: Two-Column Bento (Encrypted Backup & Restore | Updates & About)
        ui.grid(460).gap(16).children(|ui| {
            // 5. Encrypted Backup & Restore
            card(ui, |ui| {
                card_header(
                    ui,
                    t!("settings-section-backup").to_string(),
                    Some(t!("settings-backup-desc").to_string()),
                    |_| {},
                );
                ui.row().gap(10).items_center().children(|ui| {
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

            // 6. Updates & About
            card(ui, |ui| {
                card_header(
                    ui,
                    t!("settings-section-updates").to_string(),
                    Some(
                        t!("settings-version-label", version = env!("CARGO_PKG_VERSION"))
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
                setting_row(ui, t!("settings-auto-update").to_string(), None, |ui| {
                    if ui.switch(&mut auto_upd, "").changed() {
                        app.update_settings(|s| s.auto_update = auto_upd);
                    }
                });

                if let Some(info) = app.update_info.clone() {
                    if info.update_available {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(12)
                            .children(|ui| {
                                pill(
                                    ui,
                                    t!("settings-update-available", version = info.latest.as_str())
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
                    } else {
                        ui.text(t!("settings-up-to-date"))
                            .text_sm()
                            .text_color(pal.success);
                    }
                }

                if snap.elevated {
                    ui.text(t!("settings-elevation-ok")).text_sm().muted();
                } else {
                    ui.text(t!("settings-elevation-warn"))
                        .text_sm()
                        .text_color(pal.warning);
                }
            });
        });
    });

    // Backup Export Password Modal
    let mut do_export = false;
    ui.dialog("backup-export-pw")
        .title(t!("settings-backup-pw-title-export"))
        .children(|ui| {
            ui.column().w(400).gap(12).children(|ui| {
                ui.field(t!("settings-backup-pw-label")).children(|ui| {
                    ui.text_input(&mut app.backup_pw).password().w_fill();
                });
                ui.field(t!("settings-backup-pw-confirm")).children(|ui| {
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
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button(t!("action-cancel")).outline().clicked() {
                        app.backup_pw.clear();
                        app.backup_pw_confirm.clear();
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

    if do_export {
        if let Some(path) = app.backup_export_path.take() {
            let pw = std::mem::take(&mut app.backup_pw);
            app.backup_pw_confirm.clear();
            ui.close_dialog("backup-export-pw");
            app.trigger_export_backup(path, pw);
        }
    }

    // Backup Restore Password Modal
    let mut do_restore = false;
    ui.dialog("backup-restore-pw")
        .title(t!("settings-backup-pw-title-restore"))
        .children(|ui| {
            ui.column().w(400).gap(12).children(|ui| {
                ui.field(t!("settings-backup-pw-label")).children(|ui| {
                    ui.text_input(&mut app.backup_pw).password().w_fill();
                });
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button(t!("action-cancel")).outline().clicked() {
                        app.backup_pw.clear();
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
            ui.toast(t!("action-save"));
        }
    }
}
