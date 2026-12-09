//! Network insight pages: Internet health (Reality Check), Networks (ISP intelligence), Smart DNS,
//! the Real Connection Benchmark, App compatibility, Live connections (the inspector) and the
//! network Timeline.

use super::kit::{self, card_title, hint, icon_tile, inset, panel, route_tag, tag, tag_neutral, AMBER, DIRECT, GREEN, PROXY, RED, TEXT_FAINT, TEXT_MUTED};
use super::pages::{field_w, format_bytes, format_time};
use super::{Done, LoneShield, Snap};
use crate::bench::{Mode as BenchMode, Plan};
use crate::compat::{Kind, Verdict};
use crate::dnsintel::{Proto, Resolver};
use crate::health::{HealthReport, HealthStatus, Probe, RegionResult};
use crate::netid::NetKind;
use crate::timeline::{Cat, Level};
use cpui::{Color, IconName, Rect, Sizing, TableColumn, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Page state the app owns.
pub struct InsState {
    // Smart DNS
    pub dns_name: String,
    pub dns_addr: String,
    pub dns_proto: Proto,
    pub dns_direct: bool,
    pub dns_proxy: bool,
    pub whoami: Option<Result<Vec<std::net::IpAddr>, String>>,
    pub dns_cache: Option<usize>,
    // Benchmark: "" is the plain connection.
    pub bench_server: String,
    pub bench_mode: BenchMode,
    pub bench_custom: Plan,
    pub bench_minutes: u32,
    pub bench_cancel: Option<Arc<AtomicBool>>,
    pub bench_last: Option<crate::bench::Result_>,
    // App compatibility: "" is a custom test.
    pub compat_profile: String,
    pub compat_program: String,
    pub compat_custom: String,
    pub compat_report: Option<crate::compat::Report>,
    // Live connections
    pub conn_search: String,
    pub conn_closed: bool,
    pub conn_route: Option<&'static str>,
    // Timeline
    pub tl_range: u8,
    pub tl_level: Level,
    pub tl_hidden: Vec<Cat>,
    pub tl_search: String,
    pub tl_net: String,
    pub tl_private: bool,
    pub pending_export: Option<String>,
}

impl Default for InsState {
    fn default() -> Self {
        InsState {
            dns_name: String::new(),
            dns_addr: String::new(),
            dns_proto: Proto::Udp,
            dns_direct: false,
            dns_proxy: false,
            whoami: None,
            dns_cache: None,
            bench_server: String::new(),
            bench_mode: BenchMode::Quick,
            bench_custom: Plan::of(BenchMode::Custom),
            bench_minutes: 3,
            bench_cancel: None,
            bench_last: None,
            compat_profile: "browser".into(),
            compat_program: String::new(),
            compat_custom: String::new(),
            compat_report: None,
            conn_search: String::new(),
            conn_closed: false,
            conn_route: None,
            tl_range: 1,
            tl_level: Level::Info,
            tl_hidden: Vec::new(),
            tl_search: String::new(),
            tl_net: String::new(),
            tl_private: true,
            pending_export: None,
        }
    }
}

fn ms(v: Option<u64>) -> String {
    v.map(|x| format!("{x} ms")).unwrap_or_else(|| "—".into())
}

fn mbps(v: Option<u64>) -> String {
    v.map(|b| format!("{:.1}", b as f64 * 8.0 / 1e6)).unwrap_or_else(|| "—".into())
}

pub(crate) fn status_color(s: HealthStatus) -> Color {
    match s {
        HealthStatus::Excellent | HealthStatus::Good => GREEN,
        HealthStatus::Degraded | HealthStatus::Unstable => AMBER,
        HealthStatus::Critical | HealthStatus::Offline => RED,
    }
}

fn level_look(l: Level) -> (IconName, Color) {
    match l {
        Level::Info => (IconName::Info, DIRECT),
        Level::Warning => (IconName::Warning, AMBER),
        Level::Error => (IconName::Error, RED),
    }
}

fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::FullyCompatible => GREEN,
        Verdict::PartiallyCompatible | Verdict::IssuesDetected => AMBER,
        Verdict::Unverified => TEXT_MUTED,
        Verdict::Failed => RED,
    }
}

/// A label and a value on one line.
fn pair(ui: &mut Ui<'_>, k: &str, v: impl std::fmt::Display) {
    ui.row().w_fill().gap(10).children(|ui| {
        ui.text(k).text_sm().font_semibold().w(130);
        ui.text(v).text_sm().w_fill();
    });
}

fn probes_table(ui: &mut Ui<'_>, r: &RegionResult) {
    let columns = [TableColumn::new(super::i18n::tr("Site")).w_fill(), TableColumn::new(super::i18n::tr("DNS")).w(70), TableColumn::new(super::i18n::tr("Connect")).w(76), TableColumn::new(super::i18n::tr("TLS")).w(70), TableColumn::new(super::i18n::tr("First byte")).w(84), TableColumn::new(super::i18n::tr("Result")).w(150)];
    let rows: Vec<&Probe> = r.probes.iter().collect();
    let height = kit::table_height(ui, rows.len());
    ui.table(&columns, rows.len()).h(height).show(|row, i| {
        let p = rows[i];
        row.text(&p.host).mono().text_sm().truncate();
        row.text(ms(p.dns_ms)).mono().text_sm().text_color(TEXT_MUTED);
        let tcp = if p.intercepted { "local".to_string() } else { ms(p.tcp_ms) };
        row.text(tcp).mono().text_sm().text_color(TEXT_MUTED).tooltip(if p.intercepted { "A tunnel on this PC accepted the connection itself, so the time to connect says nothing about the internet; the TLS time does." } else { "Time to open the TCP connection" });
        row.text(ms(p.tls_ms)).mono().text_sm().text_color(TEXT_MUTED);
        row.text(ms(p.ttfb_ms)).mono().text_sm().text_color(TEXT_MUTED);
        row.cell(|ui| {
            if p.ok() {
                tag(ui, &format!("OK · HTTP {}", p.status.unwrap_or(0)), GREEN);
            } else {
                let stage = p.failed_at.map(|s| super::i18n::tr_dynamic(s.label())).unwrap_or_else(|| super::i18n::tr("HTTP status").to_string());
                let ((), r) = ui.row().children_with_response(|ui| tag(ui, &format!("Failed: {stage}"), RED));
                ui.tooltip(&r, p.error.clone().unwrap_or_else(|| format!("HTTP {}", p.status.unwrap_or(0))));
            }
        });
    });
    if let Some((lost, n, median, jitter)) = r.stability {
        hint(ui, format_args!("Stability: {lost} of {n} repeated requests failed · median {} · variation {}", ms(median), ms(jitter)));
    }
}

impl LoneShield {
    // ---------------------------------------------------------------- Internet health

    pub(crate) fn start_reality_check(&mut self) {
        if self.is_busy("health") {
            return;
        }
        let ctx = self.ctx.clone();
        self.spawn("health", async move {
            let r = crate::insight::reality_check(&ctx, true).await;
            Ok(Done::Toast(format!("Internet health: {}", r.status.label())))
        });
    }

