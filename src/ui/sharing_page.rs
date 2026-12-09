//! LAN sharing: other devices on this network (a phone, a console, another PC) use LoneShield's
//! connection, with the same Direct / Proxy split, through a port on this PC.

use super::kit::{self, card_title, hint, icon_tile, inset, panel, tag, tag_neutral, AMBER, DIRECT, GREEN, TEXT_MUTED};
use super::pages::{field_w, format_bytes, format_time};
use super::{Done, LoneShield, Snap};
use crate::commands;
use base64::Engine;
use cpui::{Color, IconName, Rect, TableColumn, Ui};
use std::sync::atomic::Ordering;

/// A random password that is easy to type on a phone (no look-alike characters).
fn new_password() -> String {
    use rand::Rng;
    const CHARS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut r = rand::thread_rng();
    (0..10).map(|_| CHARS[r.gen_range(0..CHARS.len())] as char).collect()
}

/// A SOCKS5 share link the common phone apps (v2rayNG, NekoBox, Hiddify) import from a QR code.
fn share_link(ip: &str, port: u16, auth: Option<(&str, &str)>) -> String {
    let user = auth.map(|(u, p)| format!("{}@", base64::engine::general_purpose::STANDARD.encode(format!("{u}:{p}")))).unwrap_or_default();
    format!("socks://{user}{ip}:{port}#LoneShield")
}

/// Draws `text` as a QR code, `size` pixels square, dark on white with a quiet zone.
fn qr(ui: &mut Ui<'_>, text: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        hint(ui, "The address is too long for a QR code.");
        return;
    };
    let n = code.width();
    let colors = code.to_colors();
    ui.canvas(size, size).paint(|p| {
        let (w, _) = p.size();
        p.rect(Rect::new(0.0, 0.0, w, w), Color::hex(0xffffff));
        let quiet = 4.0;
        let cell = w / (n as f32 + 2.0 * quiet);
        for y in 0..n {
            for x in 0..n {
                if colors[y * n + x] == qrcode::Color::Dark {
                    p.rect(Rect::new((x as f32 + quiet) * cell, (y as f32 + quiet) * cell, cell + 0.3, cell + 0.3), Color::hex(0x000000));
                }
            }
        }
    });
}

/// Devices using the shared port, from the core's connection list.
struct Device {
    ip: String,
    open: usize,
    total: usize,
    down: u64,
    up: u64,
    last: u64,
}

impl LoneShield {
    fn reconnect(&mut self) {
        let (ctx, app) = (self.ctx.clone(), self.app.clone());
        self.spawn("tunnel", async move {
            commands::disconnect(&ctx, app.clone()).await?;
            commands::connect(&ctx, app).await.map(|_| Done::Toast("Reconnected with the new sharing settings".into()))
        });
    }

