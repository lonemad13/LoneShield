//! Pages of the desktop window: a fixed sidebar and a content area that scrolls without a visible
//! scrollbar. Every value shown is read from the backend; nothing is mocked.

use super::kit::{self, card_title, dot, hint, icon_tile, inset, panel, route_tag, stat, tag, tag_neutral};
use super::kit::{AMBER, BORDER_SOFT, DIRECT, GREEN, GREEN_TEXT, MIXED, PROXY, RED, SURFACE, TEXT_FAINT, TEXT_MUTED};
use super::{Done, LoneShield, Snap};
use crate::commands;
use crate::model::{CustomRule, DnsProxyType, InterfaceMode, Mode, RouteAction, RoutingMode, RuleKind, RulePriority, Settings, SubscriptionInterval};
use cpui::{Color, IconName, Rect, Sizing, TableColumn, Ui};
use std::sync::Arc;

pub fn format_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if n == 0 {
        return "0 B".into();
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// A rate split into number and unit, for the stat cards ("1.2", "MB/s").
pub(crate) fn rate_parts(n: u64) -> (String, String) {
    let s = format_bytes(n);
    match s.split_once(' ') {
        Some((v, u)) => (v.to_string(), format!("{u}/s")),
        None => (s, String::new()),
    }
}

pub(crate) fn format_time(ms: Option<u64>) -> String {
    match ms {
        Some(ms) if ms > 0 => chrono::DateTime::from_timestamp_millis(ms as i64)
            .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "—".into()),
        _ => "never".into(),
    }
}

fn clock(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

fn kind_label(k: RuleKind) -> &'static str {
    match k {
        RuleKind::Domain => super::i18n::tr("Domain"),
        RuleKind::DomainSuffix => super::i18n::tr("Domain suffix"),
        RuleKind::Ip => super::i18n::tr("IP address"),
        RuleKind::Cidr => super::i18n::tr("CIDR range"),
        RuleKind::ProcessName => super::i18n::tr("Program (.exe)"),
    }
}

pub(crate) fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Vpn => super::i18n::tr("VPN"),
        Mode::Gaming => super::i18n::tr("Gaming"),
        Mode::Proxy => super::i18n::tr("Proxy"),
    }
}

/// Colour and label of the tunnel state.
pub(crate) fn state_look(state: &str) -> (Color, &'static str) {
    match state {
        "connected" => (GREEN, super::i18n::tr("Connected")),
        "starting" => (AMBER, super::i18n::tr("Connecting")),
        "reconnecting" => (AMBER, super::i18n::tr("Reconnecting…")),
        "stopping" => (AMBER, super::i18n::tr("Stopping")),
        "error" => (RED, super::i18n::tr("Error")),
        _ => (TEXT_FAINT, super::i18n::tr("Disconnected")),
    }
}

/// Relay delay coloured by how good it is.
pub(crate) fn delay_color(ms: u64) -> Color {
    if ms < 250 {
        GREEN_TEXT
    } else if ms < 500 {
        AMBER
    } else {
        RED
    }
}

/// A labelled field in a column of a given width (fields have no size of their own).
pub(crate) fn field_w(ui: &mut Ui<'_>, width: Option<f32>, label: &str, f: impl FnOnce(&mut Ui<'_>)) {
    let column = ui.column();
    let column = match width {
        Some(w) => column.w(w),
        None => column.w_fill(),
    };
    column.children(|ui| {
        ui.field(super::i18n::tr_dynamic(label)).children(|ui| f(ui));
    });
}

/// A one-pixel divider.
pub(crate) fn divider(ui: &mut Ui<'_>) {
    ui.row().w_fill().h(1).bg(BORDER_SOFT).children(|_| {});
}

impl LoneShield {
    // ---------------------------------------------------------------- sidebar