    pub(crate) fn health_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let busy = self.is_busy("health");
        let last: Option<HealthReport> = self.ctx.health.last.lock().unwrap().clone();
        let points: Vec<crate::health::HealthPoint> = self.ctx.health.points.lock().unwrap().iter().rev().take(96).rev().cloned().collect();
        let mut run = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "Internet health", "Whether the internet really works, layer by layer: name lookups, connections, secure handshakes, answers and transfers, for Iranian and international sites.", |ui| {
                if ui.button(super::i18n::tr("Run full check")).icon(IconName::Play).primary().loading(busy).clicked() {
                    run = true;
                }
            });
            if busy {
                inset(ui).children(|ui| {
                    ui.text(super::i18n::tr("Testing six sites, a download, the connection's stability and your network…")).font_semibold();
                    hint(ui, "About 20 seconds. Nothing is changed and your connection is not interrupted.");
                });
            }
            match &last {
                None if !busy => {
                    panel(ui).children(|ui| {
                        ui.empty(super::i18n::tr("Not checked yet")).icon(IconName::Globe).description(super::i18n::tr("Run a full check. A light check also runs every 10 minutes in the background and is recorded below and on the Timeline."));
                    });
                }
                None => {}
                Some(r) => {
                    let color = status_color(r.status);
                    panel(ui).children(|ui| {
                        ui.row().w_fill().gap(14).items_center().children(|ui| {
                            icon_tile(ui, if r.status >= HealthStatus::Good { IconName::ShieldCheck } else { IconName::Warning }, color, 44.0);
                            ui.column().w_fill().gap(3).children(|ui| {
                                ui.row().gap(10).items_center().children(|ui| {
                                    ui.text(super::i18n::tr_dynamic(r.status.label())).text_size(20).font_extrabold().text_color(color);
                                    tag_neutral(ui, if r.full { "Full check" } else { "Light check" });
                                });
                                ui.text(&r.diagnosis);
                                hint(ui, format_args!("{} · tested {}{}", format_time(Some(r.ts)), r.path, r.net.as_deref().map(|k| format!(" · on {}", crate::insight::network_name(&self.ctx, k))).unwrap_or_default()));
                            });
                        });
                        if !r.conditions.is_empty() {
                            ui.flow().w_fill().gap(6).children(|ui| {
                                for c in &r.conditions {
                                    tag(ui, c.label(), color);
                                }
                            });
                        }
                        if r.domestic.intercepted() || r.international.intercepted() {
                            hint(ui, "A tunnel on this PC answers connections itself, so reach times below are measured to the secure handshake.");
                        }
                    });
                    ui.grid(170).w_fill().gap(14).children(|ui| {
                        kit::stat(ui, IconName::Home, DIRECT, "Iranian sites: reach", &r.domestic.tcp_ms().map(|v| v.to_string()).unwrap_or_else(|| "—".into()), "ms", false);
                        kit::stat(ui, IconName::Globe, PROXY, "International: reach", &r.international.tcp_ms().map(|v| v.to_string()).unwrap_or_else(|| "—".into()), "ms", false);
                        kit::stat(ui, IconName::Database, kit::MIXED, "Name lookup", &r.domestic.dns_ms().max(r.international.dns_ms()).map(|v| v.to_string()).unwrap_or_else(|| "—".into()), "ms", false);
                        kit::stat(ui, IconName::Download, GREEN, "International transfer", &mbps(r.international.rate()), "Mbit/s", false);
                    });
                    for (title, region) in [("Iranian sites", &r.domestic), ("International sites", &r.international)] {
                        panel(ui).children(|ui| {
                            card_title(ui, title, Some(&format!("{} of {} answered", region.ok_count(), region.probes.len())));
                            probes_table(ui, region);
                        });
                    }
                    if r.full {
                        panel(ui).children(|ui| {
                            card_title(ui, "This PC's network", None);
                            pair(ui, "Network adapter", match r.adapter_up {
                                Some(true) => "Connected",
                                Some(false) => "No connected adapter",
                                None => "Not read",
                            });
                            pair(ui, "Router", match &r.gateway {
                                Some((ip, true)) => format!("{ip} answers"),
                                Some((ip, false)) => format!("{ip} does not answer (many routers ignore ping; not a fault by itself)"),
                                None => "Not found".into(),
                            });
                        });
                    }
                }
            }
            panel(ui).children(|ui| {
                card_title(ui, "Recent checks", Some(&format!("{} recorded", points.len())));
                if points.is_empty() {
                    hint(ui, "No checks recorded yet.");
                    return;
                }
                let chart = ui.canvas(Sizing::FILL, 36).paint(|p| {
                    let (w, h) = p.size();
                    let slot = w / points.len().max(1) as f32;
                    for (i, pt) in points.iter().enumerate() {
                        let frac = if pt.total == 0 { 0.0 } else { pt.ok as f32 / pt.total as f32 };
                        let bh = (h * (0.35 + 0.65 * frac)).max(3.0);
                        p.rect(Rect::new(i as f32 * slot + 1.0, h - bh, (slot - 2.0).max(1.0), bh), status_color(pt.status));
                    }
                });
                if let Some((x, _)) = ui.pointer().filter(|_| chart.hovered()) {
                    let rr = chart.rect();
                    let i = (((x - rr.x) / rr.w) * points.len() as f32).floor().clamp(0.0, points.len() as f32 - 1.0) as usize;
                    let pt = &points[i];
                    ui.tooltip(&chart, format_args!("{} · {} · {} of {} sites · Iranian {} · international {}", format_time(Some(pt.ts)), pt.status.label(), pt.ok, pt.total, ms(pt.domestic_ms), ms(pt.international_ms)));
                }
                hint(ui, "Each bar is one check, coloured by its result; taller means more sites answered. Hover for details.");
            });
            let _ = snap;
        });
        if run {
            self.start_reality_check();
        }
        if busy {
            ui.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    // ---------------------------------------------------------------- Networks

    pub(crate) fn networks_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let current = self.ctx.network.lock().unwrap().clone();
        let networks = self.ctx.data.lock().unwrap().networks.clone();
        let isp = self.ctx.isp.lock().unwrap().clone();
        let points: Vec<crate::health::HealthPoint> = self.ctx.health.points.lock().unwrap().iter().cloned().collect();
        let disconnected = matches!(snap.tunnel.state.as_str(), "disconnected" | "error");
        let mut change: Option<(String, Option<NetKind>, Option<Option<String>>)> = None;
        let mut forget: Option<String> = None;
        let mut lookup = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "Networks", "The networks this PC uses, what kind each is, its provider, how well it works, and the profile LoneShield switches to when you join it.", |_| {});
            panel(ui).children(|ui| {
                let Some(id) = &current else {
                    ui.empty(super::i18n::tr("No network")).icon(IconName::WifiOff).description(super::i18n::tr("Windows reports no network with a route to the internet."));
                    return;
                };
                let known = networks.iter().find(|n| n.key == id.key).cloned();
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    icon_tile(ui, if id.media.contains("802.11") { IconName::Wifi } else if id.media.to_ascii_lowercase().contains("wireless wan") { IconName::Smartphone } else { IconName::Monitor }, DIRECT, 40.0);
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(known.as_ref().map(|k| k.name.as_str()).unwrap_or(&id.name)).text_size(17).font_bold();
                        hint(ui, format_args!("Current network · {}", id.connection_type()));
                    });
                });
                inset(ui).gap(6).children(|ui| {
                    pair(ui, "Adapter", format!("{} ({})", id.adapter, id.description));
                    pair(ui, "Link speed", if id.link_speed.is_empty() { "—" } else { &id.link_speed });
                    pair(ui, "Router", &id.gateway);
                    pair(ui, "Windows category", if id.category.is_empty() { "—" } else { &id.category });
                    pair(ui, "IPv6", if id.ipv6 { "Has a public IPv6 address" } else { "No public IPv6 address" });
                });
                if let Some(k) = known {
                    ui.row().w_fill().gap(12).items_end().children(|ui| {
                        field_w(ui, None, "Kind of network", |ui| {
                            let mut kind = k.kind;
                            let opts: Vec<(NetKind, String)> = NetKind::ALL.iter().map(|x| (*x, super::i18n::tr_dynamic(x.label()))).collect();
                            if ui.select(&mut kind, &opts).w_fill().changed() {
                                change = Some((k.key.clone(), Some(kind), None));
                            }
                        });
                        field_w(ui, None, "Profile when you join it", |ui| {
                            let mut sel = k.usage_profile.clone().unwrap_or_default();
                            let mut opts: Vec<(String, String)> = vec![(String::new(), super::i18n::tr("Keep the current profile").into())];
                            opts.extend(snap.usage_profiles.iter().map(|p| (p.id.clone(), p.name.clone())));
                            if ui.select(&mut sel, &opts).w_fill().changed() {
                                change = Some((k.key.clone(), None, Some((!sel.is_empty()).then_some(sel))));
                            }
                        });
                    });
                    hint(ui, "When a profile is chosen, LoneShield switches to it as soon as this network appears (and reconnects if connected).");
                }
            });

            panel(ui).children(|ui| {
                card_title(ui, "Internet provider", Some("Looked up only when you ask"));
                let stored = current.as_ref().and_then(|c| networks.iter().find(|n| n.key == c.key)).and_then(|n| n.isp.clone().map(|i| (i, n.asn.clone())));
                match (&isp, &stored) {
                    (Some(i), _) => {
                        pair(ui, "Provider", &i.org);
                        pair(ui, "Network (ASN)", i.asn.as_deref().unwrap_or("—"));
                        pair(ui, "Public address", &i.ip);
                        pair(ui, "Country", &i.country);
                    }
                    (None, Some((name, asn))) => {
                        pair(ui, "Provider", name);
                        pair(ui, "Network (ASN)", asn.as_deref().unwrap_or("—"));
                    }
                    (None, None) => hint(ui, "Unknown for this network."),
                }
                ui.row().gap(10).items_center().children(|ui| {
                    if ui.button(super::i18n::tr("Look up provider")).icon(IconName::Search).outline().small().disabled(!disconnected || current.is_none()).loading(self.is_busy("isp")).tooltip(if disconnected { "Asks ipinfo.io once for your public address and its provider" } else { "Disconnect first: connected, the lookup would see your server" }).clicked() {
                        lookup = true;
                    }
                    hint(ui, "Your public address goes to ipinfo.io for this one request. The result stays on this computer.");
                });
            });

            panel(ui).children(|ui| {
                card_title(ui, "Known networks", Some(&format!("{}", networks.len())));
                if networks.is_empty() {
                    hint(ui, "None yet.");
                    return;
                }
                let mut list = networks.clone();
                list.sort_by_key(|n| std::cmp::Reverse(n.last_seen));
                let columns = [TableColumn::new(super::i18n::tr("Network")).w_fill(), TableColumn::new(super::i18n::tr("Kind")).w(110), TableColumn::new(super::i18n::tr("Provider")).w(110), TableColumn::new(super::i18n::tr("Health")).w(140), TableColumn::new(super::i18n::tr("Last used")).w(110), TableColumn::new(super::i18n::tr("")).w(70)];
                let height = kit::table_height(ui, list.len());
                ui.table(&columns, list.len()).h(height).show(|row, i| {
                    let n = &list[i];
                    let here = current.as_ref().map(|c| c.key == n.key).unwrap_or(false);
                    row.text(format!("{}{}", n.name, if here { "  (current)" } else { "" })).font_semibold().truncate().tooltip(format!("{} · first seen {}", n.identity.connection_type(), format_time(Some(n.first_seen))).as_str());
                    row.text(super::i18n::tr_dynamic(n.kind.label())).text_sm();
                    row.text(n.isp.clone().unwrap_or_else(|| "—".into())).text_sm().truncate();
                    let mine: Vec<&crate::health::HealthPoint> = points.iter().filter(|p| p.net.as_deref() == Some(n.key.as_str())).collect();
                    let health = if mine.is_empty() {
                        "No checks".to_string()
                    } else {
                        let good = mine.iter().filter(|p| p.status >= HealthStatus::Good).count();
                        let mut lat: Vec<u64> = mine.iter().filter_map(|p| p.international_ms).collect();
                        lat.sort_unstable();
                        format!("{:.0}% good · {}", good as f64 * 100.0 / mine.len() as f64, ms(lat.get(lat.len() / 2).copied()))
                    };
                    row.text(health).text_sm().text_color(TEXT_MUTED).tooltip(super::i18n::tr("Share of health checks on this network that were Good or Excellent, and the median time to reach international sites"));
                    row.text(format_time(Some(n.last_seen))).text_sm().text_color(TEXT_MUTED);
                    row.cell(|ui| {
                        if !here && ui.button(super::i18n::tr("Forget")).small().ghost().clicked() {
                            forget = Some(n.key.clone());
                        }
                    });
                });
            });
        });
        if let Some((key, kind, profile)) = change {
            let r = crate::insight::update_network(&self.ctx, &key, |n| {
                if let Some(k) = kind {
                    n.kind = k;
                }
                if let Some(p) = profile {
                    n.usage_profile = p;
                }
            });
            if let Err(e) = r {
                self.toast_err(e);
            }
        }
        if let Some(key) = forget {
            match crate::insight::forget_network(&self.ctx, &key) {
                Ok(()) => self.toast_ok("Network forgotten"),
                Err(e) => self.toast_err(e),
            }
        }
        if lookup {
            let ctx = self.ctx.clone();
            self.spawn("isp", async move { crate::insight::lookup_isp(&ctx).await.map(|i| Done::Toast(format!("Provider: {}", i.org))) });
        }
    }

    // ---------------------------------------------------------------- Smart DNS

    pub(crate) fn dns_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let health = self.ctx.dns_health.lock().unwrap().clone();
        let in_use = self.ctx.dns_in_use.lock().unwrap().clone();
        let resolvers = snap.settings.dns_resolvers.clone();
        let mut new_list: Option<Vec<Resolver>> = None;
        let mut test = false;
        let mut leak = false;
        let mut cache: Option<bool> = None;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "Smart DNS", "Your DNS resolvers: how fast and reliable they are, whether their answers are correct, and which ones LoneShield uses.", |ui| {
                if ui.button(super::i18n::tr("Test all")).icon(IconName::Play).primary().loading(self.is_busy("dns")).disabled(resolvers.iter().all(|r| !r.enabled)).clicked() {
                    test = true;
                }
            });
            panel(ui).children(|ui| {
                card_title(ui, "How LoneShield resolves names", None);
                pair(ui, "Iranian sites", if snap.settings.direct_dns.trim() == crate::model::AUTO_DNS {
                    match &in_use {
                        Some(ip) if snap.running() => format!("Automatic, now {ip}"),
                        _ => "Automatic (chosen when you connect)".into(),
                    }
                } else {
                    snap.settings.direct_dns.clone()
                });
                pair(ui, "Everything else", format!("{} through the proxy ({})", snap.settings.proxy_dns, match snap.settings.proxy_dns_type {
                    crate::model::DnsProxyType::Tls => "DNS over TLS",
                    _ => "UDP",
                }));
                let best_direct = crate::dnsintel::choose(&resolvers, &health, true, None);
                let best_proxy = crate::dnsintel::choose(&resolvers, &health, false, None);
                pair(ui, "Best tested", format!("direct {} · proxy {}", best_direct.as_deref().unwrap_or("none yet"), best_proxy.as_deref().unwrap_or("none yet")));
                let mut auto = snap.settings.dns_auto_direct;
                if ui.switch(&mut auto, super::i18n::tr("Pick the best tested Iranian resolver automatically")).changed() {
                    self.update_settings(|s| s.dns_auto_direct = auto);
                }
                hint(ui, "Used when the direct resolver in Settings is \"auto\"; without a recent test, your network's own resolver is used. Applies when you connect.");
                let mut private = snap.settings.dns_private;
                if ui.switch(&mut private, super::i18n::tr("Private DNS: never ask the direct resolver about non-Iranian names")).changed() {
                    self.update_settings(|s| s.dns_private = private);
                }
                hint(ui, "More private: your provider does not see which foreign sites you look up. Iranian services on non-.ir domains may then be reached through foreign addresses. Saved in the active profile; applies at the next connection.");
            });

            // A filtered resolver disagrees with the others by definition; its tag already says so.
            let filtered = |id: &str| health.iter().filter(|h| h.id == id).max_by_key(|h| h.ts).map(|h| h.filtered).unwrap_or(false);
            for (id, name) in crate::dnsintel::inconsistent(&health).into_iter().filter(|(id, _)| !filtered(id)) {
                let rname = resolvers.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or(id);
                ui.alert(format_args!("{rname} answered {name} differently from most other resolvers. It may be redirected or filtered.")).warning();
            }

            panel(ui).children(|ui| {
                card_title(ui, "Resolvers", Some("Reachable and correct are shown apart"));
                let columns = [TableColumn::new(super::i18n::tr("On")).w(50), TableColumn::new(super::i18n::tr("Resolver")).w_fill(), TableColumn::new(super::i18n::tr("Address")).w(150), TableColumn::new(super::i18n::tr("Use")).w(60), TableColumn::new(super::i18n::tr("Speed")).w(64), TableColumn::new(super::i18n::tr("Checks")).w(150), TableColumn::new(super::i18n::tr("")).w(70)];
                let height = kit::table_height(ui, resolvers.len());
                let mut toggle: Option<(usize, bool)> = None;
                let mut remove: Option<usize> = None;
                ui.table(&columns, resolvers.len()).h(height).show(|row, i| {
                    let r = &resolvers[i];
                    let h = health.iter().filter(|h| h.id == r.id).max_by_key(|h| h.ts);
                    row.cell(|ui| {
                        let mut on = r.enabled;
                        if ui.switch(&mut on, super::i18n::tr("")).changed() {
                            toggle = Some((i, on));
                        }
                    });
                    row.text(&r.name).font_semibold().truncate().tooltip(r.name.as_str());
                    let short = match r.proto {
                        Proto::Udp => "",
                        Proto::Tls => " · DoT",
                        Proto::Https => " · DoH",
                    };
                    row.text(format!("{}{short}", r.address)).mono().text_sm().truncate().tooltip(format!("{} ({})", r.address, r.proto.label()).as_str());
                    row.text(match (r.direct, r.proxy) {
                        (true, true) => "Both",
                        (true, false) => "Direct",
                        (false, true) => "Proxy",
                        _ => "Test only",
                    })
                    .text_sm()
                    .text_color(TEXT_MUTED);
                    let detail = match h {
                        None => "Not tested yet".to_string(),
                        Some(h) => format!("Answered {} of {} test questions{}{}, {}", h.answered, h.asked, if h.path.is_empty() { String::new() } else { format!(", asked {}", h.path) }, h.error.as_ref().map(|e| format!("; last error: {e}")).unwrap_or_default(), format_time(Some(h.ts))),
                    };
                    row.text(h.map(|h| ms(h.median_ms)).unwrap_or_else(|| "—".into())).mono().text_sm().tooltip(detail.as_str());
                    row.cell(|ui| {
                        ui.row().gap(4).children(|ui| match h {
                            None => {}
                            Some(h) if !h.reachable() => tag(ui, "No answer", RED),
                            Some(h) => {
                                if h.filtered {
                                    tag(ui, "Filtered", RED);
                                } else {
                                    tag(ui, "Correct", GREEN);
                                }
                                match h.iranian_ok {
                                    Some(true) => tag(ui, ".ir", DIRECT),
                                    Some(false) => tag_neutral(ui, "no .ir"),
                                    None => {}
                                }
                                if h.ipv6 == Some(true) {
                                    tag_neutral(ui, "IPv6");
                                }
                            }
                        });
                    });
                    row.cell(|ui| {
                        if ui.button(super::i18n::tr("Remove")).small().ghost().clicked() {
                            remove = Some(i);
                        }
                    });
                });
                hint(ui, "Filtered: answers blocked foreign sites with the filter's address, so it cannot be used for them. .ir: resolves Iranian names that only Iranian resolvers answer, which the direct resolver needs.");
                hint(ui, "Proxy resolvers are tested through your active server, as the tunnel uses them. Direct ones are tested from this PC, and only while disconnected: a running tunnel keeps DNS queries from leaving any other way.");
                if let Some((i, on)) = toggle {
                    let mut l = resolvers.clone();
                    l[i].enabled = on;
                    new_list = Some(l);
                }
                if let Some(i) = remove {
                    let mut l = resolvers.clone();
                    l.remove(i);
                    new_list = Some(l);
                }

                ui.text(super::i18n::tr("Add a resolver")).font_semibold();
                let mut add = false;
                ui.row().w_fill().gap(10).items_end().children(|ui| {
                    field_w(ui, Some(160.0), "Name", |ui| {
                        ui.text_input(&mut self.ins.dns_name).placeholder(super::i18n::tr("My resolver")).w_fill();
                    });
                    field_w(ui, None, "Address", |ui| {
                        if ui.text_input(&mut self.ins.dns_addr).placeholder(super::i18n::tr("1.1.1.1 or dns.example.com (HTTPS)")).w_fill().submitted() {
                            add = true;
                        }
                    });
                    field_w(ui, Some(150.0), "Protocol", |ui| {
                        let opts = [
                            (Proto::Udp, super::i18n::tr_dynamic(Proto::Udp.label())),
                            (Proto::Tls, super::i18n::tr_dynamic(Proto::Tls.label())),
                            (Proto::Https, super::i18n::tr_dynamic(Proto::Https.label())),
                        ];
                        ui.select(&mut self.ins.dns_proto, &opts).w_fill();
                    });
                    if ui.button(super::i18n::tr("Add")).icon(IconName::Plus).outline().clicked() {
                        add = true;
                    }
                });
                ui.row().gap(16).children(|ui| {
                    ui.checkbox(&mut self.ins.dns_direct, super::i18n::tr("Candidate for Iranian sites"));
                    ui.checkbox(&mut self.ins.dns_proxy, super::i18n::tr("Candidate for everything else"));
                });
                if add {
                    let r = Resolver { id: crate::model::new_id(), name: self.ins.dns_name.trim().to_string(), address: self.ins.dns_addr.trim().to_string(), proto: self.ins.dns_proto, enabled: true, direct: self.ins.dns_direct, proxy: self.ins.dns_proxy };
                    match crate::dnsintel::validate(&r) {
                        Ok(()) => {
                            let mut l = resolvers.clone();
                            l.push(r);
                            new_list = Some(l);
                            self.ins.dns_name.clear();
                            self.ins.dns_addr.clear();
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
                if ui.button(super::i18n::tr("Restore the default list")).small().ghost().clicked() {
                    new_list = Some(crate::dnsintel::defaults());
                }
            });

            panel(ui).children(|ui| {
                card_title(ui, "Leak test", None);
                hint(ui, "Asks a name whose answer is the address of whoever looked it up on the internet: the resolver your queries actually reach.");
                if ui.button(super::i18n::tr("Run leak test")).outline().small().loading(self.is_busy("whoami")).clicked() {
                    leak = true;
                }
                match &self.ins.whoami {
                    None => {}
                    Some(Err(e)) => hint(ui, format_args!("No answer: {e}")),
                    Some(Ok(ips)) => {
                        let list = ips.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
                        pair(ui, "Seen from", &list);
                        hint(ui, if snap.running() {
                            if snap.settings.dns_private {
                                "Connected with private DNS: this should be a resolver abroad, not your provider's."
                            } else {
                                "Connected: names not known to be Iranian are first asked of the direct resolver, so an Iranian address here is expected unless Private DNS is on."
                            }
                        } else {
                            "Not connected: this is the resolver your network uses."
                        });
                    }
                }
            });

            panel(ui).children(|ui| {
                card_title(ui, "Windows DNS cache", None);
                ui.row().gap(10).items_center().children(|ui| {
                    if ui.button(super::i18n::tr("Count entries")).small().outline().loading(self.is_busy("dnscache")).clicked() {
                        cache = Some(false);
                    }
                    if ui.button(super::i18n::tr("Clear the cache")).small().outline().loading(self.is_busy("dnscache")).clicked() {
                        cache = Some(true);
                    }
                    if let Some(n) = self.ins.dns_cache {
                        hint(ui, format_args!("{n} entries"));
                    }
                });
                hint(ui, "Clearing it makes Windows ask again, which helps after changing DNS or routing rules.");
            });
        });
        if let Some(l) = new_list {
            self.update_settings(|s| s.dns_resolvers = l);
        }
        if test {
            let ctx = self.ctx.clone();
            self.spawn("dns", async move {
                let run = crate::insight::test_resolvers(&ctx).await;
                let r = &run.results;
                let mut text = format!("{} of {} resolvers answered", r.iter().filter(|h| h.reachable()).count(), r.len());
                if run.skipped > 0 {
                    text.push_str(&format!("; {} direct resolvers were not tested while connected", run.skipped));
                }
                Ok(Done::Toast(text))
            });
        }
        if leak {
            self.spawn("whoami", async move { Ok(Done::Whoami(crate::dnsintel::whoami().await)) });
        }
        if let Some(clear) = cache {
            self.spawn("dnscache", async move {
                tokio::task::spawn_blocking(move || {
                    if clear {
                        crate::dnsintel::clear_windows_cache()?;
                    }
                    crate::dnsintel::windows_cache_count()
                })
                .await
                .map_err(|e| e.to_string())?
                .map(Done::DnsCache)
            });
        }
    }

    // ---------------------------------------------------------------- Benchmark

    fn bench_plan(&self) -> Plan {
        match self.ins.bench_mode {
            BenchMode::Custom => self.ins.bench_custom.clone(),
            BenchMode::Stability => Plan { minutes: self.ins.bench_minutes.clamp(1, 30), ..Plan::of(BenchMode::Stability) },
            m => Plan::of(m),
        }
    }

    fn start_benchmark(&mut self) {
        if self.is_busy("bench") {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.ins.bench_cancel = Some(cancel.clone());
        let server = (!self.ins.bench_server.is_empty()).then(|| self.ins.bench_server.clone());
        let plan = self.bench_plan();
        let ctx = self.ctx.clone();
        self.spawn("bench", async move { Ok(Done::Bench(crate::insight::benchmark(&ctx, server, plan, cancel).await)) });
    }

    pub(crate) fn bench_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = self.is_busy("bench");
        let history: Vec<crate::bench::Result_> = self.ctx.bench.list.lock().unwrap().clone();
        let mut start = false;
        let mut confirm = false;
        let mut clear = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "Benchmark", "What using a server is really like: set-up time, secure handshake, first byte, downloads that start fast and then slow down, uploads, jitter and failures. Not just its ping.", |_| {});
            panel(ui).children(|ui| {
                ui.row().w_fill().gap(12).items_end().children(|ui| {
                    field_w(ui, None, "What to measure", |ui| {
                        let mut opts: Vec<(String, String)> = vec![(String::new(), super::i18n::tr("This connection (no proxy)").into())];
                        opts.extend(snap.profiles.iter().map(|p| (p.id.clone(), p.name.clone())));
                        ui.select(&mut self.ins.bench_server, &opts).w_fill().disabled(running);
                    });
                    ui.segmented(&mut self.ins.bench_mode).children(|g| {
                        g.item(BenchMode::Quick, super::i18n::tr("Quick"));
                        g.item(BenchMode::Full, super::i18n::tr("Full"));
                        g.item(BenchMode::Stability, super::i18n::tr("Stability"));
                        g.item(BenchMode::Custom, super::i18n::tr("Custom"));
                    });
                });
                match self.ins.bench_mode {
                    BenchMode::Custom => {
                        ui.row().w_fill().gap(12).children(|ui| {
                            let c = &mut self.ins.bench_custom;
                            field_w(ui, None, "Latency probes", |ui| {
                                ui.number_input(&mut c.probes, 0..=60).w_fill();
                            });
                            field_w(ui, None, "Full requests", |ui| {
                                ui.number_input(&mut c.requests, 0..=20).w_fill();
                            });
                            field_w(ui, None, "Download (MB)", |ui| {
                                ui.number_input(&mut c.download_mb, 0..=200).w_fill();
                            });
                            field_w(ui, None, "Upload (MB)", |ui| {
                                ui.number_input(&mut c.upload_mb, 0..=100).w_fill();
                            });
                        });
                    }
                    BenchMode::Stability => {
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.number_input(&mut self.ins.bench_minutes, 1..=30).w(90);
                            hint(ui, "minutes, a latency probe every 3 seconds");
                        });
                    }
                    _ => {}
                }
                let plan = self.bench_plan();
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    if running {
                        if ui.button(super::i18n::tr("Stop")).icon(IconName::Stop).danger().clicked() {
                            if let Some(c) = &self.ins.bench_cancel {
                                c.store(true, Ordering::Relaxed);
                            }
                        }
                        hint(ui, "Measuring… stopping keeps what was measured so far.");
                    } else {
                        if ui.button(super::i18n::tr("Run benchmark")).icon(IconName::Play).primary().clicked() {
                            if plan.max_mb() > 10 {
                                confirm = true;
                            } else {
                                start = true;
                            }
                        }
                        hint(ui, format_args!("Uses up to {} MB of data.{}", plan.max_mb(), if self.ins.bench_server.is_empty() && snap.running() { " While connected, \"this connection\" is measured through LoneShield." } else { "" }));
                    }
                });
                if !self.ins.bench_server.is_empty() {
                    hint(ui, "A server is measured through its own short-lived core, beside any running connection: nothing is interrupted and no administrator rights are needed.");
                }
            });

            let shown = self.ins.bench_last.clone().or_else(|| history.first().cloned());
            if let Some(r) = shown {
                let prev = self.ctx.bench.previous(&r);
                panel(ui).children(|ui| {
                    let mode = r.mode.map(|m| super::i18n::tr_dynamic(m.label())).unwrap_or_default();
                    card_title(ui, &format!("{} · {mode}", r.server_name), Some(&format_time(Some(r.ts))));
                    if let Some(e) = &r.error {
                        ui.alert(e).warning().title(super::i18n::tr("The benchmark could not run"));
                        return;
                    }
                    if r.cancelled {
                        hint(ui, "Stopped early: some values may be missing.");
                    }
                    let delta = |now: Option<u64>, before: Option<u64>, lower_better: bool| -> String {
                        match (now, before) {
                            (Some(a), Some(b)) if b > 0 => {
                                let pct = (a as f64 - b as f64) / b as f64 * 100.0;
                                if pct.abs() < 5.0 {
                                    "about the same as last time".into()
                                } else {
                                    let better = (pct < 0.0) == lower_better;
                                    format!("{:.0}% {} than last time", pct.abs(), if better { "better" } else { "worse" })
                                }
                            }
                            _ => String::new(),
                        }
                    };
                    ui.grid(170).w_fill().gap(14).children(|ui| {
                        kit::stat(ui, IconName::Timer, DIRECT, "Latency", &r.latency_ms.map(|v| v.to_string()).unwrap_or_else(|| "—".into()), "ms", false);
                        kit::stat(ui, IconName::Download, PROXY, "Download (sustained)", &mbps(r.sustained_down.or(r.initial_down)), "Mbit/s", false);
                        kit::stat(ui, IconName::Upload, GREEN, "Upload", &mbps(r.upload), "Mbit/s", false);
                        kit::stat(ui, IconName::Success, kit::MIXED, "Requests that worked", &r.success_rate().map(|x| format!("{:.0}", x * 100.0)).unwrap_or_else(|| "—".into()), "%", false);
                    });
                    inset(ui).gap(6).children(|ui| {
                        pair(ui, "Jitter", ms(r.jitter_ms));
                        pair(ui, "Loss", r.loss.map(|l| format!("{:.0}%", l * 100.0)).unwrap_or_else(|| "—".into()));
                        pair(ui, "Name lookup", if r.server_id.is_some() { "Done by the server (not measurable from here)".into() } else { ms(r.dns_ms) });
                        pair(ui, "Connection set-up", match r.connect_ms {
                            Some(v) => format!("{v} ms"),
                            None if r.tls_ms.is_some() => "Included in the TLS handshake (the local core answers at once)".into(),
                            None => "—".into(),
                        });
                        pair(ui, "TLS handshake", ms(r.tls_ms));
                        pair(ui, "First byte", ms(r.ttfb_ms));
                        pair(ui, "Download, first second", format!("{} Mbit/s", mbps(r.initial_down)));
                        pair(ui, "Download, after that", format!("{} Mbit/s", mbps(r.sustained_down)));
                    });
                    if let Some(p) = &prev {
                        let parts: Vec<String> = [("Latency", delta(r.latency_ms, p.latency_ms, true)), ("Download", delta(r.sustained_down.or(r.initial_down), p.sustained_down.or(p.initial_down), false))].into_iter().filter(|(_, d)| !d.is_empty()).map(|(k, d)| format!("{k}: {d}")).collect();
                        if !parts.is_empty() {
                            hint(ui, format_args!("Compared with {} on the same network: {}", format_time(Some(p.ts)), parts.join(" · ")));
                        }
                    }
                    for n in &r.notes {
                        ui.row().gap(8).children(|ui| {
                            ui.icon(IconName::Lightbulb).size(14).text_color(AMBER);
                            ui.text(n).text_sm();
                        });
                    }
                    if !r.series.is_empty() {
                        let series = r.series.clone();
                        let max = series.iter().filter_map(|(_, v)| *v).max().unwrap_or(1).max(1) as f32;
                        ui.text(super::i18n::tr("Latency over time")).font_semibold();
                        let chart = ui.canvas(Sizing::FILL, 90).paint(|p| {
                            let (w, h) = p.size();
                            let slot = w / series.len().max(1) as f32;
                            for (i, (_, v)) in series.iter().enumerate() {
                                match v {
                                    Some(v) => {
                                        let bh = (*v as f32 / max * h).max(2.0);
                                        p.rect(Rect::new(i as f32 * slot, h - bh, (slot - 1.0).max(1.0), bh), DIRECT);
                                    }
                                    None => p.rect(Rect::new(i as f32 * slot, 0.0, (slot - 1.0).max(1.0), h), RED.alpha(0.5)),
                                }
                            }
                        });
                        if let Some((x, _)) = ui.pointer().filter(|_| chart.hovered()) {
                            let rr = chart.rect();
                            let i = (((x - rr.x) / rr.w) * series.len() as f32).floor().clamp(0.0, series.len() as f32 - 1.0) as usize;
                            let (t, v) = series[i];
                            ui.tooltip(&chart, format_args!("{}s: {}", t, v.map(|v| format!("{v} ms")).unwrap_or_else(|| "failed".into())));
                        }
                        hint(ui, "Red: a probe that failed.");
                    }
                });
            }

            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(super::i18n::tr("History")).text_size(16).font_bold();
                    if !history.is_empty() && ui.button(super::i18n::tr("Clear")).small().ghost().clicked() {
                        clear = true;
                    }
                });
                if history.is_empty() {
                    hint(ui, "No benchmarks yet.");
                    return;
                }
                let rows = history.len().min(30);
                let columns = [TableColumn::new(super::i18n::tr("When")).w(110), TableColumn::new(super::i18n::tr("Measured")).w_fill(), TableColumn::new(super::i18n::tr("Test")).w(90), TableColumn::new(super::i18n::tr("Latency")).w(66), TableColumn::new(super::i18n::tr("Down")).w(60), TableColumn::new(super::i18n::tr("Up")).w(56), TableColumn::new(super::i18n::tr("Worked")).w(60), TableColumn::new(super::i18n::tr("Network")).w(100)];
                let height = kit::table_height(ui, rows);
                ui.table(&columns, rows).h(height).show(|row, i| {
                    let r = &history[i];
                    row.text(format_time(Some(r.ts))).text_sm().text_color(TEXT_MUTED);
                    row.text(&r.server_name).truncate().tooltip(if r.notes.is_empty() { r.error.clone().unwrap_or_default() } else { r.notes.join("\n") }.as_str());
                    row.text(r.mode.map(|m| super::i18n::tr_dynamic(m.label())).unwrap_or_default()).text_sm();
                    row.text(ms(r.latency_ms)).mono().text_sm();
                    row.text(mbps(r.sustained_down.or(r.initial_down))).mono().text_sm();
                    row.text(mbps(r.upload)).mono().text_sm();
                    row.text(if r.error.is_some() { "failed".into() } else { r.success_rate().map(|x| format!("{:.0}%", x * 100.0)).unwrap_or_else(|| "—".into()) }).text_sm();
                    row.text(r.net.as_deref().map(|k| crate::insight::network_name(&self.ctx, k)).unwrap_or_else(|| "—".into())).text_sm().truncate();
                });
                hint(ui, "Speeds in Mbit/s.");
            });

            let plan = self.bench_plan();
            if ui.alert_dialog("bench-confirm", super::i18n::tr("Run the benchmark?")).description(format!("It can use up to {} MB of data. On a metered or mobile connection, choose Quick instead.", plan.max_mb())).confirm(super::i18n::tr("Run")).confirmed() {
                start = true;
            }
            if confirm {
                ui.open_dialog("bench-confirm");
            }
        });
        if start {
            self.ins.bench_last = None;
            self.start_benchmark();
        }
        if clear {
            self.ctx.bench.clear();
            self.ins.bench_last = None;
        }
        if running {
            ui.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    // ---------------------------------------------------------------- App compatibility

    pub(crate) fn compat_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let profiles = crate::compat::builtin();
        let mut run = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "App compatibility", "Whether a program can work through your current LoneShield setup: each test goes the way that program's traffic would, including UDP for voice and games.", |_| {});
            panel(ui).children(|ui| {
                ui.row().w_fill().gap(12).items_end().children(|ui| {
                    field_w(ui, None, "Application", |ui| {
                        let mut opts: Vec<(String, String)> = profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                        opts.push((String::new(), super::i18n::tr("Custom…").into()));
                        if ui.select(&mut self.ins.compat_profile, &opts).w_fill().changed() {
                            self.ins.compat_program.clear();
                        }
                    });
                    field_w(ui, None, "Program", |ui| {
                        match profiles.iter().find(|p| p.id == self.ins.compat_profile) {
                            Some(p) => {
                                if self.ins.compat_program.is_empty() || !p.programs.contains(&self.ins.compat_program) {
                                    self.ins.compat_program = p.programs[0].clone();
                                }
                                let opts: Vec<(String, String)> = p.programs.iter().map(|x| (x.clone(), x.clone())).collect();
                                ui.select(&mut self.ins.compat_program, &opts).w_fill();
                            }
                            None => {
                                ui.text_input(&mut self.ins.compat_program).placeholder(super::i18n::tr("game.exe")).w_fill();
                            }
                        }
                    });
                    if ui.button(super::i18n::tr("Test")).icon(IconName::Play).primary().loading(self.is_busy("compat")).disabled(snap.singbox.is_none()).clicked() {
                        run = true;
                    }
                });
                if self.ins.compat_profile.is_empty() {
                    ui.text_input(&mut self.ins.compat_custom).multiline(4).placeholder(super::i18n::tr("One per line: host:port/kind (tcp, tls or udp)\ngame.example.com:7777/udp\napi.example.com:443/tls")).w_fill();
                } else if let Some(p) = profiles.iter().find(|p| p.id == self.ins.compat_profile) {
                    hint(ui, format_args!("Tests: {}", p.targets.iter().map(|t| {
                        let kind = match t.kind {
                            Kind::Tcp => "TCP",
                            Kind::Tls => "TLS",
                            Kind::Udp => "UDP",
                        };
                        if t.purpose.contains(kind) { t.purpose.clone() } else { format!("{} ({kind})", t.purpose) }
                    }).collect::<Vec<_>>().join(", ")));
                }
                if snap.singbox.is_none() {
                    ui.alert(super::i18n::tr("sing-box.exe was not found; set it up in Settings first.")).warning();
                } else {
                    hint(ui, "Runs through short-lived test cores beside your connection; nothing is interrupted. Takes up to half a minute.");
                }
            });

            if let Some(r) = self.ins.compat_report.clone() {
                let color = verdict_color(r.verdict);
                panel(ui).children(|ui| {
                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                        icon_tile(ui, if r.verdict == Verdict::FullyCompatible { IconName::Success } else { IconName::Warning }, color, 40.0);
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.text(super::i18n::tr_dynamic(r.verdict.label())).text_size(18).font_extrabold().text_color(color);
                            hint(ui, format_args!("{} ({}) · {}", r.profile, r.program, format_time(Some(r.ts))));
                        });
                    });
                    let columns = [TableColumn::new(super::i18n::tr("For")).w(150), TableColumn::new(super::i18n::tr("Test")).w_fill(), TableColumn::new(super::i18n::tr("Route")).w(160), TableColumn::new(super::i18n::tr("Result")).w(190)];
                    let height = kit::table_height(ui, r.results.len());
                    ui.table(&columns, r.results.len()).h(height).show(|row, i| {
                        let t = &r.results[i];
                        row.text(if t.target.purpose.is_empty() { "custom" } else { &t.target.purpose }).text_sm();
                        row.text(format!("{} {}:{}", match t.target.kind {
                            Kind::Tcp => "TCP",
                            Kind::Tls => "TLS",
                            Kind::Udp => "UDP",
                        }, t.target.host, t.target.port)).mono().text_sm().truncate();
                        row.text(&t.route).text_sm().truncate().tooltip(format!("Decided by: {}", t.rule).as_str());
                        row.cell(|ui| {
                            if t.ok && t.verified {
                                tag(ui, &format!("Works · {}", ms(t.ms)), GREEN);
                            } else if t.ok {
                                let ((), rr) = ui.row().children_with_response(|ui| tag(ui, "Opens, unconfirmed", AMBER));
                                ui.tooltip(&rr, super::i18n::tr("The connection opened, but a proxy accepts connections before reaching the destination, so this does not prove it works."));
                            } else {
                                let ((), rr) = ui.row().children_with_response(|ui| tag(ui, if t.reproducible == Some(false) { "Intermittent" } else { "Fails" }, RED));
                                ui.tooltip(&rr, t.failed.clone().unwrap_or_default());
                            }
                        });
                    });
                    for e in &r.explanation {
                        ui.row().gap(8).children(|ui| {
                            ui.icon(IconName::Info).size(14).text_color(AMBER);
                            ui.text(e).text_sm();
                        });
                    }
                    hint(ui, format_args!("This session's live traffic of this program: {} TCP, {} UDP connections; {} closed quickly without data.", r.seen_tcp, r.seen_udp, r.empty_closed));
                    if !r.untested.is_empty() {
                        ui.collapsible(format_args!("Not tested ({})", r.untested.len())).children(|ui| {
                            for u in &r.untested {
                                ui.text(u).text_sm().text_color(TEXT_MUTED);
                            }
                        });
                    }
                });
            }
        });
        if run {
            let builtin = profiles.iter().find(|p| p.id == self.ins.compat_profile).cloned();
            let profile = match builtin {
                Some(p) => Ok(p),
                None => crate::compat::parse_targets(&self.ins.compat_custom).map(|targets| crate::compat::TestProfile { id: "custom".into(), name: "Custom test".into(), programs: vec![self.ins.compat_program.trim().to_string()], targets, custom: true }),
            };
            match profile {
                Err(e) => self.toast_err(e),
                Ok(_) if self.ins.compat_program.trim().is_empty() => self.toast_err("Name the program (for example game.exe): its rules decide the route"),
                Ok(p) => {
                    let ctx = self.ctx.clone();
                    let program = self.ins.compat_program.trim().to_string();
                    self.spawn("compat", async move { crate::compat::check(&ctx, &p, &program).await.map(Done::Compat) });
                }
            }
        }
    }

    // ---------------------------------------------------------------- Live connections

    pub(crate) fn inspector_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let open = self.ctx.tunnel.conns.lock().unwrap().clone();
        let closed: Vec<crate::tunnel::ConnInfo> = self.ctx.tunnel.closed.lock().unwrap().iter().cloned().collect();
        let mut why: Option<(String, String)> = None;
        kit::page(ui, 16.0, |ui| {
            kit::header(ui, "Live connections", "Every connection as the core reports it: the program, the site it sniffed, the rule that matched and the route it took.", |_| {});
            if open.is_empty() && closed.is_empty() {
                panel(ui).children(|ui| {
                    ui.empty(super::i18n::tr(if snap.running() { "No connections yet" } else { "Not connected" })).icon(IconName::Eye).description(super::i18n::tr("Connect, then open a site or a program: its connections show here, live."));
                });
                return;
            }
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text_input(&mut self.ins.conn_search).placeholder(super::i18n::tr("Search program, site, address or rule")).w(280);
                ui.segmented(&mut self.ins.conn_closed).children(|g| {
                    g.item(false, if super::i18n::is_persian() { format!("{} ({})", super::i18n::tr("Open"), open.len()) } else { format!("Open ({})", open.len()) });
                    g.item(true, if super::i18n::is_persian() { format!("{} ({})", super::i18n::tr("Closed"), closed.len()) } else { format!("Closed ({})", closed.len()) });
                });
                ui.segmented(&mut self.ins.conn_route).children(|g| {
                    g.item(None, super::i18n::tr("Any route"));
                    g.item(Some("DIRECT"), super::i18n::tr("Direct"));
                    g.item(Some("PROXY"), super::i18n::tr("Proxy"));
                });
            });
            let q = self.ins.conn_search.trim().to_lowercase();
            let source = if self.ins.conn_closed { &closed } else { &open };
            let mut rows: Vec<&crate::tunnel::ConnInfo> = source
                .iter()
                .filter(|c| self.ins.conn_route.map(|r| c.route == r).unwrap_or(true))
                .filter(|c| q.is_empty() || [&c.app, &c.host, &c.dest_ip, &c.rule, &c.rule_payload].iter().any(|s| s.to_lowercase().contains(&q)))
                .collect();
            if !self.ins.conn_closed {
                rows.sort_by(|a, b| (b.down_speed + b.up_speed).cmp(&(a.down_speed + a.up_speed)).then(b.start.cmp(&a.start)));
            }
            let total = rows.len();
            rows.truncate(200);
            panel(ui).children(|ui| {
                if rows.is_empty() {
                    hint(ui, "No connection matches.");
                    return;
                }
                let columns = [TableColumn::new(super::i18n::tr("Program")).w(120), TableColumn::new(super::i18n::tr("Destination")).w_fill(), TableColumn::new(super::i18n::tr("Route")).w(64), TableColumn::new(super::i18n::tr("Rule")).w(160), TableColumn::new(super::i18n::tr("Data")).w(124), TableColumn::new(super::i18n::tr("")).w(52)];
                let height = kit::table_height(ui, rows.len());
                let now = crate::model::now_ms();
                ui.table(&columns, rows.len()).h(height).show(|row, i| {
                    let c = rows[i];
                    row.text(if c.app.is_empty() { "unknown" } else { &c.app }).font_semibold().truncate().tooltip(if c.process_path.is_empty() { "No program information" } else { c.process_path.as_str() });
                    let dest = if c.host.is_empty() { format!("{}:{}", c.dest_ip, c.dest_port) } else { format!("{}:{}", c.host, c.dest_port) };
                    row.text(&dest).mono().text_sm().truncate().tooltip(format!("{} {} · from {} · address {} · inbound {} · {}", c.network.to_uppercase(), dest, c.source, c.dest_ip, c.inbound, match c.closed {
                        Some(t) => format!("lasted {:.1} s", t.saturating_sub(c.start) as f64 / 1000.0),
                        None => format!("open for {:.0} s", now.saturating_sub(c.start) as f64 / 1000.0),
                    }).as_str());
                    row.cell(|ui| route_tag(ui, &c.route));
                    let rule = if c.rule_payload.is_empty() { c.rule.clone() } else { format!("{} ({})", c.rule, c.rule_payload) };
                    let through = if c.chains.is_empty() { String::new() } else { format!("\nThrough: {}", c.chains.join(" ← ")) };
                    let rule_tip = if rule.is_empty() { format!("No rule matched: the final rule applied{through}") } else { format!("{rule}{through}") };
                    row.text(if rule.is_empty() { "final".to_string() } else { rule.clone() }).text_sm().text_color(TEXT_MUTED).truncate().tooltip(rule_tip.as_str());
                    row.text(if c.closed.is_none() && c.down_speed + c.up_speed > 0 {
                        format!("↓{}/s ↑{}/s", format_bytes(c.down_speed), format_bytes(c.up_speed))
                    } else {
                        format!("↓{} ↑{}", format_bytes(c.down), format_bytes(c.up))
                    })
                    .mono()
                    .text_sm()
                    .text_color(TEXT_MUTED);
                    row.cell(|ui| {
                        if ui.button(super::i18n::tr("Why?")).small().ghost().tooltip(super::i18n::tr("Open this connection in the route simulator")).clicked() {
                            why = Some((c.app.clone(), if c.host.is_empty() { c.dest_ip.clone() } else { c.host.clone() }));
                        }
                    });
                });
                if total > rows.len() {
                    hint(ui, format_args!("Showing {} of {total}; search to narrow it down.", rows.len()));
                }
            });
        });
        if let Some((app, dest)) = why {
            self.open_simulator((!app.is_empty()).then_some(app), Some(dest));
        }
        if snap.running() {
            ui.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    // ---------------------------------------------------------------- Timeline

    pub(crate) fn timeline_page(&mut self, ui: &mut Ui<'_>, _snap: &Snap) {
        let now = crate::model::now_ms();
        let from = match self.ins.tl_range {
            0 => now.saturating_sub(86_400_000),
            1 => now.saturating_sub(7 * 86_400_000),
            2 => now.saturating_sub(30 * 86_400_000),
            _ => 0,
        };
        let cats: Vec<Cat> = Cat::ALL.iter().copied().filter(|c| !self.ins.tl_hidden.contains(c)).collect();
        let net = (!self.ins.tl_net.is_empty()).then(|| self.ins.tl_net.clone());
        let events = if cats.is_empty() { Vec::new() } else { self.ctx.timeline.query(from, u64::MAX, &cats, self.ins.tl_level, net.as_deref(), &self.ins.tl_search) };
        let networks = self.ctx.data.lock().unwrap().networks.clone();
        let mut export = false;
        let mut clear = false;
        kit::page(ui, 16.0, |ui| {
            kit::header(ui, "Timeline", "One history of what happened to your connection: connects and drops, networks, internet health, DNS, profiles, benchmarks and repairs.", |ui| {
                if ui.button(super::i18n::tr("Export")).icon(IconName::Save).outline().disabled(events.is_empty()).clicked() {
                    export = true;
                }
                if ui.button(super::i18n::tr("Clear")).icon(IconName::Trash).ghost().clicked() {
                    clear = true;
                }
            });
            panel(ui).children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.segmented(&mut self.ins.tl_range).children(|g| {
                        g.item(0, super::i18n::tr("24 hours"));
                        g.item(1, super::i18n::tr("7 days"));
                        g.item(2, super::i18n::tr("30 days"));
                        g.item(3, super::i18n::tr("All"));
                    });
                    ui.segmented(&mut self.ins.tl_level).children(|g| {
                        g.item(Level::Info, super::i18n::tr("Everything"));
                        g.item(Level::Warning, super::i18n::tr("Problems"));
                        g.item(Level::Error, super::i18n::tr("Errors"));
                    });
                });
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text_input(&mut self.ins.tl_search).placeholder(super::i18n::tr("Search")).w(240);
                    let mut opts: Vec<(String, String)> = vec![(String::new(), super::i18n::tr("All networks").into())];
                    opts.extend(networks.iter().map(|n| (n.key.clone(), n.name.clone())));
                    ui.select(&mut self.ins.tl_net, &opts).w(200);
                    ui.checkbox(&mut self.ins.tl_private, super::i18n::tr("Leave addresses and names out of exports"));
                });
                ui.flow().w_fill().gap(6).children(|ui| {
                    for c in Cat::ALL {
                        let mut on = !self.ins.tl_hidden.contains(&c);
                        if ui.checkbox(&mut on, super::i18n::tr_dynamic(c.label())).changed() {
                            if on {
                                self.ins.tl_hidden.retain(|x| *x != c);
                            } else {
                                self.ins.tl_hidden.push(c);
                            }
                        }
                    }
                });
            });

            let together = crate::timeline::clusters(&events, 120_000);
            if !together.is_empty() {
                panel(ui).children(|ui| {
                    card_title(ui, "Happened together", Some("Within two minutes of each other; timing only, not cause"));
                    for c in together.iter().take(4) {
                        inset(ui).gap(4).children(|ui| {
                            for e in c.iter().take(6) {
                                let (icon, color) = level_look(e.level);
                                ui.row().w_fill().gap(8).items_center().children(|ui| {
                                    ui.icon(icon).size(13).text_color(color);
                                    ui.text(chrono::DateTime::from_timestamp_millis(e.ts as i64).map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string()).unwrap_or_default()).mono().text_sm().text_color(TEXT_MUTED);
                                    ui.text(&e.text).text_sm().w_fill().truncate();
                                });
                            }
                            if c.len() > 6 {
                                hint(ui, format_args!("and {} more", c.len() - 6));
                            }
                        });
                    }
                });
            }

            panel(ui).children(|ui| {
                card_title(ui, "Events", Some(&format!("{}", events.len())));
                if events.is_empty() {
                    hint(ui, "Nothing recorded for these filters.");
                    return;
                }
                let rows = events.len().min(300);
                let columns = [TableColumn::new(super::i18n::tr("When")).w(140), TableColumn::new(super::i18n::tr("")).w(28), TableColumn::new(super::i18n::tr("Area")).w(120), TableColumn::new(super::i18n::tr("What happened")).w_fill()];
                let height = kit::table_height(ui, rows);
                ui.table(&columns, rows).h(height).show(|row, i| {
                    let e = &events[i];
                    let (icon, color) = level_look(e.level);
                    row.text(chrono::DateTime::from_timestamp_millis(e.ts as i64).map(|d| d.with_timezone(&chrono::Local).format("%a %d %b %H:%M").to_string()).unwrap_or_default()).mono().text_sm().text_color(TEXT_MUTED);
                    row.cell(|ui| {
                        ui.icon(icon).size(14).text_color(color);
                    });
                    row.text(super::i18n::tr_dynamic(e.cat.label())).text_sm().text_color(TEXT_MUTED);
                    let extra: Vec<String> = [e.subject.clone(), e.detail.clone(), e.net.as_deref().map(|k| format!("on {}", networks.iter().find(|n| n.key == k).map(|n| n.name.as_str()).unwrap_or("an unknown network")))].into_iter().flatten().collect();
                    row.text(&e.text).text_sm().truncate().tooltip(if extra.is_empty() { e.text.clone() } else { format!("{}\n{}", e.text, extra.join(" · ")) }.as_str());
                });
                if events.len() > rows {
                    hint(ui, format_args!("Showing the newest {rows} of {}; narrow the filters to see older ones.", events.len()));
                }
            });

            let deletion_description = if self.ins.tl_hidden.is_empty() {
                if super::i18n::is_persian() { "همهٔ رویدادهای ثبت‌شده حذف می‌شوند.".to_string() } else { "Every recorded event is deleted.".to_string() }
            } else {
                let areas = cats.iter().map(|c| super::i18n::tr_dynamic(c.label())).collect::<Vec<_>>().join("، ");
                if super::i18n::is_persian() { format!("رویدادهای بخش‌های نمایش‌داده‌شده ({areas}) حذف می‌شوند.") } else { format!("Events in the shown areas ({areas}) are deleted.") }
            };
            if ui.alert_dialog("timeline-clear", super::i18n::tr("Clear the timeline?")).description(deletion_description).confirm(super::i18n::tr("Clear")).confirmed() {
                self.ctx.timeline.clear(if self.ins.tl_hidden.is_empty() { &[] } else { &cats });
                self.toast_ok("Timeline cleared");
            }
            if clear {
                ui.open_dialog("timeline-clear");
            }
            if export {
                let text = crate::timeline::export(&events, self.ins.tl_private);
                let name = format!("LoneShield-timeline-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M"));
                ui.show_file_dialog("timeline-save", cpui::FileDialog::save_file().title(super::i18n::tr("Save the timeline")).file_name(name).filter(super::i18n::tr("Text"), &["txt"]));
                self.ins.pending_export = Some(text);
            }
            if let Some(path) = ui.file_dialog_result("timeline-save").and_then(|p| p.first()).cloned() {
                if let Some(text) = self.ins.pending_export.take() {
                    match std::fs::write(&path, text) {
                        Ok(()) => self.toast_ok(format!("Timeline saved to {}", path.display())),
                        Err(e) => self.toast_err(format!("Could not save the timeline: {e}")),
                    }
                }
            }
            let _ = TEXT_FAINT;
        });
    }
}