    pub(crate) fn sharing_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let s = snap.settings.clone();
        let open_port = self.ctx.tunnel.lan_open.load(Ordering::SeqCst);
        let open = open_port != 0;
        let connected = snap.tunnel.state == "connected";
        let ip = self.ctx.network.lock().unwrap().as_ref().map(|n| n.ip.clone()).filter(|i| !i.is_empty());
        let devices: Vec<Device> = {
            let mut map: std::collections::BTreeMap<String, Device> = Default::default();
            let live = self.ctx.tunnel.conns.lock().unwrap().clone();
            let closed: Vec<crate::tunnel::ConnInfo> = self.ctx.tunnel.closed.lock().unwrap().iter().cloned().collect();
            for c in live.iter().chain(closed.iter()).filter(|c| c.inbound.ends_with(crate::singbox_config::LAN_TAG)) {
                let ip = c.source.rsplit_once(':').map(|(a, _)| a.to_string()).unwrap_or_else(|| c.source.clone());
                let d = map.entry(ip.clone()).or_insert(Device { ip, open: 0, total: 0, down: 0, up: 0, last: 0 });
                d.total += 1;
                if c.closed.is_none() {
                    d.open += 1;
                }
                d.down += c.down;
                d.up += c.up;
                d.last = d.last.max(c.closed.unwrap_or_else(crate::model::now_ms));
            }
            map.into_values().collect()
        };
        let mut change: Option<crate::model::Settings> = None;
        let mut reconnect = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "LAN sharing", "Let a phone, a console or another computer on this network use LoneShield: Iranian sites go direct, the rest through your server, exactly as on this PC.", |_| {});

            panel(ui).children(|ui| {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    icon_tile(ui, IconName::Share, if open { GREEN } else { DIRECT }, 40.0);
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(super::i18n::tr("Share this connection")).text_size(17).font_bold();
                        hint(ui, match (s.lan_share, open) {
                            (_, true) => format!("Open to devices on this network, port {open_port}"),
                            (true, false) if connected => "On, but this connection started without it: reconnect to share".into(),
                            (true, false) => "On: starts when you connect".into(),
                            (false, _) => "Off".into(),
                        });
                    });
                    if open {
                        tag(ui, "Sharing", GREEN);
                    }
                });
                let mut on = s.lan_share;
                if ui.switch(&mut on, super::i18n::tr("Share on the local network")).changed() {
                    let mut n = s.clone();
                    n.lan_share = on;
                    if on && n.lan_password.is_empty() {
                        n.lan_password = new_password();
                    }
                    change = Some(n);
                }
                ui.row().w_fill().gap(12).items_end().children(|ui| {
                    field_w(ui, Some(140.0), "Port", |ui| {
                        let mut port = s.lan_port;
                        if ui.number_input(&mut port, 1024..=65535).w_fill().changed() && port != s.lan_port {
                            let mut n = s.clone();
                            n.lan_port = port;
                            change = Some(n);
                        }
                    });
                    ui.column().w_fill().gap(6).children(|ui| {
                        let mut auth = s.lan_auth;
                        if ui.switch(&mut auth, super::i18n::tr("Require a user name and password")).changed() {
                            let mut n = s.clone();
                            n.lan_auth = auth;
                            if auth && n.lan_password.is_empty() {
                                n.lan_password = new_password();
                            }
                            change = Some(n);
                        }
                    });
                });
                if s.lan_auth {
                    inset(ui).gap(6).children(|ui| {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            ui.text(super::i18n::tr("User name")).text_sm().font_semibold().w(100);
                            ui.text(&s.lan_user).mono().text_sm().w_fill();
                        });
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            ui.text(super::i18n::tr("Password")).text_sm().font_semibold().w(100);
                            ui.text(if s.lan_password.is_empty() { "—" } else { &s.lan_password }).mono().text_sm().w_fill();
                            if ui.button(super::i18n::tr("Copy")).icon(IconName::Copy).small().ghost().disabled(s.lan_password.is_empty()).clicked() {
                                ui.copy_text(s.lan_password.clone());
                            }
                            if ui.button(super::i18n::tr("New password")).icon(IconName::Refresh).small().ghost().clicked() {
                                let mut n = s.clone();
                                n.lan_password = new_password();
                                change = Some(n);
                            }
                        });
                    });
                } else {
                    ui.alert(super::i18n::tr("Anyone on this network can use your server and its data allowance. Turn this off only on a network you trust.")).warning();
                }
                // The running session shares differently from what is saved now.
                let differs = connected && (open != s.lan_share || (open && open_port != s.lan_port));
                if differs {
                    ui.row().gap(10).items_center().children(|ui| {
                        if ui.button(super::i18n::tr("Reconnect to apply")).icon(IconName::Refresh).primary().small().loading(self.is_busy("tunnel")).clicked() {
                            reconnect = true;
                        }
                        hint(ui, "Sharing settings take effect when LoneShield connects.");
                    });
                } else {
                    hint(ui, "Changes take effect the next time LoneShield connects. The port is opened in Windows Firewall only for devices on your local network, and closed again when you disconnect.");
                }
            });

            if s.lan_share {
                panel(ui).children(|ui| {
                    card_title(ui, "Connect a device", None);
                    let Some(ip) = &ip else {
                        hint(ui, "This PC's address on the network is not known yet.");
                        return;
                    };
                    let auth = s.lan_auth.then(|| (s.lan_user.as_str(), s.lan_password.as_str()));
                    let link = share_link(ip, s.lan_port, auth);
                    ui.row().w_fill().gap(20).items_start().children(|ui| {
                        qr(ui, &link, 168.0);
                        ui.column().w_fill().gap(8).children(|ui| {
                            ui.text(super::i18n::tr("Scan with a proxy app on the phone")).font_semibold();
                            hint(ui, "v2rayNG, NekoBox or Hiddify import this QR code as a SOCKS5 server. Then connect in that app.");
                            ui.text(super::i18n::tr("Or set it up by hand")).font_semibold();
                            inset(ui).gap(6).children(|ui| {
                                for (k, v) in [("HTTP proxy", format!("{ip}:{}", s.lan_port)), ("SOCKS5 proxy", format!("{ip}:{}", s.lan_port))] {
                                    ui.row().w_fill().gap(10).children(|ui| {
                                        ui.text(k).text_sm().font_semibold().w(100);
                                        ui.text(v).mono().text_sm().w_fill();
                                    });
                                }
                            });
                            hint(ui, if s.lan_auth {
                                "A phone's Wi-Fi proxy setting cannot send a password: use an app, or turn the password off on a trusted network."
                            } else {
                                "On a phone: Wi-Fi settings → this network → Proxy → Manual, with the HTTP address above."
                            });
                            if ui.button(super::i18n::tr("Copy link")).icon(IconName::Copy).small().outline().clicked() {
                                ui.copy_text(link.clone());
                            }
                        });
                    });
                    if ip.starts_with("169.254.") {
                        ui.alert(super::i18n::tr("This PC has no address from a router, so other devices cannot reach it.")).warning();
                    }
                });

                panel(ui).children(|ui| {
                    card_title(ui, "Devices", Some("This session"));
                    if devices.is_empty() {
                        hint(ui, if open { "No device has connected yet." } else { "Devices that connect show up here while sharing is on." });
                        return;
                    }
                    let columns = [TableColumn::new(super::i18n::tr("Device")).w_fill(), TableColumn::new(super::i18n::tr("Open")).w(70), TableColumn::new(super::i18n::tr("Connections")).w(100), TableColumn::new(super::i18n::tr("Data")).w(160), TableColumn::new(super::i18n::tr("Last active")).w(130)];
                    let height = kit::table_height(ui, devices.len());
                    ui.table(&columns, devices.len()).h(height).show(|row, i| {
                        let d = &devices[i];
                        row.text(&d.ip).mono().font_semibold();
                        row.cell(|ui| if d.open > 0 { tag(ui, &d.open.to_string(), GREEN) } else { tag_neutral(ui, "0") });
                        row.text(d.total.to_string()).text_sm().text_color(TEXT_MUTED);
                        row.text(format!("↓{} ↑{}", format_bytes(d.down), format_bytes(d.up))).mono().text_sm();
                        row.text(format_time(Some(d.last))).text_sm().text_color(TEXT_MUTED);
                    });
                    hint(ui, "Their traffic also shows in Live connections and App traffic. Connections from devices have no program name.");
                    let _ = AMBER;
                });
            }
        });
        if let Some(n) = change {
            self.update_settings(|x| {
                x.lan_share = n.lan_share;
                x.lan_port = n.lan_port;
                x.lan_auth = n.lan_auth;
                x.lan_password = n.lan_password.clone();
            });
        }
        if reconnect {
            self.reconnect();
        }
        if connected && open {
            ui.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

}