    pub(crate) fn sidebar(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        ui.row().w(kit::SIDEBAR_W).h_fill().children(|ui| {
            if super::i18n::is_persian() {
                ui.column().w(1).h_fill().bg(BORDER_SOFT).children(|_| {});
            }
            ui.column().w_fill().h_fill().px(8).pt(16).pb(12).gap(4).bg(kit::SIDEBAR).children(|ui| {
                ui.row().gap(8).items_center().px(2).pb(14).children(|ui| {
                    ui.row().w(36).h(36).rounded(10).bg(SURFACE).border(1, kit::BRAND.alpha(0.42)).center().overflow_hidden().children(|ui| match &self.logo {
                        Some(logo) => { ui.image(logo).size(32, 32); }
                        None => { ui.icon(IconName::Shield).text_color(kit::BRAND_LIGHT); }
                    });
                    ui.column().gap(2).children(|ui| {
                        ui.row().gap(0).items_center().children(|ui| {
                            ui.text(super::i18n::tr("Lone")).text_size(16).font_bold().text_color(kit::SILVER);
                            ui.text(super::i18n::tr("Shield")).text_size(16).font_extrabold().text_color(kit::BRAND_LIGHT);
                        });
                        ui.text(super::i18n::tr("SECURE ROUTING")).text_size(8).font_semibold().text_color(TEXT_MUTED);
                    });
                });
                // The tree scrolls on its own, so the status card below stays visible.
                ui.scroll().w_fill().h_fill().gap(5).children(|ui| self.nav_tree(ui, snap));

                let (color, label) = state_look(&snap.tunnel.state);
                let name = snap.tunnel.profile_name.clone().or_else(|| {
                    snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id)).map(|p| p.name.clone())
                });
                ui.column().w_fill().p(8).gap(6).bg(SURFACE.mix(color, 0.045)).border(1, color.alpha(0.32)).rounded(12).children(|ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.row().w(16).h(16).rounded(8).bg(color.alpha(0.13)).center().children(|ui| dot(ui, color, 6.0));
                        tag(ui, label, if color == TEXT_FAINT { TEXT_MUTED } else { color });
                    });
                    ui.text(name.unwrap_or_else(|| super::i18n::tr("No server selected").to_string())).font_semibold().text_color(kit::SILVER).truncate();
                    ui.row().w_fill().justify_between().children(|ui| {
                        hint(ui, mode_label(snap.settings.mode));
                        if let Some(ms) = snap.tunnel.latency_ms {
                            hint(ui, format_args!("{ms} ms"));
                        }
                    });
                    if let Some(p) = snap.active_usage_profile() {
                        hint(ui, p.name.as_str());
                    }
                });
                let mut quit = false;
                ui.row().w_fill().items_center().justify_between().pt(8).pl(2).children(|ui| {
                    ui.text(format_args!("v{}", env!("CARGO_PKG_VERSION"))).text_sm().text_color(TEXT_FAINT);
                    if ui.button(super::i18n::tr("Quit")).icon(IconName::Power).small().ghost().tooltip(super::i18n::tr("Disconnect and close LoneShield")).clicked() {
                        quit = true;
                    }
                });
                if quit {
                    if snap.running() {
                        ui.open_dialog("quit");
                    } else {
                        self.request_quit();
                    }
                }
                let confirmed = ui
                    .alert_dialog("quit", "Quit LoneShield?")
                    .description(super::i18n::tr("You are connected. LoneShield disconnects and your normal network comes back."))
                    .confirm(super::i18n::tr("Quit"))
                    .danger()
                    .confirmed();
                if confirmed {
                    self.request_quit();
                }
            });
            if !super::i18n::is_persian() {
                ui.column().w(1).h_fill().bg(BORDER_SOFT).children(|_| {});
            }
        });
    }

    // ---------------------------------------------------------------- dashboard

    fn simple_dashboard(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let t = &snap.tunnel;
        let active = snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id));
        let can_connect = (active.is_some() || snap.settings.routing_mode == RoutingMode::Direct)
            && (snap.elevated || !snap.settings.mode.uses_tun())
            && snap.singbox.is_some()
            && (snap.settings.routing_mode != RoutingMode::Smart || snap.dataset.in_use.is_some());

        kit::page(ui, 28.0, |ui| {
            kit::header(ui, "Your connection", "A clear view of your privacy and connection status.", |_| {});
            if let Some(err) = &t.error {
                ui.alert(err).danger().title(super::i18n::tr("Connection problem"));
            }
            ui.column().w_fill().p(16).gap(12).bg(SURFACE.mix(kit::BRAND, 0.055)).border(1, kit::BRAND.alpha(0.38)).rounded(12).children(|ui| {
                let (color, state) = state_look(&t.state);
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.row().w(44).h(44).rounded(12).bg(kit::BRAND.alpha(0.15)).border(1, kit::BRAND.alpha(0.3)).center().children(|ui| {
                        ui.icon(IconName::Shield).size(23).text_color(kit::BRAND_LIGHT);
                    });
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text(state).text_size(21).font_extrabold().text_color(color);
                        ui.text(active.map(|p| p.name.as_str()).unwrap_or(if snap.settings.routing_mode == RoutingMode::Direct { super::i18n::tr("Direct connection") } else { super::i18n::tr("No server selected") }))
                            .text_color(TEXT_MUTED).truncate();
                    });
                    let label = if running { "Disconnect" } else { "Connect" };
                    let button = ui.button(label).icon(IconName::Power).large();
                    let button = if running { button.danger() } else { button.primary() };
                    if button.loading(self.is_busy("tunnel"))
                        .disabled(t.state == "stopping" || (!running && !can_connect))
                        .clicked()
                    {
                        self.toggle_tunnel(running);
                    }
                });

                if !running {
                    ui.row().w_fill().gap(10).items_center().pt(16).children(|ui| {
                        ui.text(super::i18n::tr("Server")).w(72).text_color(TEXT_MUTED).font_semibold();
                        let mut options: Vec<(String, String)> =
                            vec![(String::new(), "Choose a server".into())];
                        options.extend(snap.profiles.iter().map(|p| {
                            (p.id.clone(), format!("{}  ·  {}:{}", p.name, p.server, p.port))
                        }));
                        let mut selected = snap.active.clone().unwrap_or_default();
                        if ui.select(&mut selected, &options).w_fill().changed() {
                            let ctx = self.ctx.clone();
                            let id = if selected.is_empty() { None } else { Some(selected) };
                            self.run(async move { commands::set_active_profile(&ctx, id).await });
                        }
                    });
                    if snap.profiles.is_empty() {
                        ui.row().w_fill().justify_between().items_center().pt(12).children(|ui| {
                            hint(ui, "Import a server or subscription to get started.");
                            if ui.button(super::i18n::tr("Add server")).primary().small().clicked() {
                                self.page = super::Page::Add;
                            }
                        });
                    }
                    if !can_connect && !snap.profiles.is_empty() {
                        hint(ui, if !snap.elevated && snap.settings.mode.uses_tun() {
                            "Run LoneShield as administrator to start a system tunnel."
                        } else if snap.singbox.is_none() {
                            "The sing-box core is missing. Check its location in Settings."
                        } else if snap.settings.routing_mode == RoutingMode::Smart && snap.dataset.in_use.is_none() {
                            "Iranian routing data is needed before you can connect."
                        } else {
                            "Choose a server to connect."
                        });
                        if snap.settings.routing_mode == RoutingMode::Smart && snap.dataset.in_use.is_none()
                            && ui.button(super::i18n::tr("Download routing data")).outline().small().loading(self.is_busy("datasets")).clicked()
                        {
                            let ctx = self.ctx.clone();
                            let app = self.app.clone();
                            self.spawn("datasets", async move {
                                commands::update_datasets(&ctx, app).await.map(|_| Done::Toast("Routing data is ready".into()))
                            });
                        }
                    }
                } else {
                    ui.row().w_fill().gap(18).pt(14).children(|ui| {
                        hint(ui, format_args!("Mode: {}", mode_label(snap.settings.mode)));
                        if let Some(ms) = t.latency_ms {
                            hint(ui, format_args!("Latency: {ms} ms"));
                        }
                    });
                }
            });

            self.failover_card(ui, snap);
            subscription_usage_card(ui, snap);

            panel(ui).children(|ui| {
                card_title(ui, "Smart routing", Some("Automatic"));
                ui.row().w_fill().gap(12).children(|ui| {
                    inset(ui).w_fill().children(|ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            dot(ui, DIRECT, 8.0);
                            ui.text(super::i18n::tr("Direct")).font_semibold();
                        });
                        hint(ui, "Iranian destinations");
                    });
                    inset(ui).w_fill().children(|ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            dot(ui, PROXY, 8.0);
                            ui.text(super::i18n::tr("Via server")).font_semibold();
                        });
                        hint(ui, "Other destinations");
                    });
                });
                ui.row().w_fill().gap(8).pt(4).children(|ui| {
                    if ui.button(super::i18n::tr("Manage servers")).outline().small().clicked() {
                        self.page = super::Page::Servers;
                    }
                    if ui.button(super::i18n::tr("Connection settings")).ghost().small().clicked() {
                        self.page = super::Page::Settings;
                    }
                });
            });
        });
    }

    pub(crate) fn dashboard(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        if snap.settings.interface_mode == InterfaceMode::Simple {
            self.simple_dashboard(ui, snap);
            return;
        }
        let running = snap.running();
        let t = &snap.tunnel;
        let active = snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id));
        let can_connect = (active.is_some() || snap.settings.routing_mode == RoutingMode::Direct)
            && (snap.elevated || !snap.settings.mode.uses_tun())
            && snap.singbox.is_some()
            && (snap.settings.routing_mode != RoutingMode::Smart || snap.dataset.in_use.is_some());

        kit::page(ui, 22.0, |ui| {
            kit::header(ui, "Dashboard", "Your connection, live traffic and what is using the tunnel.", |_| {});

            if let Some(err) = &t.error {
                ui.alert(err).danger().title(super::i18n::tr("Connection problem"));
            }
            if !running {
                let checks = [
                    (snap.elevated || !snap.settings.mode.uses_tun(), "Running as administrator", "Run LoneShield as administrator; VPN and Gaming modes need it"),
                    (snap.singbox.is_some(), "sing-box core found", "sing-box.exe was not found; set its path in Settings"),
                    (snap.settings.routing_mode != RoutingMode::Smart || snap.dataset.in_use.is_some(), "Iranian rule-set installed", "Iranian rule-set not installed yet; use Update now in Rules"),
                    (active.is_some() || snap.settings.routing_mode == RoutingMode::Direct, "Server chosen", "Choose a server below"),
                ];
                if checks.iter().any(|c| !c.0) {
                    ui.row().w_fill().gap(12).px(12).py(10).bg(AMBER.alpha(0.08)).border(1, AMBER.alpha(0.3)).rounded(12).children(|ui| {
                        ui.icon(IconName::Warning).text_color(AMBER);
                        ui.column().w_fill().gap(4).children(|ui| {
                            ui.text(super::i18n::tr("Before you connect")).font_semibold();
                            for (ok, done, todo) in checks {
                                ui.row().gap(8).items_center().children(|ui| {
                                    if ok {
                                        ui.icon(IconName::Check).size(14).text_color(GREEN);
                                        ui.text(done).text_sm().text_color(TEXT_MUTED);
                                    } else {
                                        ui.icon(IconName::Circle).size(14).text_color(AMBER);
                                        ui.text(todo).text_sm().text_color(AMBER);
                                    }
                                });
                            }
                        });
                    });
                }
            }

            self.connection_card(ui, snap, running, can_connect);
            self.failover_card(ui, snap);
            subscription_usage_card(ui, snap);
            self.add_game_dialog(ui, snap);

            // Live numbers
            let ip = match &self.public_ip {
                Some((_, ip)) => ip.clone(),
                None if t.state == "connected" => "checking…".into(),
                None => "—".into(),
            };
            let (latency, latency_unit) = match (t.latency_ms, &t.latency_error) {
                (Some(ms), _) => (ms.to_string(), "ms"),
                (None, Some(_)) => ("—".into(), "no answer"),
                _ => ("—".into(), ""),
            };
            let (up, up_unit) = rate_parts(t.upload_speed);
            let (down, down_unit) = rate_parts(t.download_speed);
            ui.grid(170).w_fill().gap(16).children(|ui| {
                stat(ui, IconName::Timer, DIRECT, "Latency", &latency, latency_unit, false);
                stat(ui, IconName::Globe, MIXED, "Public IP", &ip, "", true);
                stat(ui, IconName::Upload, GREEN, "Upload speed", &up, &up_unit, false);
                stat(ui, IconName::Download, PROXY, "Download speed", &down, &down_unit, false);
            });

            // Routing split
            let direct = t.direct_upload + t.direct_download;
            let proxied = t.proxy_upload + t.proxy_download;
            let total = direct + proxied;
            let fraction = if total > 0 { direct as f32 / total as f32 } else { 0.0 };
            panel(ui).children(|ui| {
                ui.row().w_fill().items_center().justify_between().children(|ui| {
                    ui.text(super::i18n::tr("Routing split")).text_size(16).font_bold();
                    ui.text(format_args!("{} direct  ·  {} proxied", format_bytes(direct), format_bytes(proxied))).mono().text_sm().text_color(TEXT_MUTED);
                });
                ui.canvas(Sizing::FILL, 14).paint(|p| {
                    let (w, h) = p.size();
                    p.rounded(Rect::new(0.0, 0.0, w, h), 7.0, kit::INSET);
                    if total > 0 {
                        let split = (w * fraction).round();
                        if fraction < 1.0 {
                            p.rounded(Rect::new(0.0, 0.0, w, h), 7.0, PROXY);
                        }
                        if fraction > 0.0 {
                            p.rounded(Rect::new(0.0, 0.0, split.max(h), h), 7.0, DIRECT);
                            if fraction < 1.0 {
                                // Square the joint between the two parts.
                                p.rect(Rect::new((split - 7.0).max(0.0), 0.0, 7.0_f32.min(split), h), DIRECT);
                            }
                        }
                    }
                });
                ui.row().gap(10).children(|ui| {
                    let pct = (fraction * 100.0).round();
                    tag(ui, &format!("● Direct  {pct:.0}%"), DIRECT);
                    tag(ui, &format!("● Proxy  {:.0}%", if total > 0 { 100.0 - pct } else { 0.0 }), PROXY);
                });
            });

            self.routing_card(ui, snap);
            self.applications_card(ui, snap, running);
            history_card(ui, snap);
        });
    }

    /// The hero card: state, server, Connect, mode and the mode's own panel.
    fn connection_card(&mut self, ui: &mut Ui<'_>, snap: &Snap, running: bool, can_connect: bool) {
        let t = &snap.tunnel;
        let mode = snap.settings.mode;
        let active = snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id));
        let (color, _) = state_look(&t.state);
        let accent = if t.state == "disconnected" || t.state.is_empty() { kit::BORDER } else { color };
        let fill = if running { SURFACE.mix(accent, 0.055) } else { SURFACE.mix(kit::BRAND, 0.035) };
        ui.column().w_fill().bg(fill).border(1, accent.alpha(0.48)).rounded(12).children(|ui| {
            ui.column().w_fill().px(16).pt(16).pb(16).gap(12).children(|ui| {
                ui.row().w_fill().gap(16).items_center().children(|ui| {
                    ui.row().w(56).h(56).rounded(12).bg(accent.alpha(0.12)).center().children(|ui| {
                        ui.row().w(42).h(42).rounded(8).border(1, accent.alpha(0.4)).center().children(|ui| {
                            ui.icon(if running { IconName::Zap } else { IconName::Power }).size(20).text_color(if running { color } else { TEXT_MUTED });
                        });
                    });
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(super::i18n::tr(match t.state.as_str() {
                            "connected" => "Connected",
                            "starting" => "Connecting…",
                            "reconnecting" => "Reconnecting…",
                            "stopping" => "Disconnecting…",
                            "error" => "Connection failed",
                            _ => "Not connected",
                        }))
                        .text_size(20)
                        .font_extrabold();
                        if t.state == "connected" {
                            hint(ui, format_args!("{} · {}", super::i18n::tr("Protection is on"), mode_label(t.mode.unwrap_or(mode))));
                            if let Some(notice) = &t.notice {
                                ui.text(super::i18n::tr_dynamic(notice)).text_sm().text_color(GREEN);
                            }
                        } else if t.state == "starting" {
                            hint(ui, format_args!("{} {} {}", super::i18n::tr("Step"), t.progress_step.max(1), super::i18n::tr("of 4")));
                        } else if t.state == "reconnecting" {
                            hint(ui, super::i18n::tr("The previous connection is not responding. Picking the best server."));
                        } else if t.state == "disconnected" || t.state.is_empty() {
                            hint(ui, super::i18n::tr("Your traffic is not protected."));
                        }
                        match (snap.settings.routing_mode, active) {
                            (RoutingMode::Direct, _) => hint(ui, super::i18n::tr("Direct mode does not use a proxy server.")),
                            (_, Some(p)) => {
                                ui.row().gap(6).items_center().children(|ui| {
                                    ui.text(&p.name).text_color(TEXT_MUTED).truncate();
                                    ui.text(super::i18n::tr("·")).text_color(TEXT_FAINT);
                                    ui.text(format_args!("{}:{}", p.server, p.port)).mono().text_sm().text_color(TEXT_MUTED).truncate();
                                });
                            }
                            (_, None) => hint(ui, super::i18n::tr("Choose a server below, then connect.")),
                        }
                    });
                    let label = if t.state == "starting" { "Cancel" } else if t.state == "error" { "Try again" } else if running { "Disconnect" } else { "Connect" };
                    let button = ui.button(label).icon(IconName::Power).large();
                    let button = if running { button.danger() } else { button.primary() };
                    let clicked = button
                        .loading(self.is_busy("tunnel"))
                        .disabled(t.state == "stopping" || (!running && !can_connect))
                        .clicked();
                    if clicked {
                        self.toggle_tunnel(running);
                    }
                    if t.state == "connected" {
                        if snap.settings.routing_mode != RoutingMode::Direct {
                            if let Some(id) = t.profile_id.clone() {
                            if ui.button(super::i18n::tr("Reconnect")).icon(IconName::Refresh).outline().clicked() {
                                self.switch_server(id);
                            }
                            }
                            if ui.button(super::i18n::tr("Change server")).icon(IconName::Server).outline().clicked() {
                                self.page = super::Page::Servers;
                            }
                        }
                    } else if !running && snap.settings.routing_mode != RoutingMode::Direct && ui.button(super::i18n::tr("Change server")).icon(IconName::Server).outline().clicked() {
                        self.page = super::Page::Servers;
                    }
                    });

                divider(ui);

                if t.state == "starting" || t.state == "error" {
                    let steps = ["Start sing-box core", "Create TUN adapter", "Apply routing rules", "Verify server connection"];
                    ui.column().w_fill().gap(6).children(|ui| {
                        for (i, label) in steps.iter().enumerate() {
                            let step = i as u8 + 1;
                            let failed = t.failed_step == Some(step);
                            let done = t.state == "error" && step < t.failed_step.unwrap_or(0) || t.state == "starting" && step < t.progress_step;
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.icon(if failed { IconName::Warning } else if done { IconName::Check } else if t.state == "starting" && step == t.progress_step { IconName::Refresh } else { IconName::Circle })
                                    .size(14).text_color(if failed { RED } else if done { GREEN } else if t.state == "starting" && step == t.progress_step { kit::PRIMARY_HOVER } else { TEXT_FAINT });
                                ui.text(super::i18n::tr(label)).text_sm().text_color(if failed { RED } else if done || t.state == "starting" && step == t.progress_step { kit::TEXT } else { TEXT_MUTED });
                            });
                        }
                        if let Some(error) = &t.error {
                            ui.text(super::i18n::tr_dynamic(error)).text_sm().text_color(RED);
                        }
                    });
                    divider(ui);
                }

                if t.state == "reconnecting" {
                    let winner = t.profile_id.as_deref();
                    let mut candidates: Vec<_> = snap.profiles.iter().filter(|p| !snap.removed_profiles.contains(&p.id)).collect();
                    candidates.sort_by_key(|p| {
                        if winner == Some(p.id.as_str()) { (0u8, 0u64) }
                        else { (1u8, self.latency.get(&p.id).and_then(|v| v.as_ref().ok()).copied().unwrap_or(u64::MAX)) }
                    });
                    panel(ui).children(|ui| {
                        hint(ui, super::i18n::tr("Candidate servers"));
                        for p in candidates.iter().take(3) {
                            let selected = winner == Some(p.id.as_str());
                            ui.row().w_fill().gap(10).p(8).items_center().bg(if selected { kit::SURFACE_2 } else { kit::SURFACE }).border(1, if selected { kit::PRIMARY } else { kit::BORDER }).rounded(8).children(|ui| {
                                ui.text(&p.name).w_fill().truncate();
                                match self.latency.get(&p.id) {
                                    Some(Ok(ms)) => { ui.text(format_args!("{ms} ms")).mono().text_sm().text_color(delay_color(*ms)); }
                                    Some(Err(_)) => { ui.text(super::i18n::tr("No response")).text_sm().text_color(RED); }
                                    None => { ui.text(super::i18n::tr("Testing…")).text_sm().text_color(TEXT_MUTED); }
                                }
                                if selected { tag(ui, super::i18n::tr("Recommended"), kit::PRIMARY); }
                            });
                        }
                    });
                }

                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    let mut chosen = mode;
                    let mut changed = false;
                    ui.row().disabled(running).children(|ui| {
                        changed = ui.segmented(&mut chosen).aria_label(super::i18n::tr("Mode")).children(|g| {
                            g.item(Mode::Vpn, super::i18n::tr("VPN")).icon(IconName::Shield);
                            g.item(Mode::Gaming, super::i18n::tr("Gaming")).icon(IconName::Play);
                            g.item(Mode::Proxy, super::i18n::tr("Proxy")).icon(IconName::Link);
                        });
                    });
                    if changed && chosen != mode && self.update_settings(|s| s.mode = chosen) && chosen == Mode::Gaming {
                        self.load_programs();
                    }
                    ui.text(match mode {
                        Mode::Vpn => "Every program on this PC: Iranian destinations direct, everything else through the proxy.",
                        Mode::Gaming => "Like VPN, but the games below bypass LoneShield and connect directly.",
                        Mode::Proxy => "No system-wide tunnel: a local SOCKS5/HTTP proxy for the apps you point at it.",
                    })
                    .text_sm()
                    .text_color(TEXT_MUTED)
                    .w_fill();
                });

                if snap.settings.routing_mode == RoutingMode::Direct {
                    inset(ui).children(|ui| hint(ui, super::i18n::tr("Direct mode does not use a proxy server.")));
                } else {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    let mut options: Vec<(String, String)> = vec![(String::new(), "Choose a server".into())];
                    options.extend(snap.profiles.iter().map(|p| (p.id.clone(), format!("{}  ·  {}  ·  {}:{}", p.name, p.protocol.as_str(), p.server, p.port))));
                    let mut selected = snap.active.clone().unwrap_or_default();
                    ui.column().w_fill().max_w(440).children(|ui| {
                        if ui.select(&mut selected, &options).w_fill().disabled(running).changed() {
                            let ctx = self.ctx.clone();
                            let id = if selected.is_empty() { None } else { Some(selected.clone()) };
                            self.run(async move { commands::set_active_profile(&ctx, id).await });
                        }
                    });
                    if running {
                        hint(ui, "Disconnect to change the server or the mode");
                    }
                });
                }

                match mode {
                    Mode::Proxy => {
                        let address = format!("127.0.0.1:{}", snap.settings.proxy_port);
                        inset(ui).children(|ui| {
                            ui.row().w_fill().gap(12).items_center().children(|ui| {
                                ui.column().w_fill().gap(2).children(|ui| {
                                    ui.row().gap(6).items_center().children(|ui| {
                                        ui.text(super::i18n::tr("SOCKS5 and HTTP proxy at"));
                                        ui.text(&address).mono().font_semibold();
                                    });
                                    hint(ui, if running {
                                        "Running. Point any app's proxy settings here."
                                    } else {
                                        "Opens when you connect. Change the port in Settings."
                                    });
                                });
                                if ui.button(super::i18n::tr("Copy")).icon(IconName::Copy).small().outline().clicked() {
                                    ui.copy_text(address.clone());
                                    self.toast_ok("Proxy address copied");
                                }
                            });
                        });
                    }
                    Mode::Gaming => self.games_panel(ui, snap, running),
                    Mode::Vpn => {}
                }
            });
        });
    }

    fn failover_card(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        panel(ui).children(|ui| {
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.text(super::i18n::tr("Automatic failover")).font_semibold();
                    hint(ui, super::i18n::tr("Switch to a reachable server after the chosen number of failed checks."));
                });
                let mut enabled = snap.settings.auto_failover;
                let label = if enabled { "On" } else { "Off" };
                if ui.switch(&mut enabled, super::i18n::tr(label)).changed() {
                    self.update_settings(|s| s.auto_failover = enabled);
                }
            });
        });
    }

    /// Server groups in use: which server each uses now, its health, and recent switches.
    fn routing_card(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let live = self.ctx.groups.snapshot();
        let warnings = self.ctx.tunnel.trace.lock().unwrap().as_ref().map(|t| t.warnings.clone()).unwrap_or_default();
        if live.is_empty() && warnings.is_empty() {
            return;
        }
        let events = self.ctx.groups.events();
        let mut open = false;
        panel(ui).children(|ui| {
            ui.row().w_fill().justify_between().items_center().children(|ui| {
                ui.text(super::i18n::tr("Server groups")).text_size(16).font_bold();
                if ui.button(super::i18n::tr("Manage")).small().ghost().clicked() {
                    open = true;
                }
            });
            for g in &live {
                let active = g.members.iter().find(|m| m.tag == g.active);
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    dot(ui, match active.map(|m| (m.last_ms, m.fail_streak)) {
                        Some((Some(_), 0)) => GREEN,
                        Some((None, _)) | Some((_, 1..)) => RED,
                        _ => TEXT_FAINT,
                    }, 8.0);
                    ui.text(&g.name).font_semibold().w(160).truncate();
                    ui.text(active.map(|m| snap.server_name(&m.server_id)).unwrap_or_else(|| g.active.clone())).w_fill().truncate();
                    match active.and_then(|m| m.last_ms) {
                        Some(ms) => drop(ui.text(format_args!("{ms} ms")).mono().text_sm().text_color(delay_color(ms as u64))),
                        None => hint(ui, if active.map(|m| m.checked_at.is_some()).unwrap_or(false) { "no answer" } else { "checking…" }),
                    }
                    tag_neutral(ui, g.strategy.label());
                });
            }
            for e in events.iter().take(3) {
                hint(ui, format_args!("{}  {}: {} → {} ({})", clock(e.ts), e.group, e.from, e.to, e.reason));
            }
            for w in &warnings {
                ui.text(w).text_sm().text_color(AMBER);
            }
        });
        if open {
            self.page = super::Page::Groups;
        }
    }

    fn applications_card(&mut self, ui: &mut Ui<'_>, snap: &Snap, running: bool) {
        let t = &snap.tunnel;
        let mut action: Option<(String, Option<RouteAction>)> = None;
        let mut site_action: Option<(String, String, Option<RouteAction>)> = None;
        let mut toggle_sites: Option<String> = None;
        panel(ui).children(|ui| {
            card_title(ui, "Applications", running.then_some(format!("{} active", t.apps.len())).as_deref());
            if !running {
                ui.empty(super::i18n::tr("Not connected")).icon(IconName::Monitor).description(super::i18n::tr("Connect to see which programs use the tunnel and which route they take."));
                return;
            }
            if t.apps.is_empty() {
                hint(ui, "No application traffic yet.");
                return;
            }
            let columns = [
                TableColumn::new(super::i18n::tr("Program")).w_fill(),
                TableColumn::new(super::i18n::tr("Route")).w(72),
                TableColumn::new(super::i18n::tr("Direct / Proxy")).w(104),
                TableColumn::new(super::i18n::tr("Upload")).w(72),
                TableColumn::new(super::i18n::tr("Download")).w(76),
                TableColumn::new(super::i18n::tr("Sites")).w(98),
                TableColumn::new(super::i18n::tr("Rule")).w(188),
            ];
            let rules = &snap.rules;
            let expanded = self.expanded_app.clone();
            let height = kit::table_height(ui, t.apps.len());
            ui.table(&columns, t.apps.len()).h(height).show(|row, i| {
                let a = &t.apps[i];
                row.text(&a.name).font_semibold();
                row.cell(|ui| route_tag(ui, &a.route));
                row.text(format_args!("{} / {}", a.direct, a.proxy)).mono().text_sm().text_color(TEXT_MUTED);
                row.text(format_bytes(a.up)).mono().text_sm();
                row.text(format_bytes(a.down)).mono().text_sm();
                row.cell(|ui| {
                    if a.hosts.is_empty() {
                        ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT);
                        return;
                    }
                    let open = expanded.as_deref() == Some(a.name.as_str());
                    let b = ui
                        .button(format_args!("Sites ({})", a.hosts.len()))
                        .icon_end(if open { IconName::ChevronUp } else { IconName::ChevronDown })
                        .small()
                        .tooltip(super::i18n::tr("Show the sites this program reaches"));
                    let b = if open { b.outline() } else { b.ghost() };
                    if b.clicked() {
                        toggle_sites = Some(a.name.clone());
                    }
                });
                row.cell(|ui| {
                    if a.name == "Unknown" {
                        ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT);
                        return;
                    }
                    let existing = rules.iter().find(|r| r.kind == RuleKind::ProcessName && r.value == a.name.to_lowercase());
                    ui.row().gap(6).items_center().children(|ui| match existing {
                        Some(r) => {
                            tag(ui, if r.action == RouteAction::Direct { "Always direct" } else { "Always proxy" }, if r.action == RouteAction::Direct { DIRECT } else { PROXY });
                            if ui.button(super::i18n::tr("Reset")).small().ghost().clicked() {
                                action = Some((a.name.clone(), None));
                            }
                        }
                        None => {
                            if ui.button(super::i18n::tr("Always direct")).small().ghost().clicked() {
                                action = Some((a.name.clone(), Some(RouteAction::Direct)));
                            }
                            if ui.button(super::i18n::tr("Always proxy")).small().ghost().clicked() {
                                action = Some((a.name.clone(), Some(RouteAction::Proxy)));
                            }
                        }
                    });
                });
            });

            // Sites of the opened program, each with its own route for this program only.
            if let Some(app) = self.expanded_app.as_ref().and_then(|n| t.apps.iter().find(|a| &a.name == n)) {
                ui.row().w_fill().pl(24).children(|ui| {
                    inset(ui).children(|ui| {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            icon_tile(ui, IconName::Globe, DIRECT, 28.0);
                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.text(format_args!("Sites used by {}", app.name)).font_semibold();
                                hint(ui, format_args!("Actions here apply only to this site inside {}.", app.name));
                            });
                            if ui.button(super::i18n::tr("Close")).icon(IconName::Close).ghost().small().clicked() {
                                toggle_sites = Some(app.name.clone());
                            }
                        });
                        let site_columns = [
                            TableColumn::new(super::i18n::tr("Site")).w_fill(),
                            TableColumn::new(super::i18n::tr("Route")).w(76),
                            TableColumn::new(super::i18n::tr("Open")).w(56),
                            TableColumn::new(super::i18n::tr("Download")).w(86),
                            TableColumn::new(super::i18n::tr("Rule for this program")).w(212),
                        ];
                        let height = kit::table_height(ui, app.hosts.len());
                        ui.table(&site_columns, app.hosts.len()).h(height).show(|row, i| {
                            let h = &app.hosts[i];
                            row.text(&h.host).mono().text_sm();
                            row.cell(|ui| route_tag(ui, if h.route == "DIRECT" { "DIRECT" } else { "PROXY" }));
                            row.text(if h.open > 0 { h.open.to_string() } else { "—".into() }).mono().text_sm().text_color(TEXT_MUTED);
                            row.text(format_bytes(h.down)).mono().text_sm();
                            row.cell(|ui| {
                                if h.host == "unknown" {
                                    ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT);
                                    return;
                                }
                                let (_, value) = site_rule(&h.host);
                                let existing = rules.iter().find(|r| r.program.as_deref() == Some(app.name.as_str()) && r.value == value);
                                ui.row().gap(6).items_center().children(|ui| match existing {
                                    Some(r) => {
                                        tag(ui, if r.action == RouteAction::Direct { "Always direct" } else { "Always proxy" }, if r.action == RouteAction::Direct { DIRECT } else { PROXY });
                                        if ui.button(super::i18n::tr("Reset")).small().ghost().clicked() {
                                            site_action = Some((app.name.clone(), h.host.clone(), None));
                                        }
                                    }
                                    None => {
                                        if ui.button(super::i18n::tr("Direct")).small().ghost().clicked() {
                                            site_action = Some((app.name.clone(), h.host.clone(), Some(RouteAction::Direct)));
                                        }
                                        if ui.button(super::i18n::tr("Proxy")).small().ghost().clicked() {
                                            site_action = Some((app.name.clone(), h.host.clone(), Some(RouteAction::Proxy)));
                                        }
                                    }
                                });
                            });
                        });
                    });
                });
            }
        });
        if let Some(name) = toggle_sites {
            self.expanded_app = if self.expanded_app.as_deref() == Some(name.as_str()) { None } else { Some(name) };
        }
        if let Some((name, act)) = action {
            let mut rules: Vec<CustomRule> = snap
                .rules
                .iter()
                .filter(|r| !(r.kind == RuleKind::ProcessName && r.value == name.to_lowercase()))
                .cloned()
                .collect();
            if let Some(act) = act {
                rules.push(CustomRule { id: String::new(), kind: RuleKind::ProcessName, value: name.clone(), action: act, enabled: true, program: None, via: None });
            }
            let ctx = self.ctx.clone();
            if self.run(async move { commands::save_rules(&ctx, rules).await }).is_some() {
                self.toast_ok(if act.is_some() { "Rule saved. It applies on the next connect." } else { "Rule removed" });
            }
        }
        if let Some((program, host, act)) = site_action {
            let (kind, value) = site_rule(&host);
            let mut rules: Vec<CustomRule> = snap
                .rules
                .iter()
                .filter(|r| !(r.program.as_deref() == Some(program.as_str()) && r.value == value))
                .cloned()
                .collect();
            if let Some(act) = act {
                rules.push(CustomRule { id: String::new(), kind, value: value.clone(), action: act, enabled: true, program: Some(program.clone()), via: None });
            }
            let ctx = self.ctx.clone();
            if self.run(async move { commands::save_rules(&ctx, rules).await }).is_some() {
                self.toast_ok(match act {
                    Some(RouteAction::Direct) => format!("{value} goes direct in {program} from the next connect"),
                    Some(RouteAction::Proxy) => format!("{value} goes through the proxy in {program} from the next connect"),
                    None => format!("Rule for {value} in {program} removed"),
                });
            }
        }
    }

    // ---------------------------------------------------------------- gaming mode

    /// The games that bypass LoneShield in Gaming mode, with add and remove.
    fn games_panel(&mut self, ui: &mut Ui<'_>, snap: &Snap, running: bool) {
        let games = snap.settings.games.clone();
        let mut remove = None;
        let mut open = false;
        inset(ui).children(|ui| {
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(super::i18n::tr("Games that bypass LoneShield")).font_semibold();
                    hint(ui, "Their traffic and DNS leave unchanged, so a game booster or gaming DNS keeps working.");
                });
                if ui.button(super::i18n::tr("Add game")).icon(IconName::Plus).small().outline().disabled(running).clicked() {
                    open = true;
                }
            });
            if games.is_empty() {
                hint(ui, "No games yet. Add the game you play, or pick it while it runs.");
            } else {
                ui.flow().w_fill().gap(8).children(|ui| {
                    for g in &games {
                        ui.key(g, |ui| {
                            ui.row().gap(2).pl(10).pr(2).h(26).bg(kit::MUTED).rounded(8).items_center().children(|ui| {
                                ui.text(g).mono().text_sm();
                                if ui.button(super::i18n::tr("Remove")).icon(IconName::Close).icon_only().small().ghost().disabled(running).tooltip(super::i18n::tr("Remove")).clicked() {
                                    remove = Some(g.clone());
                                }
                            });
                        });
                    }
                });
            }
            if running {
                hint(ui, "Changes to the list apply on the next connect.");
            }
        });
        if open {
            self.game_input.clear();
            self.load_programs();
            ui.open_dialog("add-game");
        }
        if let Some(g) = remove {
            self.update_settings(|s| s.games.retain(|x| x != &g));
        }
    }

    /// Choose a game: from the programs running now, from an .exe file, or by name.
    fn add_game_dialog(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let mut add: Option<String> = None;
        let mut browse = false;
        let mut refresh = false;
        let loading = self.is_busy("programs");
        ui.dialog("add-game").title(super::i18n::tr("Add a game")).children(|ui| {
            hint(ui, "Pick the game while it runs, choose its .exe file, or type its name.");
            ui.row().w_fill().justify_between().items_center().children(|ui| {
                ui.text(super::i18n::tr("Running now")).font_semibold();
                if ui.button(super::i18n::tr("Refresh")).icon(IconName::Refresh).small().ghost().loading(loading).clicked() {
                    refresh = true;
                }
            });
            let available: Vec<&String> = self.programs.iter().filter(|p| !snap.settings.games.contains(p)).collect();
            if available.is_empty() {
                hint(ui, if loading { "Looking for running programs…" } else { "No other programs with a window are running." });
            } else {
                // A list, not a scroll area: virtualised, and its height fits up to eight rows.
                let rows = available.len();
                let height = (rows.min(8) as f32) * 34.0;
                ui.list(rows).row_height(34).h(height).show(|ui, i| {
                    let p = available[i];
                    ui.row().w_fill().h_fill().gap(8).items_center().children(|ui| {
                        ui.text(p).mono().w_fill().truncate();
                        if ui.button(super::i18n::tr("Add")).small().clicked() {
                            add = Some(p.clone());
                        }
                    });
                });
            }
            divider(ui);
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.game_input).placeholder(super::i18n::tr("game.exe")).w_fill();
                if ui.button(super::i18n::tr("Add")).disabled(self.game_input.trim().is_empty()).clicked() {
                    add = Some(self.game_input.clone());
                }
                if ui.button(super::i18n::tr("Choose file…")).icon(IconName::FolderOpen).clicked() {
                    browse = true;
                }
            });
        });
        if refresh {
            self.load_programs();
        }
        if browse {
            ui.show_file_dialog("game-exe", cpui::FileDialog::open_file().title(super::i18n::tr("Choose the game")).filter(super::i18n::tr("Programs"), &["exe"]));
        }
        if let Some(path) = ui.file_dialog_result("game-exe").and_then(|p| p.first()).cloned() {
            add = Some(path.to_string_lossy().into_owned());
        }
        if let Some(name) = add {
            match crate::model::program_name(&name) {
                Ok(exe) if snap.settings.games.contains(&exe) => {}
                Ok(exe) => {
                    let added = exe.clone();
                    if self.update_settings(|s| s.games.push(added)) {
                        self.game_input.clear();
                        self.toast_ok(format!("{exe} will bypass LoneShield"));
                    }
                }
                Err(e) => self.toast_err(e),
            }
        }
    }

    // ---------------------------------------------------------------- servers

    pub(crate) fn add_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let text = self.add_input.trim().to_string();
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let url = lines.len() == 1 && url::Url::parse(lines[0]).ok().is_some_and(|url| matches!(url.scheme(), "http" | "https"));
        let report = if !url && !text.is_empty() { Some(crate::parse::parse_import_text(&text, None)) } else { None };
        let existing = |candidate: &crate::model::Profile| snap.profiles.iter().any(|p| {
            p.protocol == candidate.protocol && p.server.eq_ignore_ascii_case(&candidate.server) && p.port == candidate.port
                && p.uuid == candidate.uuid && p.password == candidate.password && p.method == candidate.method
        });
        let candidates: Vec<_> = report.as_ref().map(|r| r.profiles.iter().filter(|p| !existing(p)).collect()).unwrap_or_default();
        let duplicates = report.as_ref().map(|r| r.profiles.len().saturating_sub(candidates.len())).unwrap_or(0);
        let running_key = if self.is_busy("add-sub") { Some("add-sub") } else if self.is_busy("add-servers") { Some("add-servers") } else { None };
        let mut add_subscription = false;
        let mut add_servers = false;
        let mut go_back = false;
        let add_success = self.add_success.clone();

        kit::page(ui, 20.0, |ui| {
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                if ui.button(super::i18n::tr("Back to servers")).icon(IconName::ChevronLeft).ghost().clicked() { go_back = true; }
            });
            kit::header(ui, "Add connection", "Add a subscription or one or more server links.", |_| {});
            if let Some(message) = &add_success {
                panel(ui).children(|ui| {
                    ui.alert(super::i18n::tr_dynamic(message)).success().title(super::i18n::tr("Added successfully"));
                    ui.row().gap(8).children(|ui| {
                        if ui.button(super::i18n::tr("Go to servers")).primary().clicked() { go_back = true; }
                        if ui.button(super::i18n::tr("Add another")).outline().clicked() { self.add_success = None; self.add_input.clear(); self.add_sub_name.clear(); self.add_auto_update = true; }
                    });
                });
            } else {
                panel(ui).children(|ui| {
                    card_title(ui, "Subscription URL or server link", None);
                    ui.text_input(&mut self.add_input).multiline(6).placeholder(super::i18n::tr("Paste a subscription URL or VLESS, VMess, Trojan or Shadowsocks link.")).w_fill();
                    if text.is_empty() {
                        hint(ui, super::i18n::tr("Paste a subscription URL or server links to preview before adding."));
                    } else if url {
                        let host = url::Url::parse(lines[0]).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
                        tag(ui, super::i18n::tr("Subscription"), kit::PRIMARY_HOVER);
                        ui.text(host).mono().text_sm().text_color(TEXT_MUTED);
                        ui.text_input(&mut self.add_sub_name).placeholder(subscription_default_name(snap)).w_fill();
                        ui.switch(&mut self.add_auto_update, super::i18n::tr("Auto-update subscriptions"));
                        hint(ui, format_args!("{} · {}", super::i18n::tr("Leave the name empty to use a language-aware default."), subscription_interval_label(snap.settings.subscription_refresh_interval)));
                        if snap.subscriptions.iter().any(|s| s.url.trim().eq_ignore_ascii_case(lines[0])) {
                            ui.text(super::i18n::tr("This subscription has already been added.")).text_sm().text_color(RED);
                        }
                    } else if let Some(report) = &report {
                        if candidates.is_empty() {
                            if duplicates > 0 { ui.text(super::i18n::tr("All links already added.")).text_sm().text_color(AMBER); }
                            else { ui.text(super::i18n::tr("This link isn't recognized. Add VLESS, VMess, Trojan, or Shadowsocks links.")).text_sm().text_color(AMBER); }
                        } else {
                            ui.text(format_args!("{} · {}", candidates.len(), super::i18n::tr("servers detected; added to Manual servers"))).font_semibold();
                            for p in candidates.iter().take(3) {
                                ui.row().w_fill().gap(8).items_center().children(|ui| {
                                    tag_neutral(ui, p.protocol.as_str());
                                    ui.text(&p.name).w_fill().truncate();
                                    ui.text(format_args!("{}:{}", p.server, p.port)).mono().text_sm().text_color(TEXT_MUTED);
                                });
                            }
                            if candidates.len() > 3 { hint(ui, format_args!("+ {} {}", candidates.len() - 3, super::i18n::tr("More"))); }
                            if duplicates > 0 { hint(ui, format_args!("{} {}", duplicates, super::i18n::tr("duplicates will be skipped"))); }
                            if !report.errors.is_empty() { hint(ui, super::i18n::tr("Some lines couldn't be parsed and will be skipped.")); }
                        }
                    } else {
                        ui.text(super::i18n::tr("This link isn't recognized.")).text_sm().text_color(AMBER);
                    }
                    ui.row().w_fill().justify_end().gap(8).children(|ui| {
                        if let Some(key) = running_key {
                            if ui.button(super::i18n::tr("Cancel")).ghost().clicked() { self.cancel(key); }
                        } else if ui.button(super::i18n::tr("Cancel")).ghost().clicked() { go_back = true; }
                        if url && !snap.subscriptions.iter().any(|s| s.url.trim().eq_ignore_ascii_case(lines[0])) {
                            if ui.button(super::i18n::tr("Add subscription")).primary().loading(self.is_busy("add-sub")).disabled(self.is_busy("add-sub")).clicked() { add_subscription = true; }
                        } else if !url && !candidates.is_empty() {
                            if ui.button(super::i18n::tr("Add servers")).primary().loading(self.is_busy("add-servers")).disabled(self.is_busy("add-servers")).clicked() { add_servers = true; }
                        }
                    });
                });
            }
        });

        if go_back {
            if let Some(key) = running_key { self.cancel(key); }
            self.page = super::Page::Servers;
        }
        if add_subscription {
            let ctx = self.ctx.clone();
            let (name, url, auto_update) = (self.add_sub_name.clone(), text.clone(), self.add_auto_update);
            self.spawn("add-sub", async move {
                let result = commands::add_subscription(&ctx, name, url, auto_update).await?;
                if result.added > 0 { Ok(Done::Added(format!("Subscription added with {} servers", result.added))) }
                else { Err(result.errors.first().cloned().unwrap_or_else(|| "No supported server in the subscription".into())) }
            });
        }
        if add_servers {
            let ctx = self.ctx.clone();
            self.spawn("add-servers", async move {
                let (summary, skipped) = commands::import_new_profiles(&ctx, text).await?;
                Ok(Done::Added(format!("Added {} servers · skipped {} duplicates", summary.added, skipped)))
            });
        }
    }

    pub(crate) fn servers(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let removed_active = snap.tunnel.profile_id.as_ref().is_some_and(|id| snap.removed_profiles.contains(id));
        let show_removed_warning = removed_active && !self.removed_warning_dismissed;
        kit::page(ui, 20.0, |ui| {
            let mut open_import = false;
            let mut test_all = false;
            let mut best = false;
            let mut update_all = false;
            let mut move_removed = false;
            let mut defer_removed = false;
            let busy_tests = self.is_busy("tests");
            let busy_updates = self.busy.iter().any(|key| key == "sub-all" || key.starts_with("sub:"));
            kit::header(ui, "Servers", "Your proxy configurations. Relay delay measures a real request through each one.", |ui| {
                ui.text_input(&mut self.server_search).placeholder(super::i18n::tr("Search servers")).w(170);
                let add = ui.button(super::i18n::tr("Add")).icon(IconName::Plus);
                let add = if show_removed_warning { add.outline() } else { add.primary() };
                if add.clicked() {
                    open_import = true;
                }
                if ui.button(super::i18n::tr(if busy_updates { "Updating…" } else { "Update all" })).icon(IconName::Refresh).outline().loading(busy_updates).disabled(busy_updates || snap.subscriptions.is_empty()).clicked() {
                    update_all = true;
                }
                if ui.button(super::i18n::tr("Test all")).icon(IconName::Timer).outline().loading(busy_tests).disabled(snap.profiles.is_empty()).clicked() {
                    test_all = true;
                }
                if ui.button(super::i18n::tr("Use fastest")).icon(IconName::Zap).outline().disabled(running || snap.profiles.is_empty() || busy_tests).clicked() {
                    best = true;
                }
            });
            let query = self.server_search.trim().to_ascii_lowercase();
            let profiles: Vec<_> = snap.profiles.iter().filter(|p| {
                query.is_empty()
                    || p.name.to_ascii_lowercase().contains(&query)
                    || p.server.to_ascii_lowercase().contains(&query)
                    || p.protocol.as_str().to_ascii_lowercase().contains(&query)
            }).collect();
            if !removed_active { self.removed_warning_dismissed = false; }
            if show_removed_warning {
                panel(ui).children(|ui| {
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.icon(IconName::Warning).text_color(AMBER);
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text(super::i18n::tr("The active server was removed from its subscription.")).font_semibold();
                            hint(ui, super::i18n::tr("Your current connection will keep running until you switch or disconnect."));
                        });
                        if ui.button(super::i18n::tr("Move to fastest server")).icon(IconName::Zap).primary().clicked() { move_removed = true; }
                        if ui.button(super::i18n::tr("Later")).ghost().small().clicked() { defer_removed = true; }
                    });
                });
            }
            if open_import {
                self.page = super::Page::Add;
            }
            if update_all {
                let ctx = self.ctx.clone();
                self.spawn("sub-all", async move {
                    let (ok, failed) = commands::refresh_all_subscriptions(&ctx).await?;
                    Ok(Done::Toast(format!("Subscription update finished: {ok} updated, {failed} failed")))
                });
            }
            if move_removed {
                if let Some((id, _, _)) = crate::features::recommended(&self.ctx) {
                    self.switch_server(id);
                } else {
                    self.toast_err("No tested replacement server is available yet.");
                }
            }
            if defer_removed { self.removed_warning_dismissed = true; }
            if test_all {
                let ctx = self.ctx.clone();
                self.spawn("tests", async move { commands::test_all_profiles(&ctx).await.map(Done::Latencies) });
            }
            if best {
                let ctx = self.ctx.clone();
                self.spawn("tests", async move { commands::select_best_profile(&ctx).await.map(Done::Best) });
            }

            panel(ui).children(|ui| {
                let count = format!("{} of {} servers", profiles.len(), snap.profiles.len());
                let count = super::i18n::tr_dynamic(&count);
                card_title(ui, "All servers", Some(&count));
                if profiles.is_empty() {
                    if !query.is_empty() {
                        ui.empty(super::i18n::tr("No matching servers")).icon(IconName::Search);
                        return;
                    }
                    ui.empty(super::i18n::tr("No servers yet")).icon(IconName::Server).description(super::i18n::tr("Import share links, a V2Ray JSON file or a subscription."));
                    return;
                }
                let columns = [
                    TableColumn::new(super::i18n::tr("Name")).w_fill(),
                    TableColumn::new(super::i18n::tr("Source")).w(104),
                    TableColumn::new(super::i18n::tr("Protocol")).w(108),
                    TableColumn::new(super::i18n::tr("Address")).w(180),
                    TableColumn::new(super::i18n::tr("Relay delay")).w(96),
                    TableColumn::new(super::i18n::tr("")).w(186),
                ];
                let mut use_id = None;
                let mut test_id = None;
                let mut edit = None;
                let mut delete = None;
                let latency = &self.latency;
                let busy = &self.busy;
                let height = kit::table_height(ui, profiles.len());
                ui.table(&columns, profiles.len()).h(height).show(|row, i| {
                    let p = profiles[i];
                    let is_active = snap.active.as_deref() == Some(p.id.as_str());
                    row.cell(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            let source = if p.subscription_id.is_some() { "From a subscription" } else { "Added by hand" };
                            let name = ui.text(&p.name).truncate().w_fill().tooltip(source);
                            if is_active {
                                drop(name.font_semibold());
                                tag(ui, super::i18n::tr("Active"), GREEN);
                                if snap.removed_profiles.contains(&p.id) { tag(ui, super::i18n::tr("Removed"), AMBER); }
                            }
                        });
                    });
                    row.cell(|ui| tag_neutral(ui, super::i18n::tr(if p.subscription_id.is_some() { "Subscription" } else { "Manual" })));
                    row.cell(|ui| tag_neutral(ui, p.protocol.as_str()));
                    row.text(format_args!("{}:{}", p.server, p.port)).mono().text_sm().text_color(TEXT_MUTED).truncate();
                    row.cell(|ui| match latency.get(&p.id) {
                        Some(Ok(ms)) => {
                            ui.text(format_args!("{ms} ms")).mono().text_sm().font_semibold().text_color(delay_color(*ms));
                        }
                        Some(Err(e)) => {
                            ui.text(super::i18n::tr("failed")).text_sm().text_color(RED).tooltip(e.as_str());
                        }
                        None => {
                            ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT);
                        }
                    });
                    row.cell(|ui| {
                        ui.row().gap(4).items_center().children(|ui| {
                            if ui.button(super::i18n::tr("Use")).small().outline().disabled(is_active).clicked() {
                                use_id = Some(p.id.clone());
                            }
                            if ui.button(super::i18n::tr("Test")).small().ghost().loading(busy.contains(&format!("test:{}", p.id))).clicked() {
                                test_id = Some(p.id.clone());
                            }
                            let more = ui.button(super::i18n::tr("More")).icon_end(IconName::ChevronDown).small().ghost().response();
                            let locked = running && is_active;
                            ui.dropdown_menu(&more).children(|ui| {
                                if ui.menu_item("Edit").icon(IconName::Edit).disabled(locked).clicked() {
                                    edit = Some(p.clone());
                                }
                                ui.menu_separator();
                                if ui.menu_item("Delete").icon(IconName::Trash).danger().disabled(locked).clicked() {
                                    delete = Some(p.clone());
                                }
                            });
                        });
                    });
                });
                if let Some(id) = use_id {
                    let ctx = self.ctx.clone();
                    if running {
                        self.switch_server(id);
                    } else {
                        self.run(async move { commands::set_active_profile(&ctx, Some(id)).await });
                    }
                }
                if let Some(id) = test_id {
                    let ctx = self.ctx.clone();
                    let key = format!("test:{id}");
                    self.spawn(&key, async move {
                        let r = commands::test_profile(&ctx, id.clone()).await;
                        Ok(Done::Latency(id, r))
                    });
                }
                if let Some(p) = edit {
                    self.edit = Some(p);
                    ui.open_dialog("edit");
                }
                if let Some(p) = delete {
                    self.pending_delete = Some(p);
                    ui.open_dialog("delete");
                }
            });

            self.subscriptions_card(ui, snap, running);
            self.import_dialog(ui);
            self.edit_dialog(ui);

            let name = self.pending_delete.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            let confirmed = ui
                .alert_dialog("delete", format_args!("Delete \"{name}\"?"))
                .description(super::i18n::tr("The server is removed from LoneShield. This cannot be undone."))
                .confirm(super::i18n::tr("Delete"))
                .danger()
                .confirmed();
            if confirmed {
                if let Some(p) = self.pending_delete.take() {
                    let ctx = self.ctx.clone();
                    if self.run(async move { commands::delete_profile(&ctx, p.id).await }).is_some() {
                        self.toast_ok("Server deleted");
                    }
                }
            }
        });
    }

    fn subscriptions_card(&mut self, ui: &mut Ui<'_>, snap: &Snap, running: bool) {
        panel(ui).children(|ui| {
            card_title(ui, "Subscriptions", Some(&format!("Refresh interval: {}", subscription_interval_label(snap.settings.subscription_refresh_interval))));
            let adding = self.is_busy("sub-add");
            let mut add = false;
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.sub_name).placeholder(super::i18n::tr("Name")).w(180);
                ui.text_input(&mut self.sub_url).placeholder(super::i18n::tr("https://provider.example/sub")).w_fill();
                if ui
                    .button("Add")
                    .icon(IconName::Plus)
                    .loading(adding)
                    .disabled(self.sub_name.trim().is_empty() || self.sub_url.trim().is_empty())
                    .clicked()
                {
                    add = true;
                }
            });
            if add {
                let ctx = self.ctx.clone();
                let (name, url) = (self.sub_name.clone(), self.sub_url.clone());
                self.sub_name.clear();
                self.sub_url.clear();
                self.spawn("sub-add", async move {
                    let r = commands::add_subscription(&ctx, name, url, true).await?;
                    if r.added > 0 {
                        Ok(Done::Toast(format!("Subscription added with {} servers", r.added)))
                    } else {
                        Err(r.errors.first().cloned().unwrap_or_else(|| "No supported server in the subscription".into()))
                    }
                });
            }
            if snap.subscriptions.is_empty() {
                hint(ui, "No subscriptions yet.");
                return;
            }
            let columns = [
                TableColumn::new(super::i18n::tr("Name")).w_fill(),
                TableColumn::new(super::i18n::tr("Servers")).w(80),
                TableColumn::new(super::i18n::tr("Updated")).w(140),
                TableColumn::new(super::i18n::tr("Status")).w(84),
                TableColumn::new(super::i18n::tr("")).w(160),
            ];
            let mut refresh = None;
            let mut remove = None;
            let mut rename_save: Option<(String, String)> = None;
            let mut rename_cancel = false;
            let busy = &self.busy;
            let height = kit::table_height(ui, snap.subscriptions.len());
            ui.table(&columns, snap.subscriptions.len()).h(height).show(|row, i| {
                let s = &snap.subscriptions[i];
                let display_name = subscription_display_name(snap, s);
                row.cell(|ui| {
                    if self.subscription_rename_id.as_deref() == Some(s.id.as_str()) {
                        ui.row().w_fill().gap(4).items_center().children(|ui| {
                            ui.text_input(&mut self.subscription_rename_name).w_fill();
                            if ui.button(super::i18n::tr("Save")).icon(IconName::Check).small().ghost().clicked() {
                                rename_save = Some((s.id.clone(), self.subscription_rename_name.clone()));
                            }
                            if ui.button(super::i18n::tr("Cancel")).icon(IconName::Close).small().ghost().clicked() { rename_cancel = true; }
                        });
                    } else {
                        ui.text(&display_name).font_semibold();
                    }
                });
                row.text(s.profile_count).mono().text_sm();
                row.text(format_time(s.last_updated)).mono().text_sm().text_color(TEXT_MUTED);
                row.cell(|ui| match &s.last_error {
                    Some(e) => {
                        let ((), r) = ui.row().children_with_response(|ui| tag(ui, "Error", RED));
                        ui.tooltip(&r, e.as_str());
                    }
                    None => tag(ui, "OK", GREEN),
                });
                row.cell(|ui| {
                    ui.row().gap(4).children(|ui| {
                        if self.subscription_rename_id.as_deref() != Some(s.id.as_str()) && ui.button(super::i18n::tr("Rename")).icon(IconName::Edit).small().ghost().disabled(running).clicked() {
                            self.subscription_rename_id = Some(s.id.clone());
                            self.subscription_rename_name = s.name.clone();
                        }
                        if ui.button(super::i18n::tr(if s.last_error.is_some() { "Try again" } else { "Refresh" })).small().outline().loading(busy.contains(&format!("sub:{}", s.id))).disabled(running).clicked() {
                            refresh = Some(s.id.clone());
                        }
                        if ui.button(super::i18n::tr("Remove")).small().ghost().disabled(running).clicked() {
                            remove = Some(s.id.clone());
                        }
                    });
                });
            });
            if rename_cancel {
                self.subscription_rename_id = None;
                self.subscription_rename_name.clear();
            }
            if let Some((id, name)) = rename_save {
                let ctx = self.ctx.clone();
                if self.run(async move { commands::rename_subscription(&ctx, id, name).await }).is_some() {
                    self.subscription_rename_id = None;
                    self.subscription_rename_name.clear();
                    self.toast_ok("Subscription renamed");
                }
            }
            if let Some(id) = refresh {
                let ctx = self.ctx.clone();
                let key = format!("sub:{id}");
                self.spawn(&key, async move {
                    let r = commands::refresh_subscription(&ctx, id).await?;
                    if r.errors.is_empty() {
                        let result = if r.added == 0 && r.removed == 0 { "No changes".to_string() } else { format!("Subscription updated: {} new · {} removed", r.added, r.removed) };
                        let result = if let Some(name) = r.active_switched_to {
                            format!("{result} · Active server switched to {name}")
                        } else if r.active_removed {
                            format!("{result} · Active server was removed; choose a replacement")
                        } else { result };
                        Ok(Done::Toast(result))
                    } else {
                        Err(r.errors.first().cloned().unwrap_or_else(|| "Refresh failed; existing servers kept".into()))
                    }
                });
            }
            if let Some(id) = remove {
                let ctx = self.ctx.clone();
                if self.run(async move { commands::remove_subscription(&ctx, id).await }).is_some() {
                    self.toast_ok("Subscription removed");
                }
            }
        });
    }

    fn import_dialog(&mut self, ui: &mut Ui<'_>) {
        let mut import = false;
        ui.dialog("import").title(super::i18n::tr("Import servers")).children(|ui| {
            hint(ui, "Paste vless://, vmess://, trojan:// or ss:// links, a V2Ray JSON document, or a base64 subscription body.");
            ui.text_input(&mut self.import_text).multiline(8).placeholder(super::i18n::tr("One link per line")).w_fill();
            for e in &self.import_errors {
                ui.text(e).text_sm().text_color(RED);
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button(super::i18n::tr("Import")).primary().disabled(self.import_text.trim().is_empty()).clicked() {
                    import = true;
                }
            });
        });
        if import {
            let ctx = self.ctx.clone();
            let text = self.import_text.clone();
            if let Some(r) = self.run(async move { commands::import_profiles(&ctx, text).await }) {
                self.import_errors = r.errors.clone();
                if r.added > 0 {
                    self.import_text.clear();
                    self.toast_ok(format!("Added {} servers", r.added));
                    if r.errors.is_empty() {
                        ui.close_dialog("import");
                    }
                }
            }
        }
    }

    fn edit_dialog(&mut self, ui: &mut Ui<'_>) {
        let mut save = false;
        let mut close = false;
        if let Some(p) = self.edit.as_mut() {
            ui.dialog("edit").title(format_args!("Edit {}", p.name)).children(|ui| {
                ui.field(super::i18n::tr("Name")).children(|ui| {
                    ui.text_input(&mut p.name).w_fill();
                });
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, "Server", |ui| {
                        ui.text_input(&mut p.server).w_fill();
                    });
                    field_w(ui, Some(140.0), "Port", |ui| {
                        ui.number_input(&mut p.port, 1..=65535).w_fill();
                    });
                });
                if matches!(p.protocol, crate::model::Protocol::Vless | crate::model::Protocol::Vmess) {
                    let mut uuid = p.uuid.clone().unwrap_or_default();
                    ui.field(super::i18n::tr("UUID")).children(|ui| {
                        ui.text_input(&mut uuid).w_fill();
                    });
                    p.uuid = Some(uuid);
                } else {
                    let mut password = p.password.clone().unwrap_or_default();
                    ui.field(super::i18n::tr("Password")).children(|ui| {
                        ui.text_input(&mut password).password().w_fill();
                    });
                    p.password = Some(password);
                }
                let transports = [
                    ("tcp".to_string(), "TCP"),
                    ("ws".to_string(), "WebSocket"),
                    ("grpc".to_string(), "gRPC"),
                    ("httpupgrade".to_string(), "HTTP upgrade"),
                    ("http".to_string(), "HTTP/2"),
                ];
                if p.transport.kind.is_empty() {
                    p.transport.kind = "tcp".into();
                }
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, Some(200.0), "Transport", |ui| {
                        ui.select(&mut p.transport.kind, &transports).w_fill();
                    });
                    let mut path = if p.transport.kind == "grpc" { p.transport.service_name.clone() } else { p.transport.path.clone() }.unwrap_or_default();
                    field_w(ui, None, if p.transport.kind == "grpc" { "Service name" } else { "Path" }, |ui| {
                        ui.text_input(&mut path).w_fill();
                    });
                    if p.transport.kind == "grpc" {
                        p.transport.service_name = Some(path).filter(|s| !s.is_empty());
                    } else {
                        p.transport.path = Some(path).filter(|s| !s.is_empty());
                    }
                });
                ui.switch(&mut p.tls.enabled, super::i18n::tr("TLS"));
                if p.tls.enabled {
                    let mut sni = p.tls.server_name.clone().unwrap_or_default();
                    ui.field(super::i18n::tr("SNI")).children(|ui| {
                        ui.text_input(&mut sni).w_fill();
                    });
                    p.tls.server_name = Some(sni).filter(|s| !s.is_empty());
                }
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button(super::i18n::tr("Cancel")).ghost().clicked() {
                        close = true;
                    }
                    if ui.button(super::i18n::tr("Save")).primary().clicked() {
                        save = true;
                    }
                });
            });
        }
        if close {
            self.edit = None;
            ui.close_dialog("edit");
        }
        if save {
            if let Some(p) = self.edit.clone() {
                let ctx = self.ctx.clone();
                if self.run(async move { commands::update_profile(&ctx, p).await }).is_some() {
                    self.edit = None;
                    ui.close_dialog("edit");
                    self.toast_ok("Server saved. Reconnect to apply.");
                }
            }
        }
    }

    // ---------------------------------------------------------------- rules

    pub(crate) fn rules(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let mut draft = self.rules_draft.clone().unwrap_or_else(|| snap.rules.clone());
        let mut dirty = self.rules_draft.is_some();

        kit::page(ui, 20.0, |ui| {
            kit::header(ui, "Rules", "Decide what goes direct and what goes through the proxy.", |_| {});

            panel(ui).children(|ui| {
                card_title(ui, "How traffic is routed", Some("Applies on the next connect"));
                for (mode, title, description) in [
                    (RoutingMode::Smart, "Smart (recommended)", "Iranian sites and services open directly at normal speed. The rest of the internet goes through your server."),
                    (RoutingMode::ViaServer, "All traffic via server", "Every site, including Iranian ones, goes through your server. Iranian sites may load slower or reject foreign IPs."),
                    (RoutingMode::Direct, "No server (direct)", "No traffic goes through the server and your internet works as usual. Useful for troubleshooting."),
                ] {
                    let selected = snap.settings.routing_mode == mode;
                    ui.row().w_fill().gap(10).p(10).items_center().bg(if selected { kit::SURFACE_2 } else { kit::SURFACE }).border(1, if selected { kit::PRIMARY } else { kit::BORDER }).rounded(8).children(|ui| {
                        if ui.button(super::i18n::tr(title)).icon(if selected { IconName::Check } else { IconName::Circle }).small().outline().clicked() {
                            self.update_settings(|s| s.routing_mode = mode);
                        }
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text(super::i18n::tr(title)).font_semibold();
                            hint(ui, super::i18n::tr(description));
                        });
                    });
                }
                hint(ui, match snap.settings.routing_mode {
                    RoutingMode::Smart => super::i18n::tr("Private and local traffic goes direct, Iranian domains and IP ranges go direct, custom rules apply in your selected order, and other traffic goes through the server."),
                    RoutingMode::ViaServer => super::i18n::tr("Local network destinations stay direct; all other traffic uses the selected server."),
                    RoutingMode::Direct => super::i18n::tr("All destinations go direct; the selected server is not used."),
                });
            });

            panel(ui).children(|ui| {
                card_title(ui, "Evaluation order", Some("First match wins"));
                let after = snap.settings.rule_priority == RulePriority::AfterIran;
                let steps: [(&str, Option<&str>); 5] = [
                    ("Private and local network addresses", Some("DIRECT")),
                    (if snap.settings.routing_mode == RoutingMode::Smart { if after { "Iranian domains" } else { "Your rules" } } else { "Custom rules" }, if snap.settings.routing_mode == RoutingMode::Smart && after { Some("DIRECT") } else { None }),
                    (if snap.settings.routing_mode == RoutingMode::Smart { if after { "Iranian IP ranges (IPv4 and IPv6)" } else { "Iranian domains" } } else { "Everything else" }, if snap.settings.routing_mode == RoutingMode::Smart { Some("DIRECT") } else { Some(if snap.settings.routing_mode == RoutingMode::Direct { "DIRECT" } else { "PROXY" }) }),
                    (if snap.settings.routing_mode == RoutingMode::Smart { if after { "Your rules" } else { "Iranian IP ranges (IPv4 and IPv6)" } } else { "" }, if snap.settings.routing_mode == RoutingMode::Smart && !after { Some("DIRECT") } else { None }),
                    (if snap.settings.routing_mode == RoutingMode::Smart { "Everything else" } else { "" }, Some(if snap.settings.routing_mode == RoutingMode::Direct { "DIRECT" } else { "PROXY" })),
                ];
                ui.column().w_fill().gap(8).children(|ui| {
                    for (i, (line, route)) in steps.iter().enumerate() {
                        if line.is_empty() { continue; }
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            ui.row().w(24).h(24).rounded(12).bg(kit::MUTED).center().children(|ui| {
                                ui.text(i + 1).text_sm().font_bold().text_color(TEXT_MUTED);
                            });
                            ui.text(*line).w_fill();
                            match route {
                                Some(r) => route_tag(ui, r),
                                None => tag_neutral(ui, "Yours"),
                            }
                        });
                    }
                });
                let mut priority = snap.settings.rule_priority.clone();
                let options = [(RulePriority::AfterIran, super::i18n::tr("Your rules run after the Iranian rules")), (RulePriority::BeforeIran, super::i18n::tr("Your rules run before the Iranian rules"))];
                ui.column().w(340).children(|ui| {
                    if ui.select(&mut priority, &options).w_fill().changed() {
                        self.update_settings(|s| s.rule_priority = priority.clone());
                    }
                });
            });

            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(format_args!("Custom rules ({})", draft.len())).text_size(16).font_bold();
                    ui.row().gap(6).children(|ui| {
                        if ui.button(super::i18n::tr("Copy as JSON")).ghost().small().icon(IconName::Copy).clicked() {
                            if let Ok(json) = crate::routing::export_rules(&draft) {
                                ui.copy_text(json);
                                self.toast_ok("Rules copied to the clipboard");
                            }
                        }
                        if ui.button(super::i18n::tr("Import")).ghost().small().icon(IconName::Download).clicked() {
                            ui.open_dialog("rules-import");
                        }
                    });
                });
                hint(ui, super::i18n::tr("Direct routes go straight to the internet; Via server uses your selected server."));
                let mut empty_rule_value = false;
                ui.row().w_fill().gap(8).children(|ui| {
                    let kinds = [
                        (RuleKind::DomainSuffix, kind_label(RuleKind::DomainSuffix)),
                        (RuleKind::Domain, kind_label(RuleKind::Domain)),
                        (RuleKind::Ip, kind_label(RuleKind::Ip)),
                        (RuleKind::Cidr, kind_label(RuleKind::Cidr)),
                        (RuleKind::ProcessName, kind_label(RuleKind::ProcessName)),
                    ];
                    ui.select(&mut self.new_rule_kind, &kinds).w(170);
                    let placeholder = match self.new_rule_kind {
                        RuleKind::ProcessName => "chrome.exe",
                        RuleKind::Cidr => "10.0.0.0/8",
                        RuleKind::Ip => "1.2.3.4",
                        _ => "example.com",
                    };
                    ui.text_input(&mut self.new_rule_value).placeholder(placeholder).w_fill();
                    let actions = [(RouteAction::Direct, super::i18n::tr("Direct")), (RouteAction::Proxy, super::i18n::tr("Via server"))];
                    ui.select(&mut self.new_rule_action, &actions).w(120);
                    if self.new_rule_action == RouteAction::Proxy {
                        let vias = super::advanced::via_options(snap);
                        ui.select(&mut self.new_rule_via, &vias).w(200).tooltip(super::i18n::tr("Which server carries it"));
                    }
                    if ui.button(super::i18n::tr("Add")).icon(IconName::Plus).outline().clicked() {
                        if self.new_rule_value.trim().is_empty() {
                            empty_rule_value = true;
                        } else {
                            draft.push(CustomRule {
                                id: String::new(),
                                kind: self.new_rule_kind,
                                value: self.new_rule_value.trim().to_string(),
                                action: self.new_rule_action,
                                enabled: true,
                                program: None,
                                via: self.new_rule_via.clone(),
                            });
                            self.new_rule_value.clear();
                            dirty = true;
                        }
                    }
                });
                if empty_rule_value { ui.text(super::i18n::tr("Enter a value.")).text_sm().text_color(AMBER); }
                if draft.is_empty() {
                    hint(ui, "No custom rules yet.");
                } else {
                    let columns = [
                        TableColumn::new(super::i18n::tr("Type")).w(140),
                        TableColumn::new(super::i18n::tr("Value")).w_fill(),
                        TableColumn::new(super::i18n::tr("Route")).w(80),
                        TableColumn::new(super::i18n::tr("Server")).w(190),
                        TableColumn::new(super::i18n::tr("On")).w(64),
                        TableColumn::new(super::i18n::tr("")).w(130),
                    ];
                    let mut remove = None;
                    let mut toggled = None;
                    let mut cycle_action = None;
                    let mut via_changed: Option<(usize, Option<crate::model::Via>)> = None;
                    let mut test: Option<(Option<String>, String)> = None;
                    let vias = super::advanced::via_options(snap);
                    let height = kit::table_height(ui, draft.len());
                    ui.table(&columns, draft.len()).h(height).show(|row, i| {
                        let r = &draft[i];
                        row.text(kind_label(r.kind)).text_sm().text_color(TEXT_MUTED);
                        row.cell(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(&r.value).mono().text_sm();
                                if let Some(p) = &r.program {
                                    ui.text(format_args!("in {p}")).text_sm().text_color(TEXT_MUTED);
                                }
                            });
                        });
                        row.cell(|ui| {
                            let label = if r.action == RouteAction::Direct { "Direct" } else { "Via server" };
                            if ui.button(super::i18n::tr(label)).small().outline().clicked() { cycle_action = Some(i); }
                        });
                        row.cell(|ui| {
                            if r.action == RouteAction::Direct {
                                ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT);
                            } else {
                                let mut via = r.via.clone();
                                if ui.select(&mut via, &vias).w_fill().changed() {
                                    via_changed = Some((i, via));
                                }
                            }
                        });
                        row.cell(|ui| {
                            let mut on = r.enabled;
                            if ui.switch(&mut on, super::i18n::tr("")).aria_label(super::i18n::tr("Enabled")).changed() {
                                toggled = Some((i, on));
                            }
                        });
                        row.cell(|ui| {
                            ui.row().gap(2).children(|ui| {
                                let testable = !matches!(r.kind, RuleKind::Cidr);
                                if ui.button(super::i18n::tr("Test")).small().ghost().disabled(!testable).tooltip(super::i18n::tr("Open the route simulator for what this rule names")).clicked() {
                                    test = Some(match r.kind {
                                        RuleKind::ProcessName => (Some(r.value.clone()), "example.com".to_string()),
                                        _ => (r.program.clone(), r.value.clone()),
                                    });
                                }
                                if ui.button(super::i18n::tr("Remove")).small().ghost().clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    });
                    if let Some((i, via)) = via_changed {
                        draft[i].via = via;
                        dirty = true;
                    }
                    if let Some((program, dest)) = test {
                        if dirty {
                            self.toast_err("Save your rule changes first: the simulator uses the saved rules");
                        } else {
                            self.open_simulator(program, Some(dest));
                        }
                    }
                    if let Some((i, on)) = toggled {
                        draft[i].enabled = on;
                        dirty = true;
                    }
                    if let Some(i) = cycle_action {
                        draft[i].action = if draft[i].action == RouteAction::Direct { RouteAction::Proxy } else { RouteAction::Direct };
                        if draft[i].action == RouteAction::Direct { draft[i].via = None; }
                        dirty = true;
                    }
                    if let Some(i) = remove {
                        draft.remove(i);
                        dirty = true;
                    }
                }
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    if dirty {
                        tag(ui, "Unsaved changes", AMBER);
                    } else {
                        hint(ui, if running { "Rules apply on the next connect." } else { "" });
                    }
                    ui.row().gap(8).children(|ui| {
                        if ui.button(super::i18n::tr("Discard")).ghost().disabled(!dirty).clicked() {
                            self.rules_draft = None;
                            dirty = false;
                            draft = snap.rules.clone();
                        }
                        if ui.button(super::i18n::tr("Save rules")).primary().disabled(!dirty).clicked() {
                            let ctx = self.ctx.clone();
                            let rules = draft.clone();
                            if let Some(saved) = self.run(async move { commands::save_rules(&ctx, rules).await }) {
                                draft = saved;
                                dirty = false;
                                self.rules_draft = None;
                                self.toast_ok("Rules saved. They apply on the next connect.");
                            }
                        }
                    });
                });
            });

            // Rule-set status
            let ds = &snap.dataset;
            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(super::i18n::tr("Iranian rule-set")).text_size(16).font_bold();
                    let updating = self.is_busy("dataset");
                    if ui.button(super::i18n::tr("Update now")).icon(IconName::Refresh).outline().loading(updating).disabled(running).clicked() {
                        let ctx = self.ctx.clone();
                        let app = self.app.clone();
                        self.spawn("dataset", async move {
                            commands::update_datasets(&ctx, app).await.map(|_| Done::Toast("Iranian rule-sets updated".into()))
                        });
                    }
                });
                ui.grid(180).w_fill().gap(12).children(|ui| {
                    for (label, value) in [
                        ("In use", ds.in_use.clone().unwrap_or_else(|| "none".into())),
                        ("Updated", format_time(ds.active.as_ref().map(|m| m.updated_at))),
                        ("Fallback", ds.previous.as_ref().map(|m| format_time(Some(m.updated_at))).unwrap_or_else(|| "none".into())),
                    ] {
                        inset(ui).gap(4).children(|ui| {
                            hint(ui, label);
                            ui.text(value).mono().text_sm().font_semibold();
                        });
                    }
                });
                if ds.in_use.is_none() {
                    ui.alert(super::i18n::tr("Connecting is blocked until a rule-set is available.")).warning();
                }
            });

            // Import rules dialog
            let mut import = false;
            ui.dialog("rules-import").title(super::i18n::tr("Import rules")).children(|ui| {
                hint(ui, "Paste a rules file exported from LoneShield.");
                ui.text_input(&mut self.rules_import).multiline(7).w_fill();
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(super::i18n::tr("Import")).primary().disabled(self.rules_import.trim().is_empty()).clicked() {
                        import = true;
                    }
                });
            });
            if import {
                let ctx = self.ctx.clone();
                let text = self.rules_import.clone();
                if let Some(n) = self.run(async move { commands::import_rules(&ctx, text).await }) {
                    self.rules_import.clear();
                    self.rules_draft = None;
                    dirty = false;
                    ui.close_dialog("rules-import");
                    self.toast_ok(format!("Imported {n} rules"));
                }
            }
        });

        self.rules_draft = if dirty { Some(draft) } else { None };
    }

    // ---------------------------------------------------------------- logs

    /// Log entries for the current filters, read at most once a second.
    fn log_entries(&mut self) -> Arc<Vec<crate::logs::LogEntry>> {
        if let Some((at, route, kind, entries)) = &self.logs_cache {
            if *route == self.log_route && *kind == self.log_kind && at.elapsed() < std::time::Duration::from_secs(1) {
                return entries.clone();
            }
        }
        let entries = Arc::new(self.ctx.logs.list(self.log_route, self.log_kind, 2000));
        self.logs_cache = Some((std::time::Instant::now(), self.log_route, self.log_kind, entries.clone()));
        entries
    }

    pub(crate) fn logs_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let entries = self.log_entries();
        let route_filter_on = self.log_kind == Some("connection") || self.log_kind.is_none();
        let list_w = kit::content_width(ui) - 2.0;
        ui.column().fill().px(kit::PAGE_PX).pt(30).pb(28).gap(16).children(|ui| {
            let mut clear = false;
            kit::header(ui, "Connection logs", "Every connection, the route it took and how long it lasted. Credentials never appear here.", |ui| {
                if ui.button(super::i18n::tr("Clear")).outline().icon(IconName::Trash).clicked() {
                    clear = true;
                }
            });
            if clear {
                self.ctx.logs.clear();
                self.logs_cache = None;
            }

            // Filters: what to show, then which route (routes only apply to connections).
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.segmented(&mut self.log_kind).children(|g| {
                    g.item(Some("connection"), super::i18n::tr("Connections"));
                    g.item(Some("system"), super::i18n::tr("App events"));
                    g.item(Some("singbox"), super::i18n::tr("Core output"));
                    g.item(None, super::i18n::tr("All"));
                });
                if route_filter_on {
                    ui.segmented(&mut self.log_route).children(|g| {
                        g.item(None, super::i18n::tr("Any route"));
                        g.item(Some("DIRECT"), super::i18n::tr("Direct"));
                        g.item(Some("PROXY"), super::i18n::tr("Proxy"));
                    });
                }
                ui.spacer();
                let active = entries.iter().filter(|e| e.status == "active").count();
                if active > 0 {
                    hint(ui, format_args!("{} entries  ·  {} open", entries.len(), active));
                } else {
                    hint(ui, format_args!("{} entries", entries.len()));
                }
            });

            if entries.is_empty() {
                let (title, text) = match self.log_kind {
                    Some("connection") => ("No connections yet", "Connections appear here while the tunnel runs."),
                    Some("singbox") => ("No core output", "Messages from sing-box appear here while the tunnel runs."),
                    _ => ("No entries", "Events appear here as LoneShield works."),
                };
                panel(ui).h_fill().center().children(|ui| {
                    ui.empty(super::i18n::tr_dynamic(&title)).icon(IconName::List).description(super::i18n::tr_dynamic(&text));
                });
                return;
            }

                ui.column().w_fill().h_fill().bg(SURFACE).border(1, kit::BORDER).rounded(12).overflow_hidden().children(|ui| {
                // Column headings, aligned with the row widths below.
                ui.row().w_fill().gap(12).px(16).h(36).items_center().bg(kit::INSET).children(|ui| {
                    for (label, w) in [("TIME", Some(70.0)), ("ROUTE", Some(64.0)), ("DESTINATION", None), ("PROTOCOL", Some(84.0)), ("DURATION", Some(72.0)), ("STATUS", Some(70.0))] {
                        let t = ui.text(label).text_sm().font_semibold().text_color(TEXT_MUTED);
                        match w {
                            Some(w) => drop(t.w(w)),
                            None => drop(t.w_fill()),
                        }
                    }
                });
                divider(ui);
                kit::hidden_bar(ui, |ui, extra| {
                    ui.list(entries.len()).row_height(36).w(list_w + extra).h_fill().show(|ui, i| {
                        let e = &entries[i];
                        ui.row().w_fill().h_fill().gap(12).pl(16).pr(16.0 + extra).items_center().children(|ui| {
                            ui.text(clock(e.ts)).mono().text_sm().text_color(TEXT_MUTED).w(70);
                            ui.row().w(64).children(|ui| match e.route.as_str() {
                                "DIRECT" | "PROXY" => route_tag(ui, &e.route),
                                _ => drop(ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT)),
                            });
                            let main = if e.host.is_empty() { e.message.as_str() } else { e.host.as_str() };
                            if e.kind == "connection" {
                                ui.text(main).mono().text_sm().w_fill().truncate().tooltip(main);
                            } else {
                                ui.text(main).w_fill().truncate().tooltip(main);
                            }
                            ui.text(if e.protocol.is_empty() { "—" } else { e.protocol.as_str() }).mono().text_sm().text_color(TEXT_MUTED).w(84);
                            ui.text(match e.duration_ms {
                                Some(d) if d >= 60_000 => format!("{}m {}s", d / 60_000, (d % 60_000) / 1000),
                                Some(d) => format!("{:.1} s", d as f64 / 1000.0),
                                None if e.status == "active" => "open".into(),
                                None => "—".into(),
                            })
                            .mono()
                            .text_sm()
                            .text_color(TEXT_MUTED)
                            .w(72);
                            ui.row().w(70).children(|ui| match e.status.as_str() {
                                "active" => tag(ui, "Active", GREEN),
                                "closed" => tag_neutral(ui, "Closed"),
                                "error" => tag(ui, "Error", RED),
                                _ => tag(ui, "Info", DIRECT),
                            });
                        });
                    });
                });
            });
        });
        if snap.tunnel.state == "connected" {
            ui.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    // ---------------------------------------------------------------- settings

    pub(crate) fn settings_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let mut draft: Settings = self.settings_draft.clone().unwrap_or_else(|| snap.settings.clone());
        let mut save_now: Option<Settings> = None;

        kit::page(ui, 20.0, |ui| {
            kit::header(ui, "Settings", "Choose how much of LoneShield you want to see.", |_| {});

            let dirty = draft != snap.settings;
            if dirty {
                // At the top, so it is seen without scrolling to the end.
                ui.row().w_fill().gap(12).px(12).py(10).items_center().bg(AMBER.alpha(0.08)).border(1, AMBER.alpha(0.3)).rounded(12).children(|ui| {
                    ui.icon(IconName::Warning).text_color(AMBER);
                    ui.text(super::i18n::tr("You have unsaved changes")).w_fill();
                    if ui.button(super::i18n::tr("Discard")).ghost().small().clicked() {
                        draft = snap.settings.clone();
                    }
                    if ui.button(super::i18n::tr("Save settings")).primary().small().clicked() {
                        save_now = Some(draft.clone());
                    }
                });
            }

            panel(ui).children(|ui| {
                card_title(ui, "Interface", None);
                field_w(ui, Some(230.0), "Interface mode", |ui| {
                    let modes = [
                        (InterfaceMode::Simple, super::i18n::tr("Default — simple")),
                        (InterfaceMode::Advanced, super::i18n::tr("Advanced")),
                    ];
                    ui.select(&mut draft.interface_mode, &modes).w_fill();
                });
                hint(ui, if draft.interface_mode == InterfaceMode::Simple {
                    "Default mode keeps connection, server selection and essential settings up front."
                } else {
                    "Advanced mode shows all routing, network, monitoring and diagnostic tools."
                });
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text(super::i18n::tr("Language")).font_semibold();
                    ui.text(super::i18n::tr("Persian (FA) · English (EN)")).w_fill().text_color(TEXT_MUTED);
                    let (code, tip) = if super::i18n::is_persian() { ("EN", "Switch to English") } else { ("FA", "Switch to Persian") };
                    if ui.button(code).icon(IconName::Globe).small().outline().aria_label(super::i18n::tr(tip)).tooltip(super::i18n::tr(tip)).clicked() {
                        super::i18n::request_language_toggle();
                    }
                });
                field_w(ui, Some(230.0), "Connection mode", |ui| {
                    let modes = [
                    (Mode::Vpn, super::i18n::tr("VPN — whole device")),
                    (Mode::Gaming, super::i18n::tr("Gaming — selected games bypass")),
                    (Mode::Proxy, super::i18n::tr("Proxy — local apps only")),
                    ];
                    ui.select(&mut draft.mode, &modes).w_fill().disabled(running);
                });
                hint(ui, "VPN is the recommended choice for most people.");
                field_w(ui, Some(230.0), "Routing mode", |ui| {
                    let modes = [
                        (RoutingMode::Smart, super::i18n::tr("Smart")),
                        (RoutingMode::ViaServer, super::i18n::tr("Via server")),
                        (RoutingMode::Direct, super::i18n::tr("Direct")),
                    ];
                    ui.select(&mut draft.routing_mode, &modes).w_fill().disabled(running);
                });
                hint(ui, match draft.routing_mode {
                    RoutingMode::Smart => super::i18n::tr("Iranian destinations go direct; other traffic uses your server."),
                    RoutingMode::ViaServer => super::i18n::tr("All public traffic uses your server; local network traffic stays direct."),
                    RoutingMode::Direct => super::i18n::tr("Traffic goes directly to the internet without using your server."),
                });
                if draft.interface_mode == InterfaceMode::Simple && draft.mode == Mode::Gaming {
                    hint(ui, "To choose which games bypass the tunnel, switch to Advanced mode.");
                }
            });

            if draft.interface_mode == InterfaceMode::Advanced {
            // Protection
            panel(ui).children(|ui| {
                card_title(ui, "Protection", None);
                let mut ks = snap.settings.kill_switch;
                if ui.switch(&mut ks, super::i18n::tr("Kill switch")).changed() {
                    let mut s = snap.settings.clone();
                    s.kill_switch = ks;
                    save_now = Some(s);
                }
                hint(ui, "While connected, block all traffic that does not go through the tunnel. Firewall defaults are restored when you disconnect.");
                if let Some(err) = &snap.tunnel.kill_switch_error {
                    ui.alert(err).danger().title(super::i18n::tr("Kill switch could not be enabled"));
                } else if snap.kill_switch_active {
                    ui.alert(super::i18n::tr("Traffic outside the tunnel is blocked.")).success().title(super::i18n::tr("Kill switch is active"));
                } else if snap.settings.kill_switch {
                    ui.alert(super::i18n::tr("It activates when you connect.")).title(super::i18n::tr("Kill switch is on"));
                }
                if snap.kill_switch_active && !running {
                    if ui.button(super::i18n::tr("Unlock network")).danger().clicked() {
                        let ctx = self.ctx.clone();
                        let app = self.app.clone();
                        if self.run(async move { commands::unlock_network(&ctx, app).await }).is_some() {
                            self.slow = None;
                            self.toast_ok("Network unlocked");
                        }
                    }
                }
                divider(ui);
                let mut auto = snap.settings.autostart;
                if ui.switch(&mut auto, super::i18n::tr("Start with Windows")).changed() {
                    let mut s = snap.settings.clone();
                    s.autostart = auto;
                    save_now = Some(s);
                }
                hint(ui, "Starts at sign-in with administrator rights, minimised to the tray.");
                divider(ui);
                ui.switch(&mut draft.minimize_to_tray, super::i18n::tr("Keep running in the system tray when closing"));
                let mut failover = draft.auto_failover;
                if ui.switch(&mut failover, super::i18n::tr("Automatic server failover")).changed() {
                    draft.auto_failover = failover;
                }
                hint(ui, "Automatically move to a reachable server when the current relay fails.");
                field_w(ui, Some(220.0), "Failed checks before switching", |ui| {
                    let checks = [(2, super::i18n::tr("2 checks")), (3, super::i18n::tr("3 checks")), (5, super::i18n::tr("5 checks"))];
                    ui.select(&mut draft.failed_checks_before_switching, &checks).w_fill().disabled(!draft.auto_failover);
                });
            });

            // DNS
            panel(ui).children(|ui| {
                card_title(ui, "DNS", None);
                hint(ui, "Iranian domains use the direct resolver; \"auto\" uses your network's own DNS (router or ISP), which can resolve every Iranian site. Other domains use the proxy resolver through the tunnel. Otherwise resolvers must be IP addresses.");
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, "Direct resolver", |ui| {
                        ui.text_input(&mut draft.direct_dns).placeholder(super::i18n::tr("auto")).w_fill();
                    });
                    field_w(ui, None, "Proxy resolver", |ui| {
                        ui.text_input(&mut draft.proxy_dns).w_fill();
                    });
                    field_w(ui, Some(200.0), "Proxy transport", |ui| {
                        let options = [(DnsProxyType::Tls, super::i18n::tr("DNS over TLS")), (DnsProxyType::Udp, super::i18n::tr("UDP"))];
                        ui.select(&mut draft.proxy_dns_type, &options).w_fill();
                    });
                });
                if crate::singbox_config::IPV6_SUPPORTED {
                    ui.switch(&mut draft.ipv6, super::i18n::tr("IPv6 through the tunnel"));
                } else {
                    hint(ui, "IPv6 is turned off for now: the tunnel uses IPv4 only.");
                }
            });

            // Core
            panel(ui).children(|ui| {
                card_title(ui, "sing-box core", None);
                ui.row().w_fill().gap(8).items_end().children(|ui| {
                    field_w(ui, None, "Path to sing-box.exe", |ui| {
                        ui.text_input(&mut draft.singbox_path).placeholder(super::i18n::tr("Empty: use the copy installed with LoneShield")).w_fill();
                    });
                    if ui.button(super::i18n::tr("Check")).outline().loading(self.is_busy("singbox")).clicked() {
                        let ctx = self.ctx.clone();
                        self.spawn("singbox", async move { commands::check_singbox(&ctx).await.map(Done::SingBox) });
                    }
                });
                match (&self.singbox_version, &snap.singbox) {
                    (Some(v), _) => {
                        ui.text(v).mono().text_sm().text_color(TEXT_MUTED);
                    }
                    (None, Some(p)) => {
                        ui.text(format_args!("Using {p}")).mono().text_sm().text_color(TEXT_MUTED);
                    }
                    (None, None) => {
                        ui.alert(super::i18n::tr("sing-box.exe was not found.")).danger();
                    }
                }
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, Some(200.0), "Log level", |ui| {
                        let levels = [
                            ("trace".to_string(), super::i18n::tr("Trace")),
                            ("debug".to_string(), super::i18n::tr("Debug")),
                            ("info".to_string(), super::i18n::tr("Info")),
                            ("warn".to_string(), super::i18n::tr("Warning")),
                            ("error".to_string(), super::i18n::tr("Error")),
                        ];
                        ui.select(&mut draft.log_level, &levels).w_fill();
                    });
                    field_w(ui, Some(160.0), "TUN MTU", |ui| {
                        ui.number_input(&mut draft.mtu, 1280..=9000).w_fill();
                    });
                });
            });

            // Proxy mode
            panel(ui).children(|ui| {
                card_title(ui, "Proxy mode", None);
                hint(ui, "In Proxy mode LoneShield opens a SOCKS5 and HTTP proxy on this computer instead of a system-wide tunnel.");
                ui.row().w_fill().gap(12).items_end().children(|ui| {
                    field_w(ui, Some(160.0), "Port", |ui| {
                        ui.number_input(&mut draft.proxy_port, 1..=65535).w_fill();
                    });
                    ui.row().h(32).items_center().children(|ui| {
                        ui.text(format_args!("127.0.0.1:{}", draft.proxy_port)).mono().text_color(TEXT_MUTED);
                    });
                });
            });

            // Rule-set sources
            panel(ui).children(|ui| {
                card_title(ui, "Rule-set sources", None);
                ui.field(super::i18n::tr("GeoIP (Iran)")).children(|ui| {
                    ui.text_input(&mut draft.geoip_url).w_fill();
                });
                ui.field(super::i18n::tr("Geosite (Iranian domains)")).children(|ui| {
                    ui.text_input(&mut draft.geosite_url).w_fill();
                });
                ui.switch(&mut draft.auto_update_datasets, super::i18n::tr("Update daily"));
            });

            // Updates
            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.text(super::i18n::tr("Updates")).text_size(16).font_bold();
                        hint(ui, format_args!("LoneShield {}", env!("CARGO_PKG_VERSION")));
                    });
                    if ui.button(super::i18n::tr("Check for updates")).icon(IconName::Refresh).outline().loading(self.is_busy("update")).clicked() {
                        let ctx = self.ctx.clone();
                        self.spawn("update", async move { commands::check_update(&ctx).await.map(Done::Update) });
                    }
                });
                let mut install = false;
                if let Some(info) = &self.update_info {
                    if info.update_available {
                        ui.alert(format_args!(
                            "Version {} is available. Update now downloads it, installs it and restarts LoneShield{}.",
                            info.latest,
                            if running { "; you are disconnected first" } else { "" }
                        ))
                        .success()
                        .title(super::i18n::tr("Update available"));
                        ui.row().gap(8).items_center().children(|ui| {
                            if info.installer_url.is_some() && ui.button(super::i18n::tr("Update now")).icon(IconName::Download).primary().loading(self.is_busy("install")).clicked() {
                                install = true;
                            }
                            if ui.button(super::i18n::tr("Release notes")).link().clicked() {
                                let _ = std::process::Command::new("explorer").arg(&info.url).spawn();
                            }
                        });
                    } else {
                        hint(ui, "You have the latest version.");
                    }
                }
                if install {
                    // Same flow as at start-up: the splash screen shows the download and install.
                    if let Some(info) = self.update_info.clone() {
                        self.start_install(info);
                    }
                }
                divider(ui);
                let mut auto = snap.settings.auto_update;
                if ui.switch(&mut auto, super::i18n::tr("Install updates automatically")).changed() {
                    let mut s = snap.settings.clone();
                    s.auto_update = auto;
                    save_now = Some(s);
                }
                hint(ui, "At start-up, LoneShield checks GitHub and installs a new version while you are disconnected.");
                field_w(ui, Some(220.0), "Refresh subscriptions", |ui| {
                    let intervals = [
                        (SubscriptionInterval::ThirtyMinutes, super::i18n::tr("Every 30 minutes")),
                        (SubscriptionInterval::OneHour, super::i18n::tr("Every hour")),
                        (SubscriptionInterval::ThreeHours, super::i18n::tr("Every 3 hours")),
                        (SubscriptionInterval::SixHours, super::i18n::tr("Every 6 hours")),
                        (SubscriptionInterval::TwelveHours, super::i18n::tr("Every 12 hours")),
                        (SubscriptionInterval::TwentyFourHours, super::i18n::tr("Every 24 hours")),
                        (SubscriptionInterval::Off, super::i18n::tr("Off")),
                    ];
                    ui.select(&mut draft.subscription_refresh_interval, &intervals).w_fill();
                });
                ui.row().gap(8).items_center().children(|ui| {
                    dot(ui, if snap.elevated { GREEN } else { AMBER }, 7.0);
                    hint(ui, if snap.elevated { "Running as administrator." } else { "Not running as administrator: VPN and Gaming modes are unavailable." });
                });
            });

            } else {
                panel(ui).children(|ui| {
                    card_title(ui, "Essentials", None);
                    let mut autostart = draft.autostart;
                    if ui.switch(&mut autostart, super::i18n::tr("Start with Windows")).changed() {
                        draft.autostart = autostart;
                    }
                    ui.switch(&mut draft.minimize_to_tray, super::i18n::tr("Keep running in the system tray when closing"));
                    let mut auto_update = draft.auto_update;
                    if ui.switch(&mut auto_update, super::i18n::tr("Install updates automatically")).changed() {
                        draft.auto_update = auto_update;
                    }
                    hint(ui, "Automatic updates are installed at start-up while disconnected.");
                    ui.row().w_fill().pt(10).children(|ui| {
                        if ui.button(super::i18n::tr("Check for updates")).icon(IconName::Refresh).outline().loading(self.is_busy("update")).clicked() {
                            let ctx = self.ctx.clone();
                            self.spawn("update", async move { commands::check_update(&ctx).await.map(Done::Update) });
                        }
                    });
                });
            }

            if draft.interface_mode == InterfaceMode::Advanced {
                self.quick_settings(ui, snap);
            }
        });

        if let Some(s) = save_now {
            let load_games = s.mode == Mode::Gaming && snap.settings.mode != Mode::Gaming;
            let ctx = self.ctx.clone();
            let app = self.app.clone();
            if self.run(async move { commands::save_settings(&ctx, app, s).await }).is_some() {
                self.settings_draft = None;
                self.slow = None;
                self.toast_ok("Settings saved");
                if load_games {
                    self.load_programs();
                }
                return;
            }
        }
        self.settings_draft = if draft != snap.settings { Some(draft) } else { None };
    }
}

