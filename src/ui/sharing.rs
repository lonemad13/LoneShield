//! LAN Sharing accordion body inside the unified Tools Hub:
//! Symmetrical 50/50 static layout — Settings on one side, live Endpoints + QR Code
//! (or a crisp 3-step setup guide when disabled) on the other, with zero empty space.

use crate::core::ConnectionState;
use crate::service::AppSnapshot;
use crate::state::generate_lan_password;
use crate::ui::components::{
    inset, qr_code_canvas, reconnect_banner, rtl_dialog_actions, rtl_field, setting_row,
};
use crate::ui::locale::is_rtl;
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
    }

    let draft_dirty = app
        .lan_draft
        .as_ref()
        .is_some_and(|(p, u, pw)| *p != s.lan_port || u != &s.lan_user || pw != &s.lan_password);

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

    // Exact 50% / 50% symmetrical full-height row (zero empty black void whether LAN is ON or OFF!)
    ui.row()
        .fill()
        .gap(12)
        .items_stretch()
        .children(|ui| {
            // Half 1: LAN Proxy Configuration
            ui.column()
                .fill()
                .p(12)
                .gap(10)
                .bg(pal.surface_elevated)
                .border(1, pal.border)
                .rounded_md()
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
                                ui.row().w_fill().items_end().gap(6).children(|ui| {
                                    ui.column().w_fill().children(|ui| {
                                        rtl_field(ui, t!("sharing-password"), |ui| {
                                            ui.text_input(pass).w_fill();
                                        });
                                    });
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
                                });
                            }
                        }

                        if draft_dirty {
                            rtl_dialog_actions(ui, |ui| {
                                if ui.button(t!("action-discard")).outline().small().clicked() {
                                    app.lan_draft = Some((
                                        s.lan_port,
                                        s.lan_user.clone(),
                                        s.lan_password.clone(),
                                    ));
                                }
                                if ui.button(t!("action-save")).primary().small().clicked() {
                                    save_draft = true;
                                }
                            });
                        }
                    } else {
                        ui.separator();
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
                                    .outline()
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

            // Half 2: Live Device Endpoints + QR Code (when ON) OR 3-Step Guide (when OFF)
            ui.column()
                .fill()
                .p(12)
                .gap(8)
                .bg(pal.surface_elevated)
                .border(1, pal.border)
                .rounded_md()
                .items_stretch()
                .children(|ui| {
                    if !s.lan_share {
                        ui.column()
                            .fill()
                            .gap(10)
                            .justify_center()
                            .items_stretch()
                            .children(|ui| {
                                if rtl {
                                    ui.heading(t!("sharing-guide-title"))
                                        .font_semibold()
                                        .text_align(Align::End);
                                } else {
                                    ui.heading(t!("sharing-guide-title")).font_semibold();
                                }
                                for key in [
                                    t!("sharing-guide-step1"),
                                    t!("sharing-guide-step2"),
                                    t!("sharing-guide-step3"),
                                ] {
                                    if rtl {
                                        ui.text(key).text_sm().muted().text_align(Align::End);
                                    } else {
                                        ui.text(key).text_sm().muted();
                                    }
                                }
                                rtl_dialog_actions(ui, |ui| {
                                    if ui
                                        .button(t!("sharing-enable-now"))
                                        .icon(IconName::Wifi)
                                        .primary()
                                        .small()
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

                        // Side-by-side Endpoints + Scannable QR so everything fits cleanly with zero scroll!
                        ui.row()
                            .fill()
                            .gap(12)
                            .items_center()
                            .children(|ui| {
                                let draw_info = |ui: &mut Ui<'_>| {
                                    ui.column()
                                        .w_fill()
                                        .gap(8)
                                        .items_stretch()
                                        .children(|ui| {
                                            inset(ui, |ui| {
                                                setting_row(
                                                    ui,
                                                    "HTTP / SOCKS5".to_string(),
                                                    Some(endpoint.clone()),
                                                    |ui| {
                                                        if ui
                                                            .button(t!("action-copy"))
                                                            .icon(IconName::Copy)
                                                            .icon_only()
                                                            .small()
                                                            .tooltip(t!("action-copy"))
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
                                                                .icon_only()
                                                                .small()
                                                                .tooltip(t!("action-copy"))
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
                                                                .icon_only()
                                                                .small()
                                                                .tooltip(t!("action-copy"))
                                                                .clicked()
                                                            {
                                                                ui.copy_text(&s.lan_password);
                                                                ui.toast(t!("action-copied"));
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                            let hint =
                                                ui.text(t!("sharing-qr-hint")).text_sm().muted();
                                            if rtl {
                                                hint.text_align(Align::End);
                                            }
                                        });
                                };

                                let draw_qr = |ui: &mut Ui<'_>| {
                                    ui.column()
                                        .w(170)
                                        .p(10)
                                        .gap(6)
                                        .bg(pal.surface)
                                        .border(1, pal.border)
                                        .rounded_md()
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(t!("sharing-qr-title"))
                                                .text_sm()
                                                .font_semibold()
                                                .text_align(Align::Center);
                                            qr_code_canvas(ui, &socks_uri, 142.0);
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
                                };

                                if rtl {
                                    draw_qr(ui);
                                    draw_info(ui);
                                } else {
                                    draw_info(ui);
                                    draw_qr(ui);
                                }
                            });
                    } else {
                        ui.column()
                            .fill()
                            .items_center()
                            .justify_center()
                            .gap(8)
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
        });

    if quick_enable {
        app.update_settings(|cfg| cfg.lan_share = true);
        let fresh_pw = app.ctrl.snapshot().persisted.settings.lan_password;
        if let Some((_, _, pw)) = &mut app.lan_draft {
            if pw.trim().is_empty() && !fresh_pw.is_empty() {
                *pw = fresh_pw;
            }
        }
    }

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
