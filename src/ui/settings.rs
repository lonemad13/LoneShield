//! LoneShield v3.0 Calm 4-Tab Settings Page:
//! Zero cramped 6-card grid and zero empty voids — 4 clean horizontal tabs (General, Protection,
//! Network & Core, Backup & Updates), each presenting exactly 2 balanced, symmetrical side-by-side
//! cards with generous breathing room and hairline dividers.

use crate::service::AppSnapshot;
use crate::state::backup::BACKUP_EXT;
use crate::state::{
    DnsProtocol, Language, RefreshInterval, RoutingMode, TunnelMode, AUTO_DNS, DEFAULT_GEOIP_URL,
    DEFAULT_GEOSITE_URL, DEFAULT_PING_URL,
};
use crate::ui::components::{
    card_fill, card_header, hairline, page_banner, pill, reconnect_banner, rtl_dialog_actions,
    rtl_field, setting_row, static_page, tab_bar,
};
use crate::ui::locale::{is_rtl, rtl_right_align};
use crate::ui::{theme, HotkeyState, LoneShieldApp, SettingsTab};
use cpui::{t, FileDialog, IconName, Ui};
use zeroize::Zeroize;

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

    let draft_dirty = app.settings_draft.as_ref().is_some_and(|d| {
        let s = &snap.persisted.settings;
        d.direct_dns != s.direct_dns
            || d.proxy_dns != s.proxy_dns
            || d.singbox_path != s.singbox_path
            || d.proxy_port != s.proxy_port
            || d.mtu != s.mtu
            || d.ping_test_url != s.ping_test_url
            || d.geoip_url != s.geoip_url
            || d.geosite_url != s.geosite_url
            || d.log_level != s.log_level
            || d.failover_threshold != s.failover_threshold
    });

    static_page(ui, |ui| {
        page_banner(
            ui,
            t!("settings-title").to_string(),
            t!("settings-subtitle").to_string(),
            |ui| {
                if draft_dirty {
                    if rtl {
                        if ui.button(t!("action-save")).primary().small().clicked() {
                            save_draft_now = true;
                        }
                        if ui.button(t!("action-discard")).outline().small().clicked() {
                            discard_draft_now = true;
                        }
                        pill(ui, t!("settings-unsaved").to_string(), pal.warning);
                    } else {
                        pill(ui, t!("settings-unsaved").to_string(), pal.warning);
                        if ui.button(t!("action-discard")).outline().small().clicked() {
                            discard_draft_now = true;
                        }
                        if ui.button(t!("action-save")).primary().small().clicked() {
                            save_draft_now = true;
                        }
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

        let tabs = [
            (
                SettingsTab::General,
                IconName::Palette,
                t!("settings-tab-general").to_string(),
                None,
            ),
            (
                SettingsTab::Protection,
                IconName::Shield,
                t!("settings-tab-protection").to_string(),
                None,
            ),
            (
                SettingsTab::Network,
                IconName::Globe,
                t!("settings-tab-network").to_string(),
                None,
            ),
            (
                SettingsTab::Backup,
                IconName::Download,
                t!("settings-tab-backup").to_string(),
                None,
            ),
        ];
        tab_bar(ui, &mut app.settings_tab, &tabs);

        // Balanced 2-Column Symmetrical Settings Stage
        ui.row()
            .fill()
            .gap(14)
            .items_stretch()
            .children(|ui| match app.settings_tab {
                SettingsTab::General => {
                    let draw_interface = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            card_header(
                                ui,
                                t!("settings-section-interface").to_string(),
                                None,
                                |_| {},
                            );
                            hairline(ui);

                            let mut dark = snap.persisted.settings.dark_mode;
                            setting_row(ui, t!("settings-theme").to_string(), None, |ui| {
                                if ui.segmented(&mut dark).small().children(|g| {
                                    if rtl {
                                        g.item(false, t!("theme-light"));
                                        g.item(true, t!("theme-dark"));
                                    } else {
                                        g.item(true, t!("theme-dark"));
                                        g.item(false, t!("theme-light"));
                                    }
                                }) {
                                    app.request_dark_mode(dark);
                                }
                            });
                            hairline(ui);

                            let mut lang = snap.persisted.settings.language;
                            let lang_opts = [
                                (Language::En, "English".to_string()),
                                (Language::Fa, "فارسی".to_string()),
                            ];
                            setting_row(ui, t!("settings-language").to_string(), None, |ui| {
                                if ui.select(&mut lang, &lang_opts).changed() {
                                    app.request_language(lang);
                                }
                            });
                            hairline(ui);

                            let mut autostart = snap.persisted.settings.autostart;
                            setting_row(ui, t!("settings-autostart").to_string(), None, |ui| {
                                let sw = ui.switch(&mut autostart, "").disabled(!snap.can_autostart);
                                let resp = if !snap.can_autostart {
                                    sw.tooltip(t!("settings-admin-required"))
                                } else {
                                    sw
                                };
                                if resp.changed() {
                                    app.update_settings(|s| s.autostart = autostart);
                                }
                            });
                            hairline(ui);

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
                            hairline(ui);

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
                                        app.update_settings(|s| s.global_hotkey_enabled = hotkey);
                                    }
                                },
                            );
                        });
                    };

                    let draw_defaults = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            card_header(
                                ui,
                                t!("settings-section-startup").to_string(),
                                None,
                                |_| {},
                            );
                            hairline(ui);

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
                            hairline(ui);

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
                            hairline(ui);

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
                            hairline(ui);

                            let mut auto_startup_sub =
                                snap.persisted.settings.auto_refresh_on_startup;
                            setting_row(
                                ui,
                                t!("settings-startup-sub-ping").to_string(),
                                None,
                                |ui| {
                                    if ui.switch(&mut auto_startup_sub, "").changed() {
                                        app.update_settings(|s| {
                                            s.auto_refresh_on_startup = auto_startup_sub
                                        });
                                    }
                                },
                            );
                            hairline(ui);

                            let mut auto_conn = snap.persisted.settings.auto_connect_on_startup;
                            setting_row(
                                ui,
                                t!("settings-auto-connect-startup").to_string(),
                                None,
                                |ui| {
                                    if ui.switch(&mut auto_conn, "").changed() {
                                        app.update_settings(|s| {
                                            s.auto_connect_on_startup = auto_conn
                                        });
                                    }
                                },
                            );
                            hairline(ui);

                            let mut auto_ds = snap.persisted.settings.auto_update_datasets;
                            setting_row(
                                ui,
                                t!("settings-auto-datasets").to_string(),
                                None,
                                |ui| {
                                    if ui.switch(&mut auto_ds, "").changed() {
                                        app.update_settings(|s| s.auto_update_datasets = auto_ds);
                                    }
                                },
                            );
                        });
                    };

                    if rtl {
                        draw_defaults(ui, app);
                        draw_interface(ui, app);
                    } else {
                        draw_interface(ui, app);
                        draw_defaults(ui, app);
                    }
                }

                SettingsTab::Protection => {
                    let draw_security = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            card_header(
                                ui,
                                t!("settings-section-security").to_string(),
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
                            hairline(ui);

                            let mut ks = snap.persisted.settings.kill_switch;
                            setting_row(ui, t!("settings-kill-switch").to_string(), None, |ui| {
                                let sw = ui.switch(&mut ks, "").disabled(!snap.can_kill_switch);
                                let resp = if !snap.can_kill_switch {
                                    sw.tooltip(t!("settings-admin-required"))
                                } else {
                                    sw
                                };
                                if resp.changed() {
                                    app.update_settings(|s| s.kill_switch = ks);
                                }
                            });
                            hairline(ui);

                            let mut ipv6 = snap.persisted.settings.block_ipv6_leaks;
                            setting_row(ui, t!("settings-block-ipv6").to_string(), None, |ui| {
                                if ui.switch(&mut ipv6, "").disabled(running).changed() {
                                    app.update_settings(|s| s.block_ipv6_leaks = ipv6);
                                }
                            });
                            hairline(ui);

                            let mut sys_proxy = snap.persisted.settings.system_proxy;
                            setting_row(
                                ui,
                                t!("settings-system-proxy").to_string(),
                                None,
                                |ui| {
                                    if ui.switch(&mut sys_proxy, "").disabled(running).changed() {
                                        app.update_settings(|s| s.system_proxy = sys_proxy);
                                    }
                                },
                            );
                        });
                    };

                    let draw_resilience = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            card_header(
                                ui,
                                t!("settings-section-resilience").to_string(),
                                None,
                                |_| {},
                            );
                            hairline(ui);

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
                            hairline(ui);

                            if let Some(d) = &mut app.settings_draft {
                                let fo_enabled = snap.persisted.settings.auto_failover;
                                setting_row(
                                    ui,
                                    t!("settings-failover-threshold").to_string(),
                                    None,
                                    |ui| {
                                        ui.number_input(&mut d.failover_threshold, 1..=20)
                                            .disabled(!fo_enabled);
                                    },
                                );
                                hairline(ui);
                            }

                            let mut auto_net =
                                snap.persisted.settings.auto_reconnect_on_network_change;
                            setting_row(
                                ui,
                                t!("settings-auto-reconnect-net").to_string(),
                                None,
                                |ui| {
                                    if ui.switch(&mut auto_net, "").changed() {
                                        app.update_settings(|s| {
                                            s.auto_reconnect_on_network_change = auto_net
                                        });
                                    }
                                },
                            );
                            hairline(ui);

                            let mut frag = snap.persisted.settings.tls_fragment_default;
                            setting_row(ui, t!("settings-tls-fragment").to_string(), None, |ui| {
                                if ui.switch(&mut frag, "").disabled(running).changed() {
                                    app.update_settings(|s| s.tls_fragment_default = frag);
                                }
                            });
                        });
                    };

                    if rtl {
                        draw_resilience(ui, app);
                        draw_security(ui, app);
                    } else {
                        draw_security(ui, app);
                        draw_resilience(ui, app);
                    }
                }

                SettingsTab::Network => {
                    let draw_dns = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            card_header(ui, t!("settings-section-dns").to_string(), None, |_| {});
                            hairline(ui);

                            ui.scroll().fill().children(|ui| {
                                ui.column()
                                    .w_fill()
                                    .gap(11)
                                    .items_stretch()
                                    .children(|ui| {
                                        if let Some(d) = &mut app.settings_draft {
                                            rtl_field(ui, t!("settings-direct-dns"), |ui| {
                                                ui.text_input(&mut d.direct_dns).mono().w_fill();
                                            });
                                            rtl_field(ui, t!("settings-proxy-dns"), |ui| {
                                                ui.text_input(&mut d.proxy_dns).mono().w_fill();
                                            });
                                        }
                                        hairline(ui);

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
                                        hairline(ui);

                                        let mut priv_dns = snap.persisted.settings.dns_private;
                                        setting_row(
                                            ui,
                                            t!("settings-dns-private").to_string(),
                                            Some(t!("settings-dns-private-desc").to_string()),
                                            |ui| {
                                                if ui
                                                    .switch(&mut priv_dns, "")
                                                    .disabled(running)
                                                    .changed()
                                                {
                                                    app.update_settings(|s| {
                                                        s.dns_private = priv_dns
                                                    });
                                                }
                                            },
                                        );
                                        hairline(ui);

                                        if let Some(d) = &mut app.settings_draft {
                                            rtl_field(ui, t!("settings-ping-url"), |ui| {
                                                ui.text_input(&mut d.ping_test_url).mono().w_fill();
                                            });
                                        }
                                    });
                            });
                        });
                    };

                    let mut draw_core = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            let mut reset_net_defaults = false;
                            card_header(
                                ui,
                                t!("settings-section-core").to_string(),
                                None,
                                |ui| {
                                    if ui
                                        .button(t!("action-reset-defaults"))
                                        .icon(IconName::RotateCcw)
                                        .ghost()
                                        .small()
                                        .clicked()
                                    {
                                        reset_net_defaults = true;
                                    }
                                },
                            );
                            hairline(ui);

                            if reset_net_defaults {
                                if let Some(d) = &mut app.settings_draft {
                                    d.direct_dns = AUTO_DNS.to_string();
                                    d.proxy_dns = "1.1.1.1".to_string();
                                    d.ping_test_url = DEFAULT_PING_URL.to_string();
                                    d.geoip_url = DEFAULT_GEOIP_URL.to_string();
                                    d.geosite_url = DEFAULT_GEOSITE_URL.to_string();
                                    d.singbox_path.clear();
                                    d.proxy_port = 10808;
                                    d.mtu = 9000;
                                    d.log_level = "info".to_string();
                                    d.failover_threshold = 3;
                                }
                            }

                            let checking_core = app.is_busy("check-core");
                            let sb_ver = app.singbox_version_text.clone();
                            ui.scroll().fill().children(|ui| {
                                ui.column()
                                    .w_fill()
                                    .gap(11)
                                    .items_stretch()
                                    .children(|ui| {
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
                                                                    .mono()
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
                                                                    .mono()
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
                                                let vt = ui
                                                    .text(ver)
                                                    .text_sm()
                                                    .text_color(pal.success)
                                                    .truncate();
                                                if rtl {
                                                    vt.text_align(rtl_right_align(ver));
                                                }
                                            }

                                            setting_row(
                                                ui,
                                                t!("settings-proxy-port").to_string(),
                                                None,
                                                |ui| {
                                                    ui.number_input(&mut d.proxy_port, 1024..=65535);
                                                },
                                            );
                                            hairline(ui);
                                            setting_row(
                                                ui,
                                                t!("settings-mtu").to_string(),
                                                None,
                                                |ui| {
                                                    ui.number_input(&mut d.mtu, 1280..=9000);
                                                },
                                            );
                                            hairline(ui);

                                            let levels = [
                                                ("error".to_string(), "error".to_string()),
                                                ("warn".to_string(), "warn".to_string()),
                                                ("info".to_string(), "info".to_string()),
                                                ("debug".to_string(), "debug".to_string()),
                                            ];
                                            setting_row(
                                                ui,
                                                t!("settings-log-level").to_string(),
                                                None,
                                                |ui| {
                                                    ui.select(&mut d.log_level, &levels);
                                                },
                                            );
                                            hairline(ui);
                                            rtl_field(ui, t!("settings-geoip-url"), |ui| {
                                                ui.text_input(&mut d.geoip_url).mono().w_fill();
                                            });
                                            rtl_field(ui, t!("settings-geosite-url"), |ui| {
                                                ui.text_input(&mut d.geosite_url).mono().w_fill();
                                            });
                                        }
                                    });
                            });
                        });
                    };

                    if rtl {
                        draw_core(ui, app);
                        draw_dns(ui, app);
                    } else {
                        draw_dns(ui, app);
                        draw_core(ui, app);
                    }
                }

                SettingsTab::Backup => {
                    let draw_backup = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
                            card_header(
                                ui,
                                t!("settings-section-backup").to_string(),
                                None,
                                |_| {},
                            );
                            hairline(ui);

                            let bdesc = t!("settings-backup-desc").to_string();
                            if rtl {
                                ui.text(&bdesc)
                                    .text_sm()
                                    .muted()
                                    .text_align(rtl_right_align(&bdesc));
                            } else {
                                ui.text(&bdesc).text_sm().muted();
                            }

                            ui.row().w_fill().gap(10).items_center().children(|ui| {
                                let draw_exp = |ui: &mut Ui<'_>| {
                                    if ui
                                        .button(t!("settings-backup-export"))
                                        .icon(IconName::Download)
                                        .primary()
                                        .w_fill()
                                        .loading(app.is_busy("backup-export"))
                                        .clicked()
                                    {
                                        let dialog = FileDialog::save_file()
                                            .file_name("loneshield-backup.lsbackup")
                                            .filter("LoneShield Backup", &[BACKUP_EXT]);
                                        ui.show_file_dialog("backup-export-file", dialog);
                                    }
                                };
                                let draw_res = |ui: &mut Ui<'_>| {
                                    if ui
                                        .button(t!("settings-backup-restore"))
                                        .icon(IconName::Upload)
                                        .outline()
                                        .w_fill()
                                        .loading(app.is_busy("backup-restore"))
                                        .clicked()
                                    {
                                        let dialog = FileDialog::open_file()
                                            .filter("LoneShield Backup", &[BACKUP_EXT]);
                                        ui.show_file_dialog("backup-restore-file", dialog);
                                    }
                                };
                                if rtl {
                                    draw_res(ui);
                                    draw_exp(ui);
                                } else {
                                    draw_exp(ui);
                                    draw_res(ui);
                                }
                            });
                        });
                    };

                    let draw_updates = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                        card_fill(ui, |ui| {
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
                            hairline(ui);

                            let mut auto_upd = snap.persisted.settings.auto_update;
                            setting_row(
                                ui,
                                t!("settings-auto-update").to_string(),
                                None,
                                |ui| {
                                    if ui.switch(&mut auto_upd, "").changed() {
                                        app.update_settings(|s| s.auto_update = auto_upd);
                                    }
                                },
                            );

                            if let Some(info) = app.update_info.clone() {
                                hairline(ui);
                                if info.update_available {
                                    ui.row()
                                        .w_fill()
                                        .items_center()
                                        .justify_between()
                                        .gap(8)
                                        .children(|ui| {
                                            let mut trigger_upd = false;
                                            let draw_pill = |ui: &mut Ui<'_>| {
                                                pill(
                                                    ui,
                                                    t!(
                                                        "settings-update-available",
                                                        version = info.latest.as_str()
                                                    )
                                                    .to_string(),
                                                    pal.success,
                                                );
                                            };
                                            let mut draw_btn = |ui: &mut Ui<'_>| {
                                                if info.installer_url.is_some()
                                                    && ui
                                                        .button(t!("action-update-now"))
                                                        .primary()
                                                        .small()
                                                        .clicked()
                                                {
                                                    trigger_upd = true;
                                                }
                                            };
                                            if rtl {
                                                draw_btn(ui);
                                                draw_pill(ui);
                                            } else {
                                                draw_pill(ui);
                                                draw_btn(ui);
                                            }
                                            if trigger_upd {
                                                app.trigger_install_update(info);
                                            }
                                        });
                                } else {
                                    let up_str = t!("settings-up-to-date").to_string();
                                    let up_txt = ui
                                        .text(&up_str)
                                        .text_sm()
                                        .text_color(pal.success);
                                    if rtl {
                                        up_txt.text_align(rtl_right_align(&up_str));
                                    }
                                }
                            }

                            hairline(ui);
                            if snap.can_use_tun {
                                let elev = t!("settings-elevation-ok").to_string();
                                let txt = ui.text(&elev).text_sm().muted();
                                if rtl {
                                    txt.text_align(rtl_right_align(&elev));
                                }
                            } else {
                                let elev = t!("settings-elevation-warn").to_string();
                                let txt = ui
                                    .text(&elev)
                                    .text_sm()
                                    .text_color(pal.warning);
                                if rtl {
                                    txt.text_align(rtl_right_align(&elev));
                                }
                            }
                        });
                    };

                    if rtl {
                        draw_updates(ui, app);
                        draw_backup(ui, app);
                    } else {
                        draw_backup(ui, app);
                        draw_updates(ui, app);
                    }
                }
            });
    });

    // Backup Export Password Modal
    let mut do_export = false;
    ui.dialog("backup-export-pw")
        .title(t!("settings-backup-pw-title-export"))
        .children(|ui| {
            ui.column().w(400).gap(12).items_stretch().children(|ui| {
                let mut pw_submitted = false;
                rtl_field(ui, t!("settings-backup-pw-label"), |ui| {
                    if ui.text_input(&mut app.backup_pw).password().w_fill().submitted() {
                        pw_submitted = true;
                    }
                });
                rtl_field(ui, t!("settings-backup-pw-confirm"), |ui| {
                    if ui
                        .text_input(&mut app.backup_pw_confirm)
                        .password()
                        .w_fill()
                        .submitted()
                    {
                        pw_submitted = true;
                    }
                });
                let mismatch =
                    !app.backup_pw_confirm.is_empty() && app.backup_pw != app.backup_pw_confirm;
                if mismatch {
                    let mm = t!("settings-backup-pw-mismatch").to_string();
                    let t = ui.text(&mm).text_sm().text_color(pal.danger);
                    if rtl {
                        t.text_align(rtl_right_align(&mm));
                    }
                }
                let valid =
                    app.backup_pw.chars().count() >= 6 && app.backup_pw == app.backup_pw_confirm;
                if pw_submitted && valid {
                    do_export = true;
                }
                rtl_dialog_actions(ui, |ui| {
                    let mut draw_cancel = |ui: &mut Ui<'_>| {
                        if ui.button(t!("action-cancel")).outline().clicked() {
                            app.backup_pw.zeroize();
                            app.backup_pw_confirm.zeroize();
                            app.backup_export_path = None;
                            ui.close_dialog("backup-export-pw");
                        }
                    };
                    let mut draw_confirm = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("action-export"))
                            .primary()
                            .disabled(!valid)
                            .clicked()
                        {
                            do_export = true;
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
                let mut pw_submitted = false;
                rtl_field(ui, t!("settings-backup-pw-label"), |ui| {
                    if ui.text_input(&mut app.backup_pw).password().w_fill().submitted() {
                        pw_submitted = true;
                    }
                });
                let valid = app.backup_pw.chars().count() >= 6;
                if pw_submitted && valid {
                    do_restore = true;
                }
                rtl_dialog_actions(ui, |ui| {
                    let mut draw_cancel = |ui: &mut Ui<'_>| {
                        if ui.button(t!("action-cancel")).outline().clicked() {
                            app.backup_pw.zeroize();
                            app.backup_restore_path = None;
                            ui.close_dialog("backup-restore-pw");
                        }
                    };
                    let mut draw_confirm = |ui: &mut Ui<'_>| {
                        if ui
                            .button(t!("action-import"))
                            .primary()
                            .disabled(!valid)
                            .clicked()
                        {
                            do_restore = true;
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
            if let Err(err) = validate_network_draft(&draft) {
                ui.toast(err);
            } else if app.update_settings(|s| {
                s.direct_dns = draft.direct_dns;
                s.proxy_dns = draft.proxy_dns;
                s.singbox_path = draft.singbox_path;
                s.proxy_port = draft.proxy_port;
                s.mtu = draft.mtu;
                s.ping_test_url = draft.ping_test_url;
                s.geoip_url = draft.geoip_url;
                s.geosite_url = draft.geosite_url;
                s.log_level = draft.log_level;
                s.failover_threshold = draft.failover_threshold;
            }) {
                app.settings_draft = None;
                ui.toast(t!("action-saved"));
            }
        }
    }
}

fn validate_network_draft(d: &crate::state::AppSettings) -> Result<(), String> {
    let ping = d.ping_test_url.trim();
    if !ping.is_empty() && !(ping.starts_with("https://") || ping.starts_with("http://")) {
        return Err("Ping test URL must start with http:// or https://".into());
    }
    let geoip = d.geoip_url.trim();
    if !geoip.is_empty() && !geoip.starts_with("https://") {
        return Err("GeoIP URL must use https://".into());
    }
    let geosite = d.geosite_url.trim();
    if !geosite.is_empty() && !geosite.starts_with("https://") {
        return Err("GeoSite URL must use https://".into());
    }
    // Must stay strictly aligned with singbox.rs direct DNS compiler ("auto" or plain IP address).
    let ddns = d.direct_dns.trim();
    if !ddns.is_empty()
        && !ddns.eq_ignore_ascii_case("auto")
        && ddns.parse::<std::net::IpAddr>().is_err()
    {
        return Err("Direct DNS must be \"auto\" or a valid IP address (e.g. 178.22.122.100)".into());
    }
    let pdns = d.proxy_dns.trim();
    if !pdns.is_empty() && pdns.chars().any(char::is_whitespace) {
        return Err("Proxy DNS cannot contain spaces".into());
    }
    Ok(())
}