fn subscription_interval_label(interval: SubscriptionInterval) -> &'static str {
    match interval {
        SubscriptionInterval::ThirtyMinutes => super::i18n::tr("Every 30 minutes"),
        SubscriptionInterval::OneHour => super::i18n::tr("Every hour"),
        SubscriptionInterval::ThreeHours => super::i18n::tr("Every 3 hours"),
        SubscriptionInterval::SixHours => super::i18n::tr("Every 6 hours"),
        SubscriptionInterval::TwelveHours => super::i18n::tr("Every 12 hours"),
        SubscriptionInterval::TwentyFourHours => super::i18n::tr("Every 24 hours"),
        SubscriptionInterval::Off => super::i18n::tr("Off"),
    }
}

fn subscription_usage_card(ui: &mut Ui<'_>, snap: &Snap) {
    let active = snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id));
    let sub_id = active.and_then(|p| p.subscription_id.as_deref());
    let Some(sub) = sub_id.and_then(|id| snap.subscriptions.iter().find(|s| s.id == id)) else { return };
    let has_usage = sub.total.is_some() || sub.upload.is_some() || sub.download.is_some();
    let used = sub.upload.unwrap_or(0).saturating_add(sub.download.unwrap_or(0));
    panel(ui).children(|ui| {
        ui.row().w_fill().items_center().justify_between().children(|ui| {
            ui.column().gap(2).children(|ui| {
                ui.text(super::i18n::tr("Subscription usage")).text_size(16).font_bold();
                hint(ui, subscription_display_name(snap, sub));
            });
            if sub.expire.is_some_and(|expire| expire <= crate::model::now_ms() / 1000) {
                tag(ui, super::i18n::tr("Expired"), RED);
            } else if sub.total.is_some_and(|total| total > 0 && (total.saturating_sub(used) as f64 / total as f64) < 0.1) {
                tag(ui, super::i18n::tr("Running low"), AMBER);
            } else {
                tag(ui, super::i18n::tr("Active"), GREEN);
            }
            if let Some(expire) = sub.expire {
                let expiry = chrono::DateTime::from_timestamp(expire as i64, 0)
                    .map(|date| date.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
                    .unwrap_or_else(|| "—".into());
                ui.column().items_end().gap(2).children(|ui| {
                    hint(ui, super::i18n::tr("Expires"));
                    ui.text(expiry).mono().text_sm().font_semibold();
                });
            }
        });
        if !has_usage {
            hint(ui, super::i18n::tr("The provider didn't send usage information."));
        } else if sub.total == Some(0) {
            ui.canvas(Sizing::FILL, 10).paint(|p| {
                let (w, h) = p.size();
                p.rounded(Rect::new(0.0, 0.0, w, h), 5.0, kit::PRIMARY);
            });
            hint(ui, super::i18n::tr("Unlimited"));
        } else if let Some(total) = sub.total.filter(|total| *total > 0) {
            let fraction = (used as f64 / total as f64).clamp(0.0, 1.0) as f32;
            let remaining = 1.0 - fraction;
            let color = if remaining > 0.3 { kit::PRIMARY } else if remaining > 0.1 { AMBER } else { RED };
            ui.canvas(Sizing::FILL, 10).paint(|p| {
                let (w, h) = p.size();
                p.rounded(Rect::new(0.0, 0.0, w, h), 5.0, kit::INSET);
                if fraction > 0.0 { p.rounded(Rect::new(0.0, 0.0, (w * fraction).max(h), h), 5.0, color); }
            });
            ui.row().w_fill().justify_between().children(|ui| {
                ui.text(format_args!("{}: {} {} {}", super::i18n::tr("Data used"), format_bytes(used), super::i18n::tr("of"), format_bytes(total))).mono().text_sm().text_color(TEXT_MUTED);
            });
        }
        if let Some(expire) = sub.expire {
            let seconds = expire.saturating_sub(crate::model::now_ms() / 1000);
            let days = seconds.saturating_add(86_399) / 86_400;
            let expiry = if seconds == 0 { super::i18n::tr("Expired").to_string() } else { format!("{days} {}", super::i18n::tr("days left")) };
            ui.row().w_fill().justify_between().children(|ui| {
                ui.text(super::i18n::tr("Time remaining")).text_sm().text_color(TEXT_MUTED);
                ui.text(expiry).mono().text_sm().text_color(TEXT_MUTED);
            });
        }
    });
}

