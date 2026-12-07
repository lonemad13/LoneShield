//! Pages of the desktop window: a fixed sidebar and a scrolling content area (CPUI layout guide,
//! "A common page structure"). Every value shown is read from the backend; nothing is mocked.

use super::i18n::{tr, tr_dynamic};
use super::{Done, Page, LoneShield, Snap};
use crate::commands;
use crate::model::{CustomRule, DnsProxyType, Mode, RouteAction, RuleKind, RulePriority, Settings};
use cpui::{IconName, Rect, Sizing, TableColumn, Ui};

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

fn format_rate(n: u64) -> String {
    format!("{}/s", format_bytes(n))
}

fn format_time(ms: Option<u64>) -> String {
    match ms {
        Some(ms) if ms > 0 => chrono::DateTime::from_timestamp_millis(ms as i64)
            .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "—".into()),
        _ => tr("never").into(),
    }
}

fn clock(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

fn kind_label(k: RuleKind) -> &'static str {
    match k {
        RuleKind::Domain => tr("Domain"),
        RuleKind::DomainSuffix => tr("Domain suffix"),
        RuleKind::Ip => tr("IP address"),
        RuleKind::Cidr => tr("CIDR range"),
        RuleKind::ProcessName => tr("Program (.exe)"),
    }
}

/// Page heading: title, one-line description, optional actions on the right.
fn header(ui: &mut Ui<'_>, title: &str, description: &str, actions: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().gap(16).items_center().children(|ui| {
        ui.column().w_fill().gap(4).children(|ui| {
            ui.title(title).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
            ui.text(description).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
        });
        ui.row().gap(8).children(|ui| {
            actions(ui);
        });
    });
}

/// A small stat card: label above a large value.
fn stat(ui: &mut Ui<'_>, icon: IconName, label: &'static str, value: &str) {
    ui.card().w_fill().gap(6).children(|ui| {
        ui.row().gap(6).items_center().children(|ui| {
            ui.icon(icon);
            ui.text(tr(label)).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
        });
        ui.heading(value).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
    });
}

