//! LoneShield v3.0 LAN Sharing tab inside Network Tools:
//! Symmetrical 2-card workspace (Configuration | Live Endpoints & Scannable QR) with hairline
//! dividers and zero nested box-in-box border clutter.

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::generate_lan_password;
use crate::ui::components::{
    card_fill, card_header, hairline, pill, qr_code_canvas, reconnect_banner, rtl_dialog_actions,
    rtl_field, setting_row,
};
use crate::ui::locale::{is_rtl, rtl_right_align};
use crate::ui::{theme, LoneShieldApp};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use cpui::{t, Align, IconName, Ui};

pub fn render_sharing_body(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let s = &snap.persisted.settings;
    let connected = snap.tunnel.state == ConnectionState::Connected;

    if !app.lan_ip_fetched && !app.is_busy("lan-ip") {
        app.trigger_refresh_lan_ip();
    }
    if app.lan_draft.is_none() {
        app.lan_draft = Some((s.lan_port, s.lan_user.clone(), s.lan_password.clone()));
    } else if let Some((_, _, draft_pw)) = &mut app.lan_draft {
        // Sync auto-generated password if backend populated it while draft was blank.
        if draft_pw.trim().is_empty() && !s.lan_password.is_empty() {
            *draft_pw = s.lan_password.clone();
        }
    }

    let draft_dirty = app.lan_draft.as_ref().is_some_and(|(p, u, pw)| {
        *p != s.lan_port || u.trim() != s.lan_user.trim() || pw != &s.lan_password
    });

    let needs_reconnect = connected && s.lan_config_signature() != snap.tunnel.lan_config_signature;

    let mut save_draft = false;
    let mut regenerate_pw = false;
    let mut quick_enable = false;

    if needs_reconnect {
        let busy = app.is_tunnel_busy();
        reconnect_banner(ui, t!("sharing-reconnect-banner"), busy, || {
            app.trigger_connect();
        });
    }

    ui.row()
        .fill()
        .gap(14)
        .items_stretch()
        .children(|ui| {
            // Card 1: LAN Proxy Configuration
            let mut draw_card1 = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                card_fill(ui, |ui| {
                    card_header(
                        ui,
                        t!("sharing-title").to_string(),
                        Some(t!("sharing-subtitle").to_string()),
                        |ui| {
                            if s.lan_share && connected && snap.tunnel.lan_firewall_open {
                                pill(ui, t!("sharing-fw-open").to_string(), pal.route_direct);
                            }
                        },
                    );
                    hairline(ui);

                    ui.scroll().fill().children(|ui| {
                        ui.column()
                            .w_fill()
                            .gap(11)
                            .items_stretch()
                            .children(|ui| {
                                let mut enabled = s.lan_share;
                                setting_row(
                                    ui,
                                    t!("sharing-enable").to_string(),
                                    Some(t!("sharing-enable-desc").to_string()),
                                    |ui| {
                                        if ui.switch(&mut enabled, "").changed() {
                                            app.update_settings(|cfg| cfg.lan_share = enabled);
                                            let fresh_pw = app
                                                .ctrl
                                                .snapshot()
                                                .persisted
                                                .settings
                                                .lan_password
                                                .clone();
                                            if let Some((_, _, pw)) = &mut app.lan_draft {
                                                if pw.trim().is_empty() && !fresh_pw.is_empty() {
                                                    *pw = fresh_pw;
                                                }
                                            }
                                        }
                                    },
                                );

                                if s.lan_share {
                                    hairline(ui);

                                    let mut auth = s.lan_auth;
                                    setting_row(
                                        ui,
                                        t!("sharing-auth").to_string(),
                                        None,
                                        |ui| {
                                            if ui.switch(&mut auth, "").changed() {
                                                app.update_settings(|cfg| cfg.lan_auth = auth);
                                                let fresh_pw = app
                                                    .ctrl
                                                    .snapshot()
                                                    .persisted
                                                    .settings
                                                    .lan_password
                                                    .clone();
                                                if let Some((_, _, pw)) = &mut app.lan_draft {
                                                    if pw.trim().is_empty() && !fresh_pw.is_empty()
                                                    {
                                                        *pw = fresh_pw;
                                                    }
                                                }
                                            }
                                        },
                                    );

                                    if let Some((port, user, pass)) = &mut app.lan_draft {
                                        hairline(ui);
                                        setting_row(
                                            ui,
                                            t!("sharing-port").to_string(),
                                            None,
                                            |ui| {
                                                ui.number_input(port, 1024..=65535);
                                            },
                                        );

                                        if s.lan_auth {
                                            hairline(ui);
                                            rtl_field(ui, t!("sharing-user"), |ui| {
                                                ui.text_input(user).w_fill();
                                            });

                                            let pw_copy = pass.clone();
                                            ui.row().w_fill().items_end().gap(6).children(|ui| {
                                                let mut draw_field = |ui: &mut Ui<'_>| {
                                                    ui.column().w_fill().children(|ui| {
                                                        rtl_field(
                                                            ui,
                                                            t!("sharing-password"),
                                                            |ui| {
                                                                ui.text_input(pass).w_fill();
                                                            },
                                                        );
                                                    });
                                                };
                                                let draw_copy = |ui: &mut Ui<'_>| {
                                                    if ui
                                                        .button(t!("action-copy"))
                                                        .icon(IconName::Copy)
                                                        .icon_only()
                                                        .outline()
                                                        .tooltip(t!("action-copy"))
                                                        .clicked()
                                                    {
                                                        ui.copy_text(&pw_copy);
                                                        ui.toast(t!("action-copied"));
                                                    }
                                                };
                                                let mut draw_regen = |ui: &mut Ui<'_>| {
                                                    if ui
                                                        .button(t!("sharing-regenerate"))
                                                        .icon(IconName::Refresh)
                                                        .icon_only()
                                                        .outline()
                                                        .tooltip(t!("sharing-regenerate"))
                                                        .clicked()
                                                    {
                                                        regenerate_pw = true;
                                                    }
                                                };
                                                if rtl {
                                                    draw_regen(ui);
                                                    draw_copy(ui);
                                                    draw_field(ui);
                                                } else {
                                                    draw_field(ui);
                                                    draw_copy(ui);
                                                    draw_regen(ui);
                                                }
                                            });
                                        }
                                    }

                                    if draft_dirty {
                                        rtl_dialog_actions(ui, |ui| {
                                            let mut draw_discard = |ui: &mut Ui<'_>| {
                                                if ui
                                                    .button(t!("action-discard"))
                                                    .outline()
                                                    .small()
                                                    .clicked()
                                                {
                                                    app.lan_draft = Some((
                                                        s.lan_port,
                                                        s.lan_user.clone(),
                                                        s.lan_password.clone(),
                                                    ));
                                                }
                                            };
                                            let mut draw_save = |ui: &mut Ui<'_>| {
                                                if ui
                                                    .button(t!("action-save"))
                                                    .primary()
                                                    .small()
                                                    .clicked()
                                                {
                                                    save_draft = true;
                                                }
                                            };
                                            if rtl {
                                                draw_save(ui);
                                                draw_discard(ui);
                                            } else {
                                                draw_discard(ui);
                                                draw_save(ui);
                                            }
                                        });
                                    }
                                } else {
                                    hairline(ui);
                                    let ip_display = app
                                        .lan_ip
                                        .clone()
                                        .unwrap_or_else(|| t!("sharing-ip-unknown").to_string());
                                    setting_row(
                                        ui,
                                        t!("sharing-ip-label").to_string(),
                                        Some(ip_display),
                                        |ui| {
                                            if ui
                                                .button(t!("action-refresh"))
                                                .icon(IconName::Refresh)
                                                .ghost()
                                                .small()
                                                .loading(app.is_busy("lan-ip"))
                                                .clicked()
                                            {
                                                app.trigger_refresh_lan_ip();
                                            }
                                        },
                                    );
                                }
                            });
                    });
                });
            };

            // Card 2: Live Device Connection Details + Scannable QR (or clean 3-Step Guide)
            let mut draw_card2 = |ui: &mut Ui<'_>, app: &mut LoneShieldApp| {
                card_fill(ui, |ui| {
                    if !s.lan_share {
                        ui.column()
                            .fill()
                            .gap(12)
                            .justify_center()
                            .items_stretch()
                            .children(|ui| {
                                let gtitle = t!("sharing-guide-title").to_string();
                                if rtl {
                                    ui.heading(&gtitle)
                                        .font_semibold()
                                        .text_align(rtl_right_align(&gtitle));
                                } else {
                                    ui.heading(&gtitle).font_semibold();
                                }
                                for step in [
                                    t!("sharing-guide-step1").to_string(),
                                    t!("sharing-guide-step2").to_string(),
                                    t!("sharing-guide-step3").to_string(),
                                ] {
                                    if rtl {
                                        ui.text(&step)
                                            .text_sm()
                                            .muted()
                                            .text_align(rtl_right_align(&step));
                                    } else {
                                        ui.text(&step).text_sm().muted();
                                    }
                                }
                                rtl_dialog_actions(ui, |ui| {
                                    if ui
                                        .button(t!("sharing-enable-now"))
                                        .icon(IconName::Wifi)
                                        .primary()
                                        .clicked()
                                    {
                                        quick_enable = true;
                                    }
                                });
                            });
                        return;
                    }

                    let ip_opt = app.lan_ip.clone();
                    let port = s.lan_port;
                    let ip_sub = ip_opt
                        .as_ref()
                        .map(|ip| format!("{}: {ip}", t!("sharing-ip-label")));
                    card_header(ui, t!("sharing-endpoints-title").to_string(), ip_sub, |ui| {
                        pill(
                            ui,
                            format!("{}:{port}", t!("dash-lan-on")),
                            pal.success,
                        );
                    });
                    hairline(ui);

                    if !connected {
                        ui.alert(t!("sharing-connect-hint"));
                    }

                    if let Some(ip) = &ip_opt {
                        let endpoint = format!("{ip}:{port}");
                        let socks_uri = build_lan_socks_uri(
                            ip,
                            port,
                            s.lan_auth,
                            &s.lan_user,
                            &s.lan_password,
                        );

                        ui.row()
                            .w_fill()
                            .pt(4)
                            .gap(14)
                            .items_start()
                            .children(|ui| {
                                let draw_details = |ui: &mut Ui<'_>| {
                                    ui.column()
                                        .w_fill()
                                        .gap(10)
                                        .items_stretch()
                                        .children(|ui| {
                                            setting_row(
                                                ui,
                                                "HTTP / SOCKS5".to_string(),
                                                Some(endpoint.clone()),
                                                |ui| {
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
                                                },
                                            );
                                            if s.lan_auth && !s.lan_password.is_empty() {
                                                hairline(ui);
                                                setting_row(
                                                    ui,
                                                    t!("sharing-user").to_string(),
                                                    Some(s.lan_user.clone()),
                                                    |ui| {
                                                        if ui
                                                            .button(t!("action-copy"))
                                                            .icon(IconName::Copy)
                                                            .icon_only()
                                                            .ghost()
                                                            .small()
                                                            .tooltip(t!("action-copy"))
                                                            .clicked()
                                                        {
                                                            ui.copy_text(&s.lan_user);
                                                            ui.toast(t!("action-copied"));
                                                        }
                                                    },
                                                );
                                                hairline(ui);
                                                setting_row(
                                                    ui,
                                                    t!("sharing-password-label").to_string(),
                                                    Some(s.lan_password.clone()),
                                                    |ui| {
                                                        if ui
                                                            .button(t!("action-copy"))
                                                            .icon(IconName::Copy)
                                                            .icon_only()
                                                            .ghost()
                                                            .small()
                                                            .tooltip(t!("action-copy"))
                                                            .clicked()
                                                        {
                                                            ui.copy_text(&s.lan_password);
                                                            ui.toast(t!("action-copied"));
                                                        }
                                                    },
                                                );
                                            }
                                            hairline(ui);
                                            let hint_str = t!("sharing-qr-hint").to_string();
                                            let hint = ui.text(&hint_str).text_sm().muted();
                                            if rtl {
                                                hint.text_align(rtl_right_align(&hint_str));
                                            }
                                        });
                                };

                                let draw_qr = |ui: &mut Ui<'_>| {
                                    ui.column()
                                        .w(156)
                                        .p(10)
                                        .gap(7)
                                        .bg(pal.surface_elevated)
                                        .rounded(12)
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(t!("sharing-qr-title"))
                                                .text_sm()
                                                .font_semibold()
                                                .text_align(Align::Center);
                                            qr_code_canvas(ui, &socks_uri, 132.0);
                                            if ui
                                                .button(t!("action-copy"))
                                                .icon(IconName::Copy)
                                                .ghost()
                                                .small()
                                                .clicked()
                                            {
                                                ui.copy_text(&socks_uri);
                                                ui.toast(t!("action-copied"));
                                            }
                                        });
                                };

                                if rtl {
                                    draw_qr(ui);
                                    draw_details(ui);
                                } else {
                                    draw_details(ui);
                                    draw_qr(ui);
                                }
                            });
                    } else {
                        ui.column()
                            .fill()
                            .items_center()
                            .justify_center()
                            .gap(10)
                            .children(|ui| {
                                ui.text(t!("sharing-ip-unknown"))
                                    .text_sm()
                                    .muted()
                                    .text_align(Align::Center);
                                if ui
                                    .button(t!("action-refresh"))
                                    .icon(IconName::Refresh)
                                    .outline()
                                    .small()
                                    .loading(app.is_busy("lan-ip"))
                                    .clicked()
                                {
                                    app.trigger_refresh_lan_ip();
                                }
                            });
                    }
                });
            };

            if rtl {
                draw_card2(ui, app);
                draw_card1(ui, app);
            } else {
                draw_card1(ui, app);
                draw_card2(ui, app);
            }
        });

    if quick_enable {
        app.update_settings(|cfg| cfg.lan_share = true);
        let fresh_pw = app.ctrl.snapshot().persisted.settings.lan_password.clone();
        if let Some((_, _, pw)) = &mut app.lan_draft {
            if pw.trim().is_empty() && !fresh_pw.is_empty() {
                *pw = fresh_pw;
            }
        }
    }

    if regenerate_pw {
        let new_pw = generate_lan_password();
        if app.update_settings(|cfg| cfg.lan_password = new_pw.clone()) {
            if let Some((_, _, pw)) = &mut app.lan_draft {
                *pw = new_pw;
            }
            ui.toast(t!("action-saved"));
        }
    }

    if save_draft {
        if let Some((port, user, pass)) = app.lan_draft.clone() {
            let trimmed_user = user.trim().to_string();
            if s.lan_auth && (trimmed_user.is_empty() || pass.chars().count() < 6) {
                ui.toast(t!("toast-lan-creds-required"));
            } else if app.update_settings(|cfg| {
                cfg.lan_port = port;
                cfg.lan_user = trimmed_user.clone();
                cfg.lan_password = pass.clone();
            }) {
                app.lan_draft = Some((port, trimmed_user, pass));
                ui.toast(t!("action-saved"));
            }
        }
    }
}

fn build_lan_socks_uri(ip: &str, port: u16, auth: bool, user: &str, pass: &str) -> String {
    if auth && !user.trim().is_empty() && !pass.is_empty() {
        let creds = STANDARD.encode(format!("{}:{pass}", user.trim()).as_bytes());
        format!("socks://{creds}@{ip}:{port}#LoneShield")
    } else {
        format!("socks://{ip}:{port}#LoneShield")
    }
}