fn subscription_display_name(snap: &Snap, sub: &crate::model::Subscription) -> String {
    if !sub.auto_name { return sub.name.clone(); }
    let number = snap.subscriptions.iter().position(|candidate| candidate.id == sub.id).unwrap_or(0) + 1;
    if snap.settings.language == "fa" {
        let digits = number.to_string().chars().map(|c| match c { '0' => '۰', '1' => '۱', '2' => '۲', '3' => '۳', '4' => '۴', '5' => '۵', '6' => '۶', '7' => '۷', '8' => '۸', '9' => '۹', _ => c }).collect::<String>();
        format!("اشتراک {digits}")
    } else { format!("Subscription {number}") }
}

fn subscription_default_name(snap: &Snap) -> String {
    let number = snap.subscriptions.len() + 1;
    if snap.settings.language == "fa" {
        let digits = number.to_string().chars().map(|c| match c { '0' => '۰', '1' => '۱', '2' => '۲', '3' => '۳', '4' => '۴', '5' => '۵', '6' => '۶', '7' => '۷', '8' => '۸', '9' => '۹', _ => c }).collect::<String>();
        format!("اشتراک {digits}")
    } else { format!("Subscription {number}") }
}

/// Last 7 days: stacked bars, proxied (orange) over direct (blue), with day names.
fn history_card(ui: &mut Ui<'_>, snap: &Snap) {
    panel(ui).children(|ui| {
        ui.row().w_fill().items_center().justify_between().children(|ui| {
            ui.text(super::i18n::tr("Last 7 days")).text_size(16).font_bold();
            ui.row().gap(16).items_center().children(|ui| {
                for (label, color) in [("Direct", DIRECT), ("Proxy", PROXY)] {
                    ui.row().gap(6).items_center().children(|ui| {
                        dot(ui, color, 8.0);
                        hint(ui, label);
                    });
                }
            });
        });
        let days: Vec<_> = snap.traffic.iter().rev().take(7).rev().cloned().collect();
        if days.is_empty() {
            hint(ui, "No traffic recorded yet.");
            return;
        }
        let max = days.iter().map(|d| d.direct_up + d.direct_down + d.proxy_up + d.proxy_down).max().unwrap_or(1).max(1) as f32;
        ui.canvas(Sizing::FILL, 120).paint(|p| {
            let (w, h) = p.size();
            let slot = w / days.len() as f32;
            let bar = (slot * 0.56).min(56.0);
            for (i, d) in days.iter().enumerate() {
                let x = (i as f32 * slot + (slot - bar) / 2.0).round();
                let direct = ((d.direct_up + d.direct_down) as f32 / max * h).round();
                let proxy = ((d.proxy_up + d.proxy_down) as f32 / max * h).round();
                p.rounded(Rect::new(x, 0.0, bar, h), 5.0, kit::INSET);
                if direct > 0.0 {
                    p.rounded(Rect::new(x, h - direct, bar, direct), 5.0, DIRECT);
                }
                if proxy > 2.0 {
                    p.rounded(Rect::new(x, h - direct - proxy, bar, proxy - 2.0), 5.0, PROXY);
                }
            }
        });
        ui.row().w_fill().children(|ui| {
            for d in &days {
                let name = chrono::NaiveDate::parse_from_str(&d.day, "%Y-%m-%d")
                    .map(|x| x.format("%a").to_string())
                    .unwrap_or_else(|_| d.day.clone());
                ui.column().w_fill().items_center().children(|ui| {
                    ui.text(name).text_sm().text_color(TEXT_MUTED).tooltip(format_args!(
                        "{}  ·  direct {}  ·  proxy {}",
                        d.day,
                        format_bytes(d.direct_up + d.direct_down),
                        format_bytes(d.proxy_up + d.proxy_down)
                    ));
                });
            }
        });
    });
}

/// The rule for one site: an IP rule for an address, otherwise a domain-suffix rule without
/// a leading "www." so the site's other subdomains follow it.
fn site_rule(host: &str) -> (RuleKind, String) {
    if host.parse::<std::net::IpAddr>().is_ok() {
        (RuleKind::Ip, host.to_string())
    } else {
        (RuleKind::DomainSuffix, host.trim_start_matches("www.").to_string())
    }
}
