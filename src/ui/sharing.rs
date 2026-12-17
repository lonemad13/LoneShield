//! LAN Sharing view inside the Tools Hub (two-column Bento layout: Settings | Live QR & Endpoints).

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::generate_lan_password;
use crate::ui::components::{
    card, card_header, inset, page_banner, page_container, pill, qr_code_canvas, reconnect_banner,
    rtl_dialog_actions, rtl_field, setting_row,
};
use crate::ui::locale::is_rtl;
use crate::ui::{theme, LoneShieldApp};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use cpui::{t, Align, IconName, Ui};

pub fn render_sharing(ui: &mut Ui<'_>, app: &mut LoneShieldApp, snap: &AppSnapshot) {
    let pal = theme::palette();
    let rtl = is_rtl();
    let s = &snap.persisted.settings;
    let connected = snap.tunnel.state == ConnectionState::Connected;

    // Fetch LAN IP once automatically (never loop PowerShell repeatedly when offline!)
    if !app.lan_ip_fetched && !app.is_busy("lan-ip") {
        app.trigger_refresh_lan_ip();
    }
    if app.lan_draft.is_none() {
        app.lan_draft = Some((s.lan_port, s.lan_user.clone(), s.lan_password.clone()));
    }

    let draft_dirty = app
        .lan_draft
        .as_ref()
        .is_some_and(|(p, u, pw)| *p != s.lan_port || u != &s.lan_user || pw != &s.lan_password);

    let needs_reconnect = connected && s.lan_config_signature() != snap.tunnel.lan_config_signature;

    let mut save_draft = false;
    let mut regenerate_pw = false;

    page_container(ui, |ui| {
        page_banner(
            ui,
            t!("sharing-title").to_string(),
            t!("sharing-subtitle").to_string(),
            |ui| {
                if connected && snap.tunnel.lan_firewall_open {
                    pill(ui, t!("sharing-fw-open").to_string(), pal.success);
                }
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
            },
        );

        if needs_reconnect {
            let busy = app.is_tunnel_busy();
            reconnect_banner(ui, t!("sharing-reconnect-banner"), busy, || {
                app.trigger_connect();
            });
        }

        // Two-Column Bento Grid: Configuration Card | Live Device Details & QR Card
        ui.grid(420).gap(16).children(|ui| {
            // Settings Card
            card(ui, |ui| {
                let mut enabled = s.lan_share;
                setting_row(
                    ui,
                    t!("sharing-enable").to_string(),
                    Some(t!("sharing-enable-desc").to_string()),
                    |ui| {
                        if ui.switch(&mut enabled, "").changed() {
                            app.update_settings(|cfg| cfg.lan_share = enabled);
                            // Preserve unsaved draft edits, syncing only an auto-generated password if draft was empty.
                            let fresh_pw = app.ctrl.snapshot().persisted.settings.lan_password;
                            if let Some((_, _, pw)) = &mut app.lan_draft {
                                if pw.trim().is_empty() && !fresh_pw.is_empty() {
                                    *pw = fresh_pw;
                                }
                            }
                        }
                    },
                );

                if s.lan_share {
                    ui.separator();

                    let mut auth = s.lan_auth;
                    setting_row(ui, t!("sharing-auth").to_string(), None, |ui| {
                        if ui.switch(&mut auth, "").changed() {
                            app.update_settings(|cfg| cfg.lan_auth = auth);
                            let fresh_pw = app.ctrl.snapshot().persisted.settings.lan_password;
                            if let Some((_, _, pw)) = &mut app.lan_draft {
                                if pw.trim().is_empty() && !fresh_pw.is_empty() {
                                    *pw = fresh_pw;
                                }
                            }
                        }
                    });

                    if let Some((port, user, pass)) = &mut app.lan_draft {
                        setting_row(ui, t!("sharing-port").to_string(), None, |ui| {
                            ui.number_input(port, 1024..=65535);
                        });

                        if s.lan_auth {
                            rtl_field(ui, t!("sharing-user"), |ui| {
                                ui.text_input(user).w_fill();
                            });

                            let pw_copy = pass.clone();
                            ui.row().w_fill().items_end().gap(8).children(|ui| {
                                ui.column().w_fill().children(|ui| {
                                    rtl_field(ui, t!("sharing-password"), |ui| {
                                        ui.text_input(pass).w_fill();
                                    });
                                });
                                if ui
                                    .button(t!("action-copy"))
                                    .icon(IconName::Copy)
                                    .outline()
                                    .clicked()
                                {
                                    ui.copy_text(&pw_copy);
                                    ui.toast(t!("action-copied"));
                                }
                                if ui
                                    .button(t!("sharing-regenerate"))
                                    .icon(IconName::Refresh)
                                    .outline()
                                    .clicked()
                                {
                                    regenerate_pw = true;
                                }
                            });
                        }
                    }

                    if draft_dirty {
                        rtl_dialog_actions(ui, |ui| {
                            if ui.button(t!("action-discard")).outline().small().clicked() {
                                app.lan_draft =
                                    Some((s.lan_port, s.lan_user.clone(), s.lan_password.clone()));
                            }
                            if ui.button(t!("action-save")).primary().small().clicked() {
                                save_draft = true;
                            }
                        });
                    }
                }
            });

            // Endpoints + QR Code Card (clean vertical flow inside right column so credentials never crush!)
            if s.lan_share {
                let ip_opt = app.lan_ip.clone();
                let port = s.lan_port;

                card(ui, |ui| {
                    card_header(ui, t!("sharing-endpoints-title").to_string(), None, |_| {});

                    if !connected {
                        ui.alert(t!("sharing-connect-hint"));
                    }

                    let ip_display = ip_opt
                        .clone()
                        .unwrap_or_else(|| t!("sharing-ip-unknown").to_string());
                    inset(ui, |ui| {
                        setting_row(
                            ui,
                            t!("sharing-ip-label").to_string(),
                            Some(ip_display),
                            |ui| {
                                if let Some(ip) = &ip_opt {
                                    if ui
                                        .button(t!("action-copy"))
                                        .icon(IconName::Copy)
                                        .small()
                                        .clicked()
                                    {
                                        ui.copy_text(ip);
                                        ui.toast(t!("action-copied"));
                                    }
                                }
                            },
                        );
                    });

                    if let Some(ip) = &ip_opt {
                        let endpoint = format!("{ip}:{port}");
                        inset(ui, |ui| {
                            setting_row(
                                ui,
                                "HTTP / SOCKS5".to_string(),
                                Some(endpoint.clone()),
                                |ui| {
                                    if ui
                                        .button(t!("action-copy"))
                                        .icon(IconName::Copy)
                                        .small()
                                        .clicked()
                                    {
                                        ui.copy_text(&endpoint);
                                        ui.toast(t!("action-copied"));
                                    }
                                },
                            );
                        });

                        if s.lan_auth && !s.lan_password.is_empty() {
                            inset(ui, |ui| {
                                setting_row(
                                    ui,
                                    t!("sharing-user").to_string(),
                                    Some(s.lan_user.clone()),
                                    |ui| {
                                        if ui
                                            .button(t!("action-copy"))
                                            .icon(IconName::Copy)
                                            .small()
                                            .clicked()
                                        {
                                            ui.copy_text(&s.lan_user);
                                            ui.toast(t!("action-copied"));
                                        }
                                    },
                                );
                                ui.separator();
                                setting_row(
                                    ui,
                                    t!("sharing-password-label").to_string(),
                                    Some(s.lan_password.clone()),
                                    |ui| {
                                        if ui
                                            .button(t!("action-copy"))
                                            .icon(IconName::Copy)
                                            .small()
                                            .clicked()
                                        {
                                            ui.copy_text(&s.lan_password);
                                            ui.toast(t!("action-copied"));
                                        }
                                    },
                                );
                            });
                        }

                        // Mobile SOCKS5 QR Block
                        let socks_uri = build_lan_socks_uri(
                            ip,
                            port,
                            s.lan_auth,
                            &s.lan_user,
                            &s.lan_password,
                        );
                        ui.column()
                            .w_fill()
                            .p(14)
                            .gap(10)
                            .bg(pal.surface_elevated)
                            .border(1, pal.border)
                            .rounded_md()
                            .items_center()
                            .children(|ui| {
                                ui.text(t!("sharing-qr-title")).text_sm().font_semibold();
                                qr_code_canvas(ui, &socks_uri, 176.0);
                                ui.text(t!("sharing-qr-hint"))
                                    .text_sm()
                                    .muted()
                                    .text_align(Align::Center);
                                if ui
                                    .button(t!("action-copy"))
                                    .icon(IconName::Copy)
                                    .outline()
                                    .small()
                                    .clicked()
                                {
                                    ui.copy_text(&socks_uri);
                                    ui.toast(t!("action-copied"));
                                }
                            });
                    } else {
                        let hint = ui.text(t!("sharing-qr-hint")).text_sm().muted();
                        if rtl {
                            hint.text_align(Align::End);
                        }
                    }
                });
            }
        });
    });

    if regenerate_pw {
        let new_pw = generate_lan_password();
        app.update_settings(|cfg| cfg.lan_password = new_pw.clone());
        if let Some((_, _, pw)) = &mut app.lan_draft {
            *pw = new_pw;
        }
        ui.toast(t!("action-saved"));
    }

    if save_draft {
        if let Some((port, user, pass)) = app.lan_draft.clone() {
            if s.lan_auth && (user.trim().is_empty() || pass.chars().count() < 6) {
                ui.toast(t!("toast-lan-creds-required"));
            } else {
                app.update_settings(|cfg| {
                    cfg.lan_port = port;
                    cfg.lan_user = user.trim().to_string();
                    cfg.lan_password = pass;
                });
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