/// A labelled field in a column of a given width (fields have no size of their own).
fn field_w(ui: &mut Ui<'_>, width: Option<f32>, label: &'static str, f: impl FnOnce(&mut Ui<'_>)) {
    let column = ui.column();
    let column = match width {
        Some(w) => column.w(w),
        None => column.w_fill(),
    };
    column.children(|ui| {
        ui.field(tr(label)).children(|ui| f(ui));
    });
}

impl LoneShield {
    // ---------------------------------------------------------------- sidebar

    pub(crate) fn sidebar(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let logo = self.logo.as_ref();
        ui.column().w(232).h_fill().p(16).gap(4).bg_muted().children(|ui| {
            ui.row().gap(10).items_center().pb(18).pl(4).children(|ui| {
                if let Some(logo) = logo {
                    ui.image(logo).size(34.0, 34.0);
                } else {
                    ui.icon(IconName::ShieldCheck);
                }
                ui.heading(tr("LoneShield")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
            });
            ui.sidebar_label(tr("Overview"));
            ui.sidebar_item(&mut self.page, Page::Dashboard, tr("Dashboard")).icon(IconName::Home);
            ui.sidebar_item(&mut self.page, Page::Servers, tr("Servers")).icon(IconName::Server);
            ui.sidebar_label(tr("Routing"));
            ui.sidebar_item(&mut self.page, Page::Rules, tr("Rules")).icon(IconName::ShieldCheck);
            ui.sidebar_item(&mut self.page, Page::Logs, tr("Connection logs")).icon(IconName::List);
            ui.sidebar_label(tr("App"));
            ui.sidebar_item(&mut self.page, Page::Settings, tr("Settings")).icon(IconName::Settings);
            ui.spacer();
            ui.card().w_fill().gap(6).children(|ui| {
                let state = snap.tunnel.state.as_str();
                let badge = ui.badge(match state {
                    "connected" => tr("Connected"),
                    "starting" => tr("Connecting"),
                    "stopping" => tr("Stopping"),
                    "error" => tr("Error"),
                    _ => tr("Disconnected"),
                });
                match state {
                    "connected" => badge.success(),
                    "starting" | "stopping" => badge.warning(),
                    "error" => badge.danger(),
                    _ => badge,
                };
                let name = snap.tunnel.profile_name.clone().or_else(|| {
                    snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id)).map(|p| p.name.clone())
                });
                ui.text(name.unwrap_or_else(|| tr("No server selected").into())).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.text(match snap.settings.mode {
                    Mode::Vpn => tr("VPN mode"),
                    Mode::Gaming => tr("Gaming mode"),
                    Mode::Proxy => tr("Proxy mode"),
                }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                .muted();
            });
                ui.text(if super::i18n::is_persian() { format!("نسخهٔ {}", env!("CARGO_PKG_VERSION")) } else { format!("Version {}", env!("CARGO_PKG_VERSION")) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
        });
    }

    // ---------------------------------------------------------------- dashboard

    pub(crate) fn dashboard(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let t = &snap.tunnel;
        let active = snap.active.as_ref().and_then(|id| snap.profiles.iter().find(|p| &p.id == id));
        let can_connect = active.is_some()
            && (snap.elevated || !snap.settings.mode.uses_tun())
            && snap.singbox.is_some()
            && snap.dataset.in_use.is_some();

        ui.scroll().fill().p(28).gap(20).children(|ui| {
            header(ui, tr("Dashboard"), tr("Iranian destinations go direct. Everything else goes through your proxy."), |_| {});

            if let Some(err) = &t.error {
                ui.alert(tr_dynamic(err)).danger().title(tr("Connection problem"));
            }
            if !running {
                let mut missing = Vec::new();
                if !snap.elevated {
                    missing.push(tr("Run LoneShield as administrator; TUN mode needs it."));
                }
                if snap.singbox.is_none() {
                    missing.push(tr("sing-box.exe was not found. Set its path in Settings."));
                }
                if snap.dataset.in_use.is_none() {
                    missing.push(tr("No Iranian rule-set yet. Use Update now in Rules."));
                }
                if active.is_none() {
                    missing.push(tr("Choose a server below."));
                }
                if !missing.is_empty() {
                    ui.alert(missing.join("  ")).warning().title(tr("Before you connect"));
                }
            }

            // Connection: mode, server, connect
            let mode = snap.settings.mode;
            ui.card().w_fill().gap(14).children(|ui| {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.text(tr("Mode")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(48);
                    let mut chosen = mode;
                    let mut changed = false;
                    ui.row().disabled(running).children(|ui| {
                        changed = ui.segmented(&mut chosen).aria_label(tr("Mode")).children(|g| {
                            g.item(Mode::Vpn, tr("VPN"));
                            g.item(Mode::Gaming, tr("Gaming"));
                            g.item(Mode::Proxy, tr("Proxy"));
                        });
                    });
                    if changed && chosen != mode {
                        if self.update_settings(|s| s.mode = chosen) && chosen == Mode::Gaming {
                            self.load_programs();
                        }
                    }
                    ui.text(match mode {
                        Mode::Vpn => tr("Every app goes through LoneShield. Iranian sites go direct, the rest through the proxy."),
                        Mode::Gaming => tr("Like VPN, but the games below bypass LoneShield completely."),
                        Mode::Proxy => tr("No system-wide tunnel. Apps that you point at the local proxy use LoneShield."),
                    }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                    .muted()
                    .w_fill();
                });
                ui.separator();
                ui.row().w_fill().gap(16).items_center().children(|ui| {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.text(tr("Server")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                        let mut options: Vec<(String, String)> = vec![(String::new(), tr("Choose a server").into())];
                        options.extend(snap.profiles.iter().map(|p| (p.id.clone(), format!("{}  ·  {}", p.name, p.protocol.as_str()))));
                        let mut selected = snap.active.clone().unwrap_or_default();
                        let changed = ui.select(&mut selected, &options).w_fill().disabled(running).changed();
                        if changed {
                            let ctx = self.ctx.clone();
                            let id = if selected.is_empty() { None } else { Some(selected) };
                            self.run(async move { commands::set_active_profile(&ctx, id).await });
                        }
                        if running {
                            ui.text(tr("Disconnect to change the server or the mode.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                        }
                    });
                    let label = if running { tr("Disconnect") } else { tr("Connect") };
                    let button = ui.button(label).icon(IconName::Power).large();
                    let button = if running { button.danger() } else { button.primary() };
                    let clicked = button
                        .loading(self.is_busy("tunnel"))
                        .disabled(t.state == "stopping" || (!running && !can_connect))
                        .clicked();
                    if clicked {
                        self.toggle_tunnel(running);
                    }
                });

                match mode {
                    Mode::Proxy => {
                        let address = format!("127.0.0.1:{}", snap.settings.proxy_port);
                        ui.separator();
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            ui.icon(IconName::Link);
                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.text(if super::i18n::is_persian() { format!("پروکسی‌های SOCKS5 و HTTP در نشانی {address}") } else { format!("SOCKS5 and HTTP proxy at {address}") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).font_semibold();
                                ui.text(if running {
                                    tr("Running. Set this address in an app's proxy settings to send it through LoneShield.")
                                } else {
                                    tr("Opens when you connect. Change the port in Settings.")
                                }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                                .muted();
                            });
                            if ui.button(tr("Copy")).icon(IconName::Copy).small().outline().clicked() {
                                ui.copy_text(address.clone());
                                self.toast_ok("Proxy address copied");
                            }
                        });
                    }
                    Mode::Gaming => {
                        ui.separator();
                        self.games_panel(ui, snap, running);
                    }
                    Mode::Vpn => {}
                }
            });
            self.add_game_dialog(ui, snap);


            // Live numbers
            let ip = match &self.public_ip {
                Some((_, ip)) => ip.clone(),
                None if t.state == "connected" => tr("checking…").into(),
                None => "—".into(),
            };
            let latency = match (t.latency_ms, &t.latency_error) {
                (Some(ms), _) => format!("{ms} ms"),
                (None, Some(_)) => tr("no answer").into(),
                _ => "—".into(),
            };
            ui.grid(170).w_fill().gap(16).children(|ui| {
                stat(ui, IconName::Timer, "Latency", &latency);
                stat(ui, IconName::Globe, "Public IP", &ip);
                stat(ui, IconName::Upload, "Upload", &format_rate(t.upload_speed));
                stat(ui, IconName::Download, "Download", &format_rate(t.download_speed));
            });

            // Routing split
            let direct = t.direct_upload + t.direct_download;
            let proxied = t.proxy_upload + t.proxy_download;
            let total = direct + proxied;
            ui.card().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.heading(tr("Routing split")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.text(if super::i18n::is_persian() { format!("{} در این نشست", format_bytes(total)) } else { format!("{} this session", format_bytes(total)) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                });
                let fraction = if total > 0 { direct as f64 / total as f64 } else { 0.0 };
                ui.progress(fraction).w_fill();
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.text(if super::i18n::is_persian() { format!("مستقیم  {}  ·  {:.0}%", format_bytes(direct), fraction * 100.0) } else { format!("Direct  {}  ·  {:.0}%", format_bytes(direct), fraction * 100.0) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    ui.text(if super::i18n::is_persian() { format!("پروکسی  {}  ·  {:.0}%", format_bytes(proxied), if total > 0 { 100.0 - fraction * 100.0 } else { 0.0 }) } else { format!("Proxy  {}  ·  {:.0}%", format_bytes(proxied), if total > 0 { 100.0 - fraction * 100.0 } else { 0.0 }) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                });
            });

            // Applications
            let mut action: Option<(String, Option<RouteAction>)> = None;
            let mut site_action: Option<(String, String, Option<RouteAction>)> = None;
            let mut toggle_sites: Option<String> = None;
            ui.card().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.heading(tr("Applications")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    ui.text(if super::i18n::is_persian() { format!("{} فعال", t.apps.len()) } else { format!("{} active", t.apps.len()) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                });
                if !running {
                    ui.empty(tr("Not connected")).icon(IconName::Monitor).description(tr("Connect to see which programs use the tunnel and which route they take."));
                } else if t.apps.is_empty() {
                    ui.text(tr("No application traffic yet.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                } else {
                    let columns = [
                        TableColumn::new(tr("Application")).w_fill(),
                        TableColumn::new(tr("Route")).w(80),
                        TableColumn::new(tr("Open")).w(60),
                        TableColumn::new(tr("Upload")).w(80),
                        TableColumn::new(tr("Download")).w(84),
                        TableColumn::new(tr("Sites")).w(84),
                        TableColumn::new(tr("Rule")).w(222),
                    ];
                    let rules = &snap.rules;
                    let expanded = self.expanded_app.clone();
                    ui.table(&columns, t.apps.len()).show(|row, i| {
                        let a = &t.apps[i];
                        row.text(&a.name);
                        row.cell(|ui| {
                            let b = ui.badge(&a.route);
                            match a.route.as_str() {
                                "DIRECT" => b,
                                "PROXY" => b.success(),
                                _ => b.warning(),
                            };
                        });
                        row.text(format_args!("{} / {}", a.direct, a.proxy)).muted();
                        row.text(format_bytes(a.up));
                        row.text(format_bytes(a.down));
                        row.cell(|ui| {
                            if a.hosts.is_empty() {
                                ui.text(tr("—")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                                return;
                            }
                            let open = expanded.as_deref() == Some(a.name.as_str());
                            let label = format!("{} {}", a.hosts.len(), if open { "▴" } else { "▾" });
                            let b = ui.button(label).small().tooltip(tr("Show the sites this program reaches"));
                            let b = if open { b.primary() } else { b.outline() };
                            if b.clicked() {
                                toggle_sites = Some(a.name.clone());
                            }
                        });
                        row.cell(|ui| {
                            if a.name == "Unknown" {
                                ui.text(tr("—")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                                return;
                            }
                            let existing = rules.iter().find(|r| r.kind == RuleKind::ProcessName && r.value == a.name.to_lowercase());
                            ui.row().gap(6).children(|ui| match existing {
                                Some(r) => {
                    ui.text(if r.action == RouteAction::Direct { tr("Always direct") } else { tr("Always proxy") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                                    if ui.button(tr("Reset")).small().outline().clicked() {
                                        action = Some((a.name.clone(), None));
                                    }
                                }
                                None => {
                                    if ui.button(tr("Always direct")).small().outline().clicked() {
                                        action = Some((a.name.clone(), Some(RouteAction::Direct)));
                                    }
                                    if ui.button(tr("Always proxy")).small().outline().clicked() {
                                        action = Some((a.name.clone(), Some(RouteAction::Proxy)));
                                    }
                                }
                            });
                        });
                    });

                    // Sites of the opened program, each with its own route for this program only.
                    if let Some(app) = self.expanded_app.as_ref().and_then(|n| t.apps.iter().find(|a| &a.name == n)) {
                        ui.separator();
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            ui.icon(IconName::Globe);
                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.text(if super::i18n::is_persian() { format!("وب‌سایت‌های استفاده‌شده توسط {}", app.name) } else { format!("Sites used by {}", app.name) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).font_semibold();
                                ui.text(tr("A route set here applies only to this site inside this program. Everything else keeps its normal route.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                            });
                            if ui.button(tr("Close")).ghost().small().clicked() {
                                toggle_sites = Some(app.name.clone());
                            }
                        });
                        let site_columns = [
                            TableColumn::new(tr("Site")).w_fill(),
                            TableColumn::new(tr("Route")).w(80),
                            TableColumn::new(tr("Open")).w(56),
                            TableColumn::new(tr("Download")).w(90),
                            TableColumn::new(tr("Rule for this program")).w(236),
                        ];
                        let height = (40 + app.hosts.len() * 28).min(300) as f32;
                        ui.table(&site_columns, app.hosts.len()).h(height).show(|row, i| {
                            let h = &app.hosts[i];
                            row.text(&h.host).mono();
                            row.cell(|ui| {
                                let b = ui.badge(if h.route == "DIRECT" { tr("Direct") } else { tr("Proxy") });
                                if h.route == "DIRECT" { b } else { b.success() };
                            });
                            row.text(if h.open > 0 { h.open.to_string() } else { "—".into() }).muted();
                            row.text(format_bytes(h.down));
                            row.cell(|ui| {
                                if h.host == "unknown" {
                                    ui.text(tr("—")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                                    return;
                                }
                                let (_, value) = site_rule(&h.host);
                                let existing = rules
                                    .iter()
                                    .find(|r| r.program.as_deref() == Some(app.name.as_str()) && r.value == value);
                                ui.row().gap(6).children(|ui| match existing {
                                    Some(r) => {
                                        ui.text(if r.action == RouteAction::Direct { tr("Always direct") } else { tr("Always proxy") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                                        if ui.button(tr("Reset")).small().outline().clicked() {
                                            site_action = Some((app.name.clone(), h.host.clone(), None));
                                        }
                                    }
                                    None => {
                                        if ui.button(tr("Direct")).small().outline().clicked() {
                                            site_action = Some((app.name.clone(), h.host.clone(), Some(RouteAction::Direct)));
                                        }
                                        if ui.button(tr("Proxy")).small().outline().clicked() {
                                            site_action = Some((app.name.clone(), h.host.clone(), Some(RouteAction::Proxy)));
                                        }
                                    }
                                });
                            });
                        });
                    }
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
                    rules.push(CustomRule { id: String::new(), kind: RuleKind::ProcessName, value: name.clone(), action: act, enabled: true, program: None });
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
                    rules.push(CustomRule { id: String::new(), kind, value: value.clone(), action: act, enabled: true, program: Some(program.clone()) });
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

            // Traffic history
            ui.card().w_fill().gap(10).children(|ui| {
                ui.heading(tr("Last 7 days")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                let days: Vec<_> = snap.traffic.iter().rev().take(7).rev().cloned().collect();
                if days.is_empty() {
                    ui.text(tr("No traffic recorded yet.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    return;
                }
                let max = days.iter().map(|d| d.direct_up + d.direct_down + d.proxy_up + d.proxy_down).max().unwrap_or(1).max(1) as f32;
                ui.canvas(Sizing::FILL, 140).paint(|p| {
                    let (w, h) = p.size();
                    let theme = *p.theme();
                    let slot = w / days.len() as f32;
                    let bar = (slot * 0.5).min(48.0);
                    for (i, d) in days.iter().enumerate() {
                        let x = i as f32 * slot + (slot - bar) / 2.0;
                        let direct = (d.direct_up + d.direct_down) as f32 / max * h;
                        let proxy = (d.proxy_up + d.proxy_down) as f32 / max * h;
                        p.rounded(Rect { x, y: 0.0, w: bar, h }, 6.0, theme.muted);
                        p.rounded(Rect { x, y: h - direct - proxy, w: bar, h: proxy }, 6.0, theme.accent);
                        p.rounded(Rect { x, y: h - direct, w: bar, h: direct }, 6.0, theme.secondary_foreground);
                    }
                });
                ui.row().w_fill().justify_around().children(|ui| {
                    for d in &days {
                        ui.text(&d.day[5..]).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    }
                });
                ui.text(tr("Light: direct  ·  Green: through the proxy")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            });
        });
    }

    // ---------------------------------------------------------------- gaming mode

    /// The games that bypass LoneShield in Gaming mode, with add and remove.
    fn games_panel(&mut self, ui: &mut Ui<'_>, snap: &Snap, running: bool) {
        let games = snap.settings.games.clone();
        let mut remove = None;
        let mut open = false;
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            ui.icon(IconName::Play);
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(tr("Games that bypass LoneShield")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).font_semibold();
                ui.text(tr("Their traffic and DNS leave unchanged, so a game booster or gaming DNS keeps working.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            });
            if ui.button(tr("Add game")).icon(IconName::Plus).small().outline().disabled(running).clicked() {
                open = true;
            }
        });
        if games.is_empty() {
            ui.text(tr("No games yet. Add the game you play, or pick it while it runs.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
        } else {
            ui.flow().w_fill().gap(8).children(|ui| {
                for g in &games {
                    ui.key(g, |ui| {
                        ui.row().gap(4).px(10).py(4).bg_muted().rounded_full().items_center().children(|ui| {
                            ui.text(g).mono();
                            if ui.button(tr("")).icon(IconName::Close).small().ghost().disabled(running).tooltip(tr("Remove")).clicked() {
                                remove = Some(g.clone());
                            }
                        });
                    });
                }
            });
        }
        if running {
            ui.text(tr("Changes to the list apply on the next connect.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
        }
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
        ui.dialog("add-game").title(tr("Add a game")).children(|ui| {
            ui.text(tr("Pick the game while it runs, choose its .exe file, or type its name.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            ui.row().w_fill().justify_between().items_center().children(|ui| {
                ui.text(tr("Running now")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).font_semibold();
                if ui.button(tr("Refresh")).icon(IconName::Refresh).small().ghost().loading(loading).clicked() {
                    refresh = true;
                }
            });
            let available: Vec<&String> = self.programs.iter().filter(|p| !snap.settings.games.contains(p)).collect();
            if available.is_empty() {
                ui.text(if loading { tr("Looking for running programs…") } else { tr("No other programs with a window are running.") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            } else {
                ui.scroll().w_fill().max_h(220).gap(4).children(|ui| {
                    for p in available {
                        ui.key(p, |ui| {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text(p).mono().w_fill();
                                if ui.button(tr("Add")).small().clicked() {
                                    add = Some(p.clone());
                                }
                            });
                        });
                    }
                });
            }
            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.game_input).placeholder(tr("game.exe")).w_fill();
                if ui.button(tr("Add")).disabled(self.game_input.trim().is_empty()).clicked() {
                    add = Some(self.game_input.clone());
                }
                if ui.button(tr("Choose file…")).icon(IconName::FolderOpen).clicked() {
                    browse = true;
                }
            });
        });
        if refresh {
            self.load_programs();
        }
        if browse {
            ui.show_file_dialog("game-exe", cpui::FileDialog::open_file().title(tr("Choose the game")).filter("Programs", &["exe"]));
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

    pub(crate) fn servers(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        ui.scroll().fill().p(28).gap(20).children(|ui| {
            let mut open_import = false;
            let mut test_all = false;
            let mut best = false;
            let busy_tests = self.is_busy("tests");
            header(ui, tr("Servers"), tr("Your proxy configurations. Relay delay measures a real request through each one."), |ui| {
                if ui.button(tr("Import")).icon(IconName::Plus).clicked() {
                    open_import = true;
                }
                if ui.button(tr("Test all")).icon(IconName::Timer).loading(busy_tests).disabled(snap.profiles.is_empty()).clicked() {
                    test_all = true;
                }
                if ui.button(tr("Use fastest")).icon(IconName::Zap).primary().disabled(running || snap.profiles.is_empty() || busy_tests).clicked() {
                    best = true;
                }
            });
            if open_import {
                ui.open_dialog("import");
            }
            if test_all {
                let ctx = self.ctx.clone();
                self.spawn("tests", async move { commands::test_all_profiles(&ctx).await.map(Done::Latencies) });
            }
            if best {
                let ctx = self.ctx.clone();
                self.spawn("tests", async move { commands::select_best_profile(&ctx).await.map(Done::Best) });
            }

            ui.card().w_fill().gap(10).children(|ui| {
                if snap.profiles.is_empty() {
                    ui.empty(tr("No servers yet")).icon(IconName::Server).description(tr("Import share links, a V2Ray JSON file or a subscription."));
                    return;
                }
                let columns = [
                    TableColumn::new(tr("Name")).w_fill(),
                    TableColumn::new(tr("Protocol")).w(80),
                    TableColumn::new(tr("Address")).w(180),
                    TableColumn::new(tr("Relay delay")).w(96),
                    TableColumn::new(tr("")).w(200),
                ];
                let mut use_id = None;
                let mut test_id = None;
                let mut edit = None;
                let mut delete = None;
                let latency = &self.latency;
                let busy = &self.busy;
                let table_h = (40 + snap.profiles.len() * 28).min(420) as f32;
                ui.table(&columns, snap.profiles.len()).h(table_h).show(|row, i| {
                    let p = &snap.profiles[i];
                    let is_active = snap.active.as_deref() == Some(p.id.as_str());
                    row.cell(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            let source = if p.subscription_id.is_some() { tr("From a subscription") } else { tr("Added by hand") };
                            ui.text(&p.name).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).truncate().w_fill().tooltip(source);
                            if is_active {
                                ui.badge(tr("Active")).success();
                            }
                        });
                    });
                    row.text(p.protocol.as_str()).muted();
                    row.text(format_args!("{}:{}", p.server, p.port)).mono().muted();
                    row.cell(|ui| match latency.get(&p.id) {
                        Some(Ok(ms)) => {
                            ui.text(format_args!("{ms} ms")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                        }
                        Some(Err(e)) => {
                            ui.text(tr("failed")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().tooltip(e.as_str());
                        }
                        None => {
                            ui.text(tr("—")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                        }
                    });
                    row.cell(|ui| {
                        ui.row().gap(6).children(|ui| {
                            if ui.button(tr("Use")).small().disabled(running || is_active).clicked() {
                                use_id = Some(p.id.clone());
                            }
                            if ui.button(tr("Test")).small().outline().loading(busy.contains(&format!("test:{}", p.id))).clicked() {
                                test_id = Some(p.id.clone());
                            }
                            let more = ui.button(tr("More")).icon(IconName::ChevronDown).small().ghost().response();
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
                    self.run(async move { commands::set_active_profile(&ctx, Some(id)).await });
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
                .alert_dialog("delete", if super::i18n::is_persian() { format!("«{name}» حذف شود؟") } else { format!("Delete \"{name}\"?") })
                .description(tr("The server is removed from LoneShield. This cannot be undone."))
                .confirm(tr("Delete"))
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
        ui.card().w_fill().gap(12).children(|ui| {
            ui.row().w_fill().justify_between().children(|ui| {
                ui.heading(tr("Subscriptions")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.text(tr("Refreshed every 6 hours")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            });
            let adding = self.is_busy("sub-add");
            let mut add = false;
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.sub_name).placeholder(tr("Name")).w(180);
                ui.text_input(&mut self.sub_url).placeholder(tr("https://provider.example/sub")).w_fill();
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
                    let r = commands::add_subscription(&ctx, name, url).await?;
                    if r.added > 0 {
                        Ok(Done::Toast(format!("Subscription added with {} servers", r.added)))
                    } else {
                        Err(r.errors.first().cloned().unwrap_or_else(|| "No supported server in the subscription".into()))
                    }
                });
            }
            if snap.subscriptions.is_empty() {
                ui.text(tr("No subscriptions yet.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                return;
            }
            let columns = [
                TableColumn::new(tr("Name")).w_fill(),
                TableColumn::new(tr("Servers")).w(80),
                TableColumn::new(tr("Updated")).w(140),
                TableColumn::new(tr("Status")).w(90),
                TableColumn::new(tr("")).w(170),
            ];
            let mut refresh = None;
            let mut remove = None;
            let busy = &self.busy;
            ui.table(&columns, snap.subscriptions.len()).show(|row, i| {
                let s = &snap.subscriptions[i];
                row.text(&s.name);
                row.text(s.profile_count);
                row.text(format_time(s.last_updated)).muted();
                row.cell(|ui| match &s.last_error {
                    Some(e) => {
                        ui.badge(tr("Error")).danger().tooltip(e.as_str());
                    }
                    None => {
                        ui.badge(tr("OK")).success();
                    }
                });
                row.cell(|ui| {
                    ui.row().gap(6).children(|ui| {
                        if ui.button(tr("Refresh")).small().outline().loading(busy.contains(&format!("sub:{}", s.id))).disabled(running).clicked() {
                            refresh = Some(s.id.clone());
                        }
                        if ui.button(tr("Remove")).small().ghost().disabled(running).clicked() {
                            remove = Some(s.id.clone());
                        }
                    });
                });
            });
            if let Some(id) = refresh {
                let ctx = self.ctx.clone();
                let key = format!("sub:{id}");
                self.spawn(&key, async move {
                    let r = commands::refresh_subscription(&ctx, id).await?;
                    if r.added > 0 {
                        Ok(Done::Toast(format!("Subscription updated: {} servers", r.added)))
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
        ui.dialog("import")
            .title(tr("Import servers"))

            .children(|ui| {
                ui.text(tr("Paste vless://, vmess://, trojan:// or ss:// links, a V2Ray JSON document, or a base64 subscription body.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.text_input(&mut self.import_text).multiline(8).placeholder(tr("One link per line")).w_fill();
                for e in &self.import_errors {
                            ui.text(tr_dynamic(e)).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                }
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Import")).primary().disabled(self.import_text.trim().is_empty()).clicked() {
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
            ui.dialog("edit").title(if super::i18n::is_persian() { format!("ویرایش {}", p.name) } else { format!("Edit {}", p.name) }).children(|ui| {
                ui.field(tr("Name")).children(|ui| {
                    ui.text_input(&mut p.name).w_fill();
                });
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, tr("Server"), |ui| {
                        ui.text_input(&mut p.server).w_fill();
                    });
                    field_w(ui, Some(140.0), tr("Port"), |ui| {
                        ui.number_input(&mut p.port, 1..=65535).w_fill();
                    });
                });
                if matches!(p.protocol, crate::model::Protocol::Vless | crate::model::Protocol::Vmess) {
                    let mut uuid = p.uuid.clone().unwrap_or_default();
                    ui.field(tr("UUID")).children(|ui| {
                        ui.text_input(&mut uuid).w_fill();
                    });
                    p.uuid = Some(uuid);
                } else {
                    let mut password = p.password.clone().unwrap_or_default();
                    ui.field(tr("Password")).children(|ui| {
                        ui.text_input(&mut password).password().w_fill();
                    });
                    p.password = Some(password);
                }
                let transports = [
                    ("tcp".to_string(), tr("TCP")),
                    ("ws".to_string(), tr("WebSocket")),
                    ("grpc".to_string(), tr("gRPC")),
                    ("httpupgrade".to_string(), tr("HTTP upgrade")),
                    ("http".to_string(), tr("HTTP/2")),
                ];
                if p.transport.kind.is_empty() {
                    p.transport.kind = "tcp".into();
                }
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, Some(200.0), tr("Transport"), |ui| {
                        ui.select(&mut p.transport.kind, &transports).w_fill();
                    });
                    let mut path = if p.transport.kind == "grpc" { p.transport.service_name.clone() } else { p.transport.path.clone() }.unwrap_or_default();
                    field_w(ui, None, if p.transport.kind == "grpc" { tr("Service name") } else { tr("Path") }, |ui| {
                        ui.text_input(&mut path).w_fill();
                    });
                    if p.transport.kind == "grpc" {
                        p.transport.service_name = Some(path).filter(|s| !s.is_empty());
                    } else {
                        p.transport.path = Some(path).filter(|s| !s.is_empty());
                    }
                });
                ui.switch(&mut p.tls.enabled, tr("TLS"));
                if p.tls.enabled {
                    let mut sni = p.tls.server_name.clone().unwrap_or_default();
                    ui.field(tr("SNI")).children(|ui| {
                        ui.text_input(&mut sni).w_fill();
                    });
                    p.tls.server_name = Some(sni).filter(|s| !s.is_empty());
                }
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        close = true;
                    }
                    if ui.button(tr("Save")).primary().clicked() {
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

        ui.scroll().fill().p(28).gap(20).children(|ui| {
            header(ui, tr("Rules"), tr("Decide what goes direct and what goes through the proxy."), |_| {});

            ui.card().w_fill().gap(10).children(|ui| {
                ui.heading(tr("Evaluation order")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                let after = snap.settings.rule_priority == RulePriority::AfterIran;
                for (i, line) in [
                    "Private and local network addresses → Direct",
                    if after { "Iranian domains → Direct" } else { "Your rules" },
                    if after { "Iranian IP ranges (IPv4 and IPv6) → Direct" } else { "Iranian domains → Direct" },
                    if after { "Your rules" } else { "Iranian IP ranges (IPv4 and IPv6) → Direct" },
                    "Everything else → Proxy",
                ]
                .iter()
                .enumerate()
                {
                    ui.text(if super::i18n::is_persian() { format!("{}.  {}", i + 1, tr(line)) } else { format!("{}.  {}", i + 1, line) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                }
                let mut priority = snap.settings.rule_priority.clone();
                let options = [(RulePriority::AfterIran, tr("Your rules run after the Iranian rules")), (RulePriority::BeforeIran, tr("Your rules run before the Iranian rules"))];
                if ui.select(&mut priority, &options).changed() {
                    let ctx = self.ctx.clone();
                    let app = self.app.clone();
                    let mut s = snap.settings.clone();
                    s.rule_priority = priority;
                    self.run(async move { commands::save_settings(&ctx, app, s).await });
                }
            });

            ui.card().w_fill().gap(12).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.heading(if super::i18n::is_persian() { format!("قوانین سفارشی ({})", draft.len()) } else { format!("Custom rules ({})", draft.len()) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    ui.row().gap(8).children(|ui| {
                        if ui.button(tr("Copy as JSON")).ghost().icon(IconName::Copy).clicked() {
                            if let Ok(json) = crate::routing::export_rules(&draft) {
                                ui.copy_text(json);
                                self.toast_ok("Rules copied to the clipboard");
                            }
                        }
                        if ui.button(tr("Import")).ghost().clicked() {
                            ui.open_dialog("rules-import");
                        }
                    });
                });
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
                    let actions = [(RouteAction::Direct, tr("Direct")), (RouteAction::Proxy, tr("Proxy"))];
                    ui.select(&mut self.new_rule_action, &actions).w(120);
                    if ui.button(tr("Add")).icon(IconName::Plus).disabled(self.new_rule_value.trim().is_empty()).clicked() {
                        draft.push(CustomRule {
                            id: String::new(),
                            kind: self.new_rule_kind,
                            value: self.new_rule_value.trim().to_string(),
                            action: self.new_rule_action,
                            enabled: true,
                            program: None,
                        });
                        self.new_rule_value.clear();
                        dirty = true;
                    }
                });
                if draft.is_empty() {
                    ui.text(tr("No custom rules yet.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                } else {
                    let columns = [
                        TableColumn::new(tr("Type")).w(150),
                        TableColumn::new(tr("Value")).w_fill(),
                        TableColumn::new(tr("Route")).w(80),
                        TableColumn::new(tr("On")).w(70),
                        TableColumn::new(tr("")).w(90),
                    ];
                    let mut remove = None;
                    let mut toggled = None;
                    ui.table(&columns, draft.len()).show(|row, i| {
                        let r = &draft[i];
                        row.text(kind_label(r.kind)).muted();
                        row.cell(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(&r.value).mono();
                                if let Some(p) = &r.program {
                                    ui.text(if super::i18n::is_persian() { format!("برای {p}") } else { format!("in {p}") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                                }
                            });
                        });
                        row.cell(|ui| {
                            let b = ui.badge(if r.action == RouteAction::Direct { tr("Direct") } else { tr("Proxy") });
                            if r.action == RouteAction::Direct { b } else { b.success() };
                        });
                        row.cell(|ui| {
                            let mut on = r.enabled;
                            if ui.switch(&mut on, tr("")).aria_label(tr("Enabled")).changed() {
                                toggled = Some((i, on));
                            }
                        });
                        row.cell(|ui| {
                            if ui.button(tr("Remove")).small().ghost().clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                    if let Some((i, on)) = toggled {
                        draft[i].enabled = on;
                        dirty = true;
                    }
                    if let Some(i) = remove {
                        draft.remove(i);
                        dirty = true;
                    }
                }
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    if dirty {
                        ui.badge(tr("Unsaved changes")).warning();
                    } else {
                        ui.text(if running { tr("Rules apply on the next connect.") } else { "" }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    }
                    ui.row().gap(8).children(|ui| {
                        if ui.button(tr("Discard")).ghost().disabled(!dirty).clicked() {
                            self.rules_draft = None;
                            dirty = false;
                            draft = snap.rules.clone();
                        }
                        if ui.button(tr("Save rules")).primary().disabled(!dirty).clicked() {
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
            ui.card().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.heading(tr("Iranian rule-set")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    let updating = self.is_busy("dataset");
                    if ui.button(tr("Update now")).icon(IconName::Refresh).loading(updating).disabled(running).clicked() {
                        let ctx = self.ctx.clone();
                        let app = self.app.clone();
                        self.spawn("dataset", async move {
                            commands::update_datasets(&ctx, app).await.map(|_| Done::Toast("Iranian rule-sets updated".into()))
                        });
                    }
                });
                ui.grid(180).w_fill().gap(12).children(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.text(tr("In use")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.text(ds.in_use.as_deref().map(tr_dynamic).unwrap_or_else(|| tr("none").into())).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    });
                    ui.column().gap(2).children(|ui| {
                        ui.text(tr("Updated")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                        ui.text(format_time(ds.active.as_ref().map(|m| m.updated_at))).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    });
                    ui.column().gap(2).children(|ui| {
                        ui.text(tr("Fallback")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                        ui.text(ds.previous.as_ref().map(|m| format_time(Some(m.updated_at))).unwrap_or_else(|| tr("none").into())).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                    });
                });
                if ds.in_use.is_none() {
                    ui.alert(tr("Connecting is blocked until a rule-set is available.")).warning();
                }
            });

            // Import rules dialog
            let mut import = false;
            ui.dialog("rules-import").title(tr("Import rules")).children(|ui| {
                ui.text(tr("Paste a rules file exported from LoneShield.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.text_input(&mut self.rules_import).multiline(7).w_fill();
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(tr("Import")).primary().disabled(self.rules_import.trim().is_empty()).clicked() {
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

    pub(crate) fn logs_page(&mut self, ui: &mut Ui<'_>, _snap: &Snap) {
        let entries = self.ctx.logs.list(self.log_route, self.log_kind, 2000);
        let route_filter_on = self.log_kind == Some("connection") || self.log_kind.is_none();
        ui.column().fill().p(28).gap(16).children(|ui| {
            let mut clear = false;
            header(ui, tr("Connection logs"), tr("Every connection, the route it took and how long it lasted. Credentials never appear here."), |ui| {
                if ui.button(tr("Clear")).ghost().icon(IconName::Trash).clicked() {
                    clear = true;
                }
            });
            if clear {
                self.ctx.logs.clear();
            }

            // Filters: what to show, then which route (routes only apply to connections).
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.segmented(&mut self.log_kind).children(|g| {
                    g.item(Some("connection"), tr("Connections"));
                    g.item(Some("system"), tr("App events"));
                    g.item(Some("singbox"), tr("Core output"));
                    g.item(None, tr("All"));
                });
                if route_filter_on {
                    ui.segmented(&mut self.log_route).children(|g| {
                        g.item(None, tr("Any route"));
                        g.item(Some("DIRECT"), tr("Direct"));
                        g.item(Some("PROXY"), tr("Proxy"));
                    });
                }
                ui.spacer();
                let active = entries.iter().filter(|e| e.status == "active").count();
                if active > 0 {
                    ui.text(if super::i18n::is_persian() { format!("{} مورد · {} باز", entries.len(), active) } else { format!("{} entries  ·  {} open", entries.len(), active) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                } else {
                    ui.text(if super::i18n::is_persian() { format!("{} مورد", entries.len()) } else { format!("{} entries", entries.len()) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                }
            });

            if entries.is_empty() {
                let (title, text) = match self.log_kind {
                    Some("connection") => ("No connections yet", "Connections appear here while the tunnel runs."),
                    Some("singbox") => ("No core output", "Messages from sing-box appear here while the tunnel runs."),
                    _ => ("No entries", "Events appear here as LoneShield works."),
                };
                ui.empty(tr(title)).icon(IconName::List).description(tr(text));
                return;
            }

            ui.card().fill().p(0).gap(0).children(|ui| {
                // Column headings, aligned with the row widths below.
                ui.row().w_fill().gap(12).px(16).py(10).items_center().bg_muted().children(|ui| {
                    ui.text(tr("Time")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(70);
                    ui.text(tr("Route")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(64);
                    ui.text(tr("Destination")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w_fill();
                    ui.text(tr("Protocol")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(84);
                    ui.text(tr("Duration")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(72);
                    ui.text(tr("Status")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(70);
                });
                ui.list(entries.len()).row_height(36).fill().show(|ui, i| {
                    let e = &entries[i];
                    ui.row().w_fill().h_fill().gap(12).px(16).items_center().children(|ui| {
                        ui.text(clock(e.ts)).mono().muted().w(70);
                        ui.row().w(64).children(|ui| match e.route.as_str() {
                            "DIRECT" => {
                                ui.badge(tr("Direct"));
                            }
                            "PROXY" => {
                                ui.badge(tr("Proxy")).success();
                            }
                            _ => {
                                ui.text(tr("—")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                            }
                        });
                        let main = if e.host.is_empty() { e.message.as_str() } else { e.host.as_str() };
                        if e.kind == "connection" {
                            ui.text(main).mono().w_fill().truncate().tooltip(main);
                        } else {
                        ui.text(if e.kind == "system" { tr_dynamic(main) } else { main.to_string() }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).w_fill().truncate().tooltip(main);
                        }
                        ui.text(if e.protocol.is_empty() { "—" } else { e.protocol.as_str() }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted().w(84);
                        ui.text(match e.duration_ms {
                            Some(d) if d >= 60_000 => if super::i18n::is_persian() { format!("{} دقیقه {} ثانیه", d / 60_000, (d % 60_000) / 1000) } else { format!("{}m {}s", d / 60_000, (d % 60_000) / 1000) },
                            Some(d) => if super::i18n::is_persian() { format!("{:.1} ثانیه", d as f64 / 1000.0) } else { format!("{:.1} s", d as f64 / 1000.0) },
                            None if e.status == "active" => tr("Open").into(),
                            None => "—".into(),
                        }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                        .muted()
                        .w(72);
                        ui.row().w(70).children(|ui| match e.status.as_str() {
                            "active" => {
                                ui.badge(tr("Active")).success();
                            }
                            "closed" => {
                                ui.badge(tr("Closed"));
                            }
                            "error" => {
                                ui.badge(tr("Error")).danger();
                            }
                            _ => {
                                ui.badge(tr("Info"));
                            }
                        });
                    });
                });
            });
        });
        if self.ctx.tunnel.snapshot().state == "connected" {
            ui.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    // ---------------------------------------------------------------- settings

    pub(crate) fn settings_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let mut draft: Settings = self.settings_draft.clone().unwrap_or_else(|| snap.settings.clone());
        let mut save_now: Option<Settings> = None;

        ui.scroll().fill().p(28).gap(20).children(|ui| {
            header(ui, tr("Settings"), tr("Protection, DNS, the sing-box core and updates."), |_| {});

            // Language selection is persisted with the rest of the settings.
            ui.card().w_fill().gap(12).children(|ui| {
                ui.heading(tr("Language")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.text(tr("Choose the language used throughout LoneShield.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                let languages = [("en".to_string(), "English"), ("fa".to_string(), "فارسی")];
                if ui.select(&mut draft.language, &languages).w(220.0).changed() {
                    save_now = Some(draft.clone());
                    self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            });

            // Protection
            ui.card().w_fill().gap(12).children(|ui| {
                ui.heading(tr("Protection")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                let mut failover = snap.settings.auto_failover;
                if ui.switch(&mut failover, tr("Automatically switch to a working server")).changed() {
                    let mut s = snap.settings.clone();
                    s.auto_failover = failover;
                    save_now = Some(s);
                }
                ui.text(tr("After repeated connection checks fail, LoneShield tests saved servers and reconnects through the fastest working one.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.separator();
                let mut ks = snap.settings.kill_switch;
                if ui.switch(&mut ks, tr("Kill switch")).changed() {
                    let mut s = snap.settings.clone();
                    s.kill_switch = ks;
                    save_now = Some(s);
                }
                ui.text(tr("While connected, block all traffic that does not go through the tunnel. Firewall defaults are restored when you disconnect.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                if let Some(err) = &snap.tunnel.kill_switch_error {
                    ui.alert(tr_dynamic(err)).danger().title(tr("Kill switch could not be enabled"));
                } else if snap.kill_switch_active {
                    ui.alert(tr("Traffic outside the tunnel is blocked.")).success().title(tr("Kill switch is active"));
                } else if snap.settings.kill_switch {
                    ui.alert(tr("It activates when you connect.")).title(tr("Kill switch is on"));
                }
                if snap.kill_switch_active && !running {
                    if ui.button(tr("Unlock network")).danger().clicked() {
                        let ctx = self.ctx.clone();
                        let app = self.app.clone();
                        if self.run(async move { commands::unlock_network(&ctx, app).await }).is_some() {
                            self.toast_ok("Network unlocked");
                        }
                    }
                }
                ui.separator();
                let mut auto = snap.settings.autostart;
                if ui.switch(&mut auto, tr("Start with Windows")).changed() {
                    let mut s = snap.settings.clone();
                    s.autostart = auto;
                    save_now = Some(s);
                }
                ui.text(tr("Starts at sign-in with administrator rights, minimised to the tray.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            });

            // DNS
            ui.card().w_fill().gap(12).children(|ui| {
                ui.heading(tr("DNS")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.text(tr("Iranian domains use the direct resolver. Other domains use the proxy resolver through the tunnel. Resolvers must be IP addresses.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, tr("Direct resolver"), |ui| {
                        ui.text_input(&mut draft.direct_dns).w_fill();
                    });
                    field_w(ui, None, tr("Proxy resolver"), |ui| {
                        ui.text_input(&mut draft.proxy_dns).w_fill();
                    });
                    field_w(ui, Some(200.0), tr("Proxy transport"), |ui| {
                        let options = [(DnsProxyType::Tls, tr("DNS over TLS")), (DnsProxyType::Udp, tr("UDP"))];
                        ui.select(&mut draft.proxy_dns_type, &options).w_fill();
                    });
                });
                ui.switch(&mut draft.ipv6, tr("IPv6 through the tunnel"));
            });

            // Core
            ui.card().w_fill().gap(12).children(|ui| {
                ui.heading(tr("sing-box core")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.row().w_fill().gap(8).items_end().children(|ui| {
                    field_w(ui, None, tr("Path to sing-box.exe"), |ui| {
                        ui.text_input(&mut draft.singbox_path).placeholder(tr("Empty: use the copy installed with LoneShield")).w_fill();
                    });
                    if ui.button(tr("Check")).loading(self.is_busy("singbox")).clicked() {
                        let ctx = self.ctx.clone();
                        self.spawn("singbox", async move { commands::check_singbox(&ctx).await.map(Done::SingBox) });
                    }
                });
                match (&self.singbox_version, &snap.singbox) {
                    (Some(v), _) => {
                        ui.text(v).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    }
                    (None, Some(p)) => {
                        ui.text(if super::i18n::is_persian() { format!("در حال استفاده از {p}") } else { format!("Using {p}") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    }
                    (None, None) => {
                        ui.alert(tr("sing-box.exe was not found.")).danger();
                    }
                }
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, Some(200.0), tr("Log level"), |ui| {
                        let levels = [
                            ("trace".to_string(), tr("Trace")),
                            ("debug".to_string(), tr("Debug")),
                            ("info".to_string(), tr("Info")),
                            ("warn".to_string(), tr("Warning")),
                            ("error".to_string(), tr("Error")),
                        ];
                        ui.select(&mut draft.log_level, &levels).w_fill();
                    });
                    field_w(ui, Some(160.0), tr("TUN MTU"), |ui| {
                        ui.number_input(&mut draft.mtu, 1280..=9000).w_fill();
                    });
                });
            });

            // Proxy mode
            ui.card().w_fill().gap(12).children(|ui| {
                ui.heading(tr("Proxy mode")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.text(tr("In Proxy mode LoneShield opens a SOCKS5 and HTTP proxy on this computer instead of a system-wide tunnel.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                ui.row().w_fill().gap(12).items_end().children(|ui| {
                    field_w(ui, Some(160.0), tr("Port"), |ui| {
                        ui.number_input(&mut draft.proxy_port, 1..=65535).w_fill();
                    });
                    ui.text(if super::i18n::is_persian() { format!("نشانی: 127.0.0.1:{}", draft.proxy_port) } else { format!("Address: 127.0.0.1:{}", draft.proxy_port) }).mono().muted();
                });
            });

            // Rule-set sources
            ui.card().w_fill().gap(12).children(|ui| {
                ui.heading(tr("Rule-set sources")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.field(tr("GeoIP (Iran)")).children(|ui| {
                    ui.text_input(&mut draft.geoip_url).w_fill();
                });
                ui.field(tr("Geosite (Iranian domains)")).children(|ui| {
                    ui.text_input(&mut draft.geosite_url).w_fill();
                });
                ui.switch(&mut draft.auto_update_datasets, tr("Update daily"));
            });

            let dirty = draft != snap.settings;
            if dirty {
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Discard")).ghost().clicked() {
                        draft = snap.settings.clone();
                    }
                    if ui.button(tr("Save settings")).primary().clicked() {
                        save_now = Some(draft.clone());
                    }
                });
            }

            // Updates
            ui.card().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.heading(tr("Updates")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                        ui.text(if super::i18n::is_persian() { format!("نسخهٔ LoneShield {}", env!("CARGO_PKG_VERSION")) } else { format!("LoneShield {}", env!("CARGO_PKG_VERSION")) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    });
                    if ui.button(tr("Check for updates")).loading(self.is_busy("update")).clicked() {
                        let ctx = self.ctx.clone();
                        self.spawn("update", async move { commands::check_update(&ctx).await.map(Done::Update) });
                    }
                });
                let mut install: Option<String> = None;
                if let Some(info) = &self.update_info {
                    if info.update_available {
                        ui.alert(if super::i18n::is_persian() {
                            format!("نسخهٔ {} در دسترس است. به‌روزرسانی آن را دریافت و نصب می‌کند و LoneShield را دوباره راه‌اندازی می‌کند{}.", info.latest, if running { "؛ ابتدا اتصال قطع می‌شود" } else { "" })
                        } else {
                            format!("Version {} is available. Update now downloads it, installs it and restarts LoneShield{}.", info.latest, if running { "; you are disconnected first" } else { "" })
                        })
                        .success()
                        .title(tr("Update available"));
                        ui.row().gap(8).items_center().children(|ui| {
                            if let Some(url) = &info.installer_url {
                                if ui.button(tr("Update now")).icon(IconName::Download).primary().loading(self.is_busy("install")).clicked() {
                                    install = Some(url.clone());
                                }
                            }
                            if ui.button(tr("Release notes")).link().clicked() {
                                let _ = std::process::Command::new("explorer").arg(&info.url).spawn();
                            }
                        });
                    } else {
                        ui.text(tr("You have the latest version.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                    }
                }
                if install.is_some() {
                    // Same flow as at start-up: the splash screen shows the download and install.
                    if let Some(info) = self.update_info.clone() {
                        self.start_install(info);
                    }
                }
                ui.separator();
                let mut auto = snap.settings.auto_update;
                if ui.switch(&mut auto, tr("Install updates automatically")).changed() {
                    let mut s = snap.settings.clone();
                    s.auto_update = auto;
                    save_now = Some(s);
                }
                ui.text(tr("At start-up, LoneShield checks GitHub and installs a new version while you are disconnected.")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
                        ui.text(if snap.elevated { tr("Running as administrator.") } else { tr("Not running as administrator: TUN mode is unavailable.") }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            });
        });

        if let Some(s) = save_now {
            let ctx = self.ctx.clone();
            let app = self.app.clone();
            if self.run(async move { commands::save_settings(&ctx, app, s).await }).is_some() {
                self.settings_draft = None;
                self.toast_ok("Settings saved");
                return;
            }
        }
        self.settings_draft = if draft != snap.settings { Some(draft) } else { None };
    }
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
