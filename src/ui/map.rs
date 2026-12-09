//! Live Network Map: programs → route (direct, proxy server, local) → destinations, drawn from
//! the tunnel monitor's real per-connection data, updated every second. Pan by dragging, zoom
//! with the buttons, Ctrl + wheel or a pinch; click a node for its details.

use super::kit::{self, card_title, dot, hint, inset, panel, route_tag, tag, DIRECT, GREEN, MIXED, PROXY, TEXT, TEXT_FAINT, TEXT_MUTED};
use super::pages::{delay_color, format_bytes};
use super::{LoneShield, Snap};
use cpui::{Color, Font, IconName, LineCap, Path, Rect, Sizing, StrokeStyle, Ui};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Local traffic (LAN, this PC).
pub const LOCAL: Color = Color::hex(0x9aa6b8);
const MAX_DESTINATIONS: usize = 40;
const NEW_FOR: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NodeId {
    App(String),
    Hub(Hub),
    Dest(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hub {
    Direct,
    Proxy,
    Local,
}

pub struct MapState {
    pub zoom: f32,
    pub pan: (f32, f32),
    drag: Option<((f32, f32), (f32, f32), bool)>,
    pub selected: Option<NodeId>,
    pub search: String,
    pub show: [bool; 3],
    first_seen: HashMap<NodeId, Instant>,
    routes: HashMap<String, (String, Instant)>,
    session: Option<u64>,
}

impl Default for MapState {
    fn default() -> Self {
        MapState { zoom: 1.0, pan: (0.0, 0.0), drag: None, selected: None, search: String::new(), show: [true, true, true], first_seen: HashMap::new(), routes: HashMap::new(), session: None }
    }
}

/// Destinations that stay on this PC or the local network.
pub fn is_local(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".local") || h.ends_with(".lan") || h.ends_with(".home.arpa") {
        return true;
    }
    match h.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        Ok(std::net::IpAddr::V6(v6)) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => false,
    }
}

/// The part of a name worth showing when destinations are masked: "www.youtube.com" →
/// "youtube.com", "ganj.irandoc.ac.ir" → "irandoc.ac.ir"; addresses keep their network part.
pub fn mask_host(host: &str) -> String {
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return crate::diagnostics::mask_ip(&ip);
    }
    let labels: Vec<&str> = host.split('.').collect();
    let second_level = ["co", "ac", "gov", "org", "net", "com", "edu", "sch", "id"];
    let keep = if labels.len() >= 3 && second_level.contains(&labels[labels.len() - 2]) && labels[labels.len() - 1].len() == 2 { 3 } else { 2 };
    if labels.len() <= keep {
        host.to_string()
    } else {
        labels[labels.len() - keep..].join(".")
    }
}

pub struct Dest {
    pub host: String,
    pub hub: Hub,
    pub up: u64,
    pub down: u64,
    pub open: u32,
    pub apps: Vec<String>,
}

pub struct AppNode {
    pub name: String,
    pub route: String,
    pub up: u64,
    pub down: u64,
    pub open: u32,
    pub hubs: Vec<(Hub, u32, u64)>,
}

/// Builds the graph from the monitor's data, applying the filters.
pub fn build(snap: &Snap, search: &str, show: [bool; 3], mask: bool) -> (Vec<AppNode>, Vec<Dest>, usize) {
    let q = search.trim().to_lowercase();
    let allowed = |h: Hub| match h {
        Hub::Direct => show[0],
        Hub::Proxy => show[1],
        Hub::Local => show[2],
    };
    let hub_of = |host: &str, route: &str| {
        if is_local(host) {
            Hub::Local
        } else if route == "DIRECT" {
            Hub::Direct
        } else {
            Hub::Proxy
        }
    };
    let mut dests: HashMap<String, Dest> = HashMap::new();
    let mut apps = Vec::new();
    for a in &snap.tunnel.apps {
        let app_match = q.is_empty() || a.name.to_lowercase().contains(&q);
        let mut hubs: HashMap<Hub, (u32, u64)> = HashMap::new();
        for h in &a.hosts {
            let hub = hub_of(&h.host, &h.route);
            if !allowed(hub) {
                continue;
            }
            let shown = if mask { mask_host(&h.host) } else { h.host.clone() };
            if !app_match && !shown.to_lowercase().contains(&q) {
                continue;
            }
            let e = hubs.entry(hub).or_default();
            e.0 += h.open;
            e.1 += h.up + h.down;
            let d = dests.entry(format!("{shown}|{hub:?}")).or_insert_with(|| Dest { host: shown.clone(), hub, up: 0, down: 0, open: 0, apps: Vec::new() });
            d.up += h.up;
            d.down += h.down;
            d.open += h.open;
            if !d.apps.contains(&a.name) {
                d.apps.push(a.name.clone());
            }
        }
        // Programs whose sites were not listed still show their route.
        if a.hosts.is_empty() && app_match {
            let hub = if a.route == "DIRECT" { Hub::Direct } else { Hub::Proxy };
            if allowed(hub) {
                hubs.insert(hub, (a.direct + a.proxy, a.up + a.down));
            }
        }
        if hubs.is_empty() {
            continue;
        }
        let mut hubs: Vec<(Hub, u32, u64)> = hubs.into_iter().map(|(h, (o, b))| (h, o, b)).collect();
        hubs.sort_by_key(|(h, _, _)| *h as u8);
        apps.push(AppNode { name: a.name.clone(), route: a.route.clone(), up: a.up, down: a.down, open: a.direct + a.proxy, hubs });
    }
    let mut dests: Vec<Dest> = dests.into_values().collect();
    dests.sort_by(|a, b| (b.open > 0).cmp(&(a.open > 0)).then((b.up + b.down).cmp(&(a.up + a.down))));
    let hidden = dests.len().saturating_sub(MAX_DESTINATIONS);
    dests.truncate(MAX_DESTINATIONS);
    (apps, dests, hidden)
}

fn hub_color(h: Hub) -> Color {
    match h {
        Hub::Direct => DIRECT,
        Hub::Proxy => PROXY,
        Hub::Local => LOCAL,
    }
}

fn fit(p: &cpui::Painter<'_>, font: Font, text: &str, max: f32) -> String {
    if p.measure(font, text) <= max {
        return text.to_string();
    }
    let mut s: String = text.to_string();
    while !s.is_empty() && p.measure(font, &format!("{s}…")) > max {
        s.pop();
    }
    format!("{s}…")
}

struct Layout {
    apps: Vec<(f32, f32)>,
    hubs: [(f32, f32); 3],
    dests: Vec<(f32, f32)>,
}

const APP_W: f32 = 150.0;
const DEST_W: f32 = 180.0;
const NODE_H: f32 = 28.0;
const HUB_R: f32 = 28.0;

fn layout(w: f32, h: f32, apps: usize, dests: usize) -> Layout {
    let col = |n: usize, i: usize| if n <= 1 { h / 2.0 } else { 30.0 + (h - 60.0) * i as f32 / (n - 1) as f32 };
    Layout {
        apps: (0..apps).map(|i| (16.0 + APP_W / 2.0, col(apps, i))).collect(),
        hubs: [(w * 0.5, h * 0.25), (w * 0.5, h * 0.5), (w * 0.5, h * 0.78)],
        dests: (0..dests).map(|i| (w - 16.0 - DEST_W / 2.0, col(dests, i))).collect(),
    }
}

fn hub_index(h: Hub) -> usize {
    match h {
        Hub::Direct => 0,
        Hub::Proxy => 1,
        Hub::Local => 2,
    }
}

fn link_width(bytes: u64) -> f32 {
    (1.0 + (bytes.max(1) as f32).log10() / 2.0).clamp(1.0, 5.0)
}

fn bezier(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    let c1 = ((a.0 + b.0) / 2.0, a.1);
    let c2 = ((a.0 + b.0) / 2.0, b.1);
    let u = 1.0 - t;
    let x = u * u * u * a.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * b.0;
    let y = u * u * u * a.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * b.1;
    (x, y)
}

impl LoneShield {
    pub(crate) fn map_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let t = &snap.tunnel;
        let connected = t.state == "connected";
        let mask = snap.settings.mask_destinations;
        // A new session starts a fresh map.
        if self.map.session != t.connected_at {
            self.map.session = t.connected_at;
            self.map.first_seen.clear();
            self.map.routes.clear();
            self.map.selected = None;
        }
        let (apps, dests, hidden) = build(snap, &self.map.search, self.map.show, mask);
        let now = Instant::now();
        // What is already there when the map opens is not "new".
        let seen_at = if self.map.first_seen.is_empty() { now - NEW_FOR } else { now };
        for a in &apps {
            self.map.first_seen.entry(NodeId::App(a.name.clone())).or_insert(seen_at);
            let changed = self.map.routes.get(&a.name).map(|(r, _)| r != &a.route).unwrap_or(false);
            if changed || !self.map.routes.contains_key(&a.name) {
                let at = if changed { now } else { now - NEW_FOR };
                self.map.routes.insert(a.name.clone(), (a.route.clone(), at));
            }
        }
        for d in &dests {
            self.map.first_seen.entry(NodeId::Dest(d.host.clone())).or_insert(seen_at);
        }
        let server = t.profile_name.clone().unwrap_or_else(|| "Proxy".into());

        kit::page(ui, 16.0, |ui| {
            kit::header(ui, "Live Network Map", "Which programs connect where, and which route each connection takes.", |_| {});
            if !connected {
                panel(ui).children(|ui| {
                    ui.empty(super::i18n::tr("Not connected")).icon(IconName::Map).description(super::i18n::tr("Connect to see live connections. The map shows only real traffic that passes through LoneShield."));
                });
                return;
            }
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text_input(&mut self.map.search).placeholder(super::i18n::tr("Search programs or sites")).w(260);
                for (i, (label, color)) in [("Direct", DIRECT), ("Proxy", PROXY), ("Local", LOCAL)].iter().enumerate() {
                    ui.row().gap(6).items_center().children(|ui| {
                        dot(ui, *color, 8.0);
                        ui.checkbox(&mut self.map.show[i], *label);
                    });
                }
                ui.spacer();
                let mut m = mask;
                if ui.switch(&mut m, super::i18n::tr("Hide full site names")).changed() {
                    self.update_settings(|s| s.mask_destinations = m);
                }
                if ui.button(super::i18n::tr("Zoom out")).icon(IconName::ZoomOut).icon_only().small().outline().tooltip(super::i18n::tr("Zoom out")).clicked() {
                    self.map.zoom = (self.map.zoom / 1.25).max(0.4);
                }
                if ui.button(super::i18n::tr("Zoom in")).icon(IconName::ZoomIn).icon_only().small().outline().tooltip(super::i18n::tr("Zoom in")).clicked() {
                    self.map.zoom = (self.map.zoom * 1.25).min(3.0);
                }
                if ui.button(super::i18n::tr("Reset view")).icon(IconName::Locate).icon_only().small().outline().tooltip(super::i18n::tr("Reset view")).clicked() {
                    self.map.zoom = 1.0;
                    self.map.pan = (0.0, 0.0);
                }
            });
            ui.row().w_fill().gap(16).children(|ui| {
                hint(ui, format_args!("{} programs · {} destinations{} · {} open connections · ↓ {}/s ↑ {}/s",
                    apps.len(), dests.len(), if hidden > 0 { format!(" (+{hidden} smaller not drawn)") } else { String::new() },
                    t.active_connections, format_bytes(t.download_speed), format_bytes(t.upload_speed)));
            });

            let rows = apps.len().max(dests.len()).max(6);
            let height = (rows as f32 * 34.0 + 60.0).clamp(380.0, 1400.0);
            let (zoom, pan) = (self.map.zoom, self.map.pan);
            let selected = self.map.selected.clone();
            let elapsed = self.started_at.elapsed().as_secs_f32();
            let first_seen = &self.map.first_seen;
            let routes = &self.map.routes;
            let latency = t.latency_ms;
            let mut hit_boxes: Vec<(NodeId, Rect)> = Vec::new();
            let mut any_open = false;
            let canvas = ui.canvas(Sizing::FILL, height).rounded(14).paint(|p| {
                let (w, h) = p.size();
                p.rounded(Rect::new(0.0, 0.0, w, h), 14.0, kit::INSET);
                let lay = layout(w, h, apps.len(), dests.len());
                let tf = |(x, y): (f32, f32)| ((x - w / 2.0) * zoom + w / 2.0 + pan.0, (y - h / 2.0) * zoom + h / 2.0 + pan.1);
                let is_sel = |id: &NodeId| selected.as_ref() == Some(id);
                let related = |app: &str, hub: Hub, dest: Option<&Dest>| match &selected {
                    None => true,
                    Some(NodeId::App(a)) => a == app,
                    Some(NodeId::Hub(x)) => *x == hub,
                    Some(NodeId::Dest(d)) => dest.map(|x| &x.host == d).unwrap_or(false) || dests.iter().any(|x| &x.host == d && x.apps.iter().any(|n| n == app) && x.hub == hub),
                };
                let curve = |a: (f32, f32), b: (f32, f32)| {
                    let mut path = Path::new();
                    let mx = (a.0 + b.0) / 2.0;
                    path.move_to(a.0, a.1).cubic_to(mx, a.1, mx, b.1, b.0, b.1);
                    path
                };
                // Links: program → route.
                for (i, a) in apps.iter().enumerate() {
                    for (hub, open, bytes) in &a.hubs {
                        let from = tf((lay.apps[i].0 + APP_W / 2.0, lay.apps[i].1));
                        let to = tf((lay.hubs[hub_index(*hub)].0 - HUB_R, lay.hubs[hub_index(*hub)].1));
                        let on = related(&a.name, *hub, None);
                        let color = hub_color(*hub).alpha(if on { if *open > 0 { 0.75 } else { 0.3 } } else { 0.08 });
                        p.stroke_path(&curve(from, to), StrokeStyle::new(link_width(*bytes) * zoom.sqrt()).cap(LineCap::Round), color);
                        if *open > 0 && on {
                            any_open = true;
                            let phase = (elapsed * 0.45 + i as f32 * 0.137) % 1.0;
                            let (x, y) = bezier(from, to, phase);
                            p.rounded(Rect::new(x - 3.0, y - 3.0, 6.0, 6.0), 3.0, hub_color(*hub));
                        }
                    }
                }
                // Links: route → destination.
                for (i, d) in dests.iter().enumerate() {
                    let hub = lay.hubs[hub_index(d.hub)];
                    let from = tf((hub.0 + HUB_R, hub.1));
                    let to = tf((lay.dests[i].0 - DEST_W / 2.0, lay.dests[i].1));
                    let on = match &selected {
                        None => true,
                        Some(NodeId::Dest(x)) => x == &d.host,
                        Some(NodeId::Hub(x)) => *x == d.hub,
                        Some(NodeId::App(a)) => d.apps.contains(a),
                    };
                    let color = hub_color(d.hub).alpha(if on { if d.open > 0 { 0.75 } else { 0.3 } } else { 0.08 });
                    p.stroke_path(&curve(from, to), StrokeStyle::new(link_width(d.up + d.down) * zoom.sqrt()).cap(LineCap::Round), color);
                    if d.open > 0 && on {
                        any_open = true;
                        let phase = (elapsed * 0.45 + i as f32 * 0.211) % 1.0;
                        let (x, y) = bezier(from, to, phase);
                        p.rounded(Rect::new(x - 3.0, y - 3.0, 6.0, 6.0), 3.0, hub_color(d.hub));
                    }
                }
                let font = Font::ui(12.0 * zoom.clamp(0.7, 1.4));
                let small = Font::mono(10.5 * zoom.clamp(0.7, 1.4));
                // Program nodes.
                for (i, a) in apps.iter().enumerate() {
                    let (cx, cy) = tf(lay.apps[i]);
                    let r = Rect::new(cx - APP_W * zoom / 2.0, cy - NODE_H * zoom / 2.0, APP_W * zoom, NODE_H * zoom);
                    let id = NodeId::App(a.name.clone());
                    let color = kit::route_color(&a.route);
                    let fresh = first_seen.get(&id).map(|t| t.elapsed() < NEW_FOR).unwrap_or(false) || routes.get(&a.name).map(|(_, t)| t.elapsed() < NEW_FOR).unwrap_or(false);
                    let dim = !(selected.is_none() || is_sel(&id) || a.hubs.iter().any(|(hb, _, _)| related(&a.name, *hb, None)));
                    p.rounded(r, 7.0 * zoom, kit::SURFACE);
                    p.rounded(Rect::new(r.x, r.y, 4.0 * zoom, r.h), 2.0, color.alpha(if a.open > 0 { 1.0 } else { 0.35 }));
                    if is_sel(&id) || fresh {
                        p.rounded(Rect::new(r.x - 1.5, r.y - 1.5, r.w + 3.0, 1.5), 1.0, if fresh { GREEN } else { TEXT });
                        p.rounded(Rect::new(r.x - 1.5, r.y + r.h, r.w + 3.0, 1.5), 1.0, if fresh { GREEN } else { TEXT });
                    }
                    let label = fit(p, font, &a.name, r.w - 16.0 * zoom);
                    p.text(font, (r.x + 10.0 * zoom, r.y + r.h / 2.0 - 8.0 * zoom), label, if dim { TEXT_FAINT } else if a.open > 0 { TEXT } else { TEXT_MUTED });
                    hit_boxes.push((id, r));
                }
                // Route hubs.
                for hub in [Hub::Direct, Hub::Proxy, Hub::Local] {
                    let (cx, cy) = tf(lay.hubs[hub_index(hub)]);
                    let r = HUB_R * zoom;
                    let color = hub_color(hub);
                    let id = NodeId::Hub(hub);
                    p.rounded(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), r, kit::SURFACE);
                    p.circle((cx, cy), r, if is_sel(&id) { 3.0 } else { 2.0 }, color);
                    let icon = match hub {
                        Hub::Direct => IconName::Globe,
                        Hub::Proxy => IconName::Server,
                        Hub::Local => IconName::Home,
                    };
                    p.icon(icon, Rect::new(cx - r * 0.45, cy - r * 0.45, r * 0.9, r * 0.9), color);
                    let label = match hub {
                        Hub::Direct => "Direct (your network)".to_string(),
                        Hub::Proxy => format!("Proxy: {server}"),
                        Hub::Local => "Local network".to_string(),
                    };
                    let tw = p.measure(font, &label);
                    p.text(font, (cx - tw / 2.0, cy + r + 4.0), &label, TEXT);
                    if hub == Hub::Proxy {
                        if let Some(ms) = latency {
                            let s = format!("{ms} ms");
                            let sw = p.measure(small, &s);
                            p.text(small, (cx - sw / 2.0, cy + r + 20.0 * zoom.clamp(0.7, 1.4)), &s, delay_color(ms));
                        }
                    }
                    hit_boxes.push((id, Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r)));
                }
                // Destinations.
                for (i, d) in dests.iter().enumerate() {
                    let (cx, cy) = tf(lay.dests[i]);
                    let r = Rect::new(cx - DEST_W * zoom / 2.0, cy - NODE_H * zoom / 2.0, DEST_W * zoom, NODE_H * zoom);
                    let id = NodeId::Dest(d.host.clone());
                    let fresh = first_seen.get(&id).map(|t| t.elapsed() < NEW_FOR).unwrap_or(false);
                    let color = hub_color(d.hub);
                    p.rounded(r, 7.0 * zoom, kit::SURFACE);
                    p.rounded(Rect::new(r.x + r.w - 4.0 * zoom, r.y, 4.0 * zoom, r.h), 2.0, color.alpha(if d.open > 0 { 1.0 } else { 0.35 }));
                    if is_sel(&id) || fresh {
                        p.rounded(Rect::new(r.x - 1.5, r.y - 1.5, r.w + 3.0, 1.5), 1.0, if fresh { GREEN } else { TEXT });
                        p.rounded(Rect::new(r.x - 1.5, r.y + r.h, r.w + 3.0, 1.5), 1.0, if fresh { GREEN } else { TEXT });
                    }
                    let label = fit(p, small, &d.host, r.w - 16.0 * zoom);
                    p.text(small, (r.x + 8.0 * zoom, r.y + r.h / 2.0 - 7.0 * zoom), label, if d.open > 0 { TEXT } else { TEXT_MUTED });
                    hit_boxes.push((id, r));
                }
            });

            // Interaction: drag to pan, click to select, pinch or Ctrl + wheel to zoom.
            if let Some(pinch) = ui.pinch_on(&canvas) {
                let next = (self.map.zoom * pinch.factor).clamp(0.4, 3.0);
                self.map.zoom = next;
            }
            let rect = canvas.rect();
            let input = ui.input();
            let pointer = input.pointer.map(|(x, y)| (x - rect.x, y - rect.y));
            if input.pressed && canvas.hovered() {
                if let Some(pt) = pointer {
                    self.map.drag = Some((pt, self.map.pan, false));
                }
            }
            if let (Some((start, origin, moved)), Some(pt)) = (self.map.drag.as_mut(), pointer) {
                let dx = pt.0 - start.0;
                let dy = pt.1 - start.1;
                if dx.abs() + dy.abs() > 4.0 {
                    *moved = true;
                }
                if *moved {
                    self.map.pan = (origin.0 + dx, origin.1 + dy);
                }
            }
            if input.released {
                if let Some((_, _, moved)) = self.map.drag.take() {
                    if !moved {
                        let hit = pointer.and_then(|(x, y)| hit_boxes.iter().rev().find(|(_, r)| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h).map(|(id, _)| id.clone()));
                        self.map.selected = if hit == self.map.selected { None } else { hit };
                    }
                }
            }
            if let Some((x, y)) = pointer.filter(|_| canvas.hovered()) {
                if let Some((id, _)) = hit_boxes.iter().rev().find(|(_, r)| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h) {
                    let text = match id {
                        NodeId::App(n) => format!("{n} · click for details"),
                        NodeId::Hub(Hub::Proxy) => format!("Through {server}"),
                        NodeId::Hub(Hub::Direct) => "Traffic that bypasses the proxy".into(),
                        NodeId::Hub(Hub::Local) => "Traffic that stays on your local network".into(),
                        NodeId::Dest(d) => d.clone(),
                    };
                    ui.tooltip(&canvas, text);
                }
            }
            if any_open {
                ui.request_repaint_after(Duration::from_millis(40));
            }

            // Details of the selected node.
            let selected = self.map.selected.clone();
            panel(ui).children(|ui| match &selected {
                None => {
                    card_title(ui, "Details", None);
                    hint(ui, "Click a program, a route or a site on the map. Drag to move around; zoom with the buttons, Ctrl + wheel or a pinch.");
                    ui.row().gap(14).children(|ui| {
                        for (label, color) in [("Direct", DIRECT), ("Proxy", PROXY), ("Local", LOCAL), ("Mixed program", MIXED), ("New or changed", GREEN)] {
                            ui.row().gap(6).items_center().children(|ui| {
                                dot(ui, color, 8.0);
                                hint(ui, label);
                            });
                        }
                    });
                }
                Some(NodeId::App(name)) => {
                    let a = snap.tunnel.apps.iter().find(|a| &a.name == name);
                    card_title(ui, name, Some("Program"));
                    match a {
                        None => hint(ui, "This program has no traffic now."),
                        Some(a) => {
                            ui.row().gap(8).items_center().children(|ui| {
                                route_tag(ui, &a.route);
                                tag(ui, &format!("{} open connections", a.direct + a.proxy), if a.direct + a.proxy > 0 { GREEN } else { TEXT_MUTED });
                            });
                            inset(ui).children(|ui| {
                                hint(ui, format_args!("Direct {} · Proxy {} open · ↑ {} · ↓ {} this session", a.direct, a.proxy, format_bytes(a.up), format_bytes(a.down)));
                                for h in a.hosts.iter().take(12) {
                                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                                        ui.text(if mask { mask_host(&h.host) } else { h.host.clone() }).mono().text_sm().w_fill().truncate();
                                        route_tag(ui, if is_local(&h.host) { "LOCAL" } else { &h.route });
                                        hint(ui, format_bytes(h.down));
                                    });
                                }
                            });
                        }
                    }
                    if ui.button(super::i18n::tr("Set routes on the Dashboard")).small().ghost().clicked() {
                        self.expanded_app = Some(name.clone());
                        self.page = super::Page::Dashboard;
                    }
                }
                Some(NodeId::Hub(hub)) => {
                    let (title, kind) = match hub {
                        Hub::Proxy => (format!("Proxy: {server}"), "Server"),
                        Hub::Direct => ("Direct".to_string(), "Your normal network"),
                        Hub::Local => ("Local network".to_string(), "LAN"),
                    };
                    card_title(ui, &title, Some(kind));
                    match hub {
                        Hub::Proxy => {
                            let score = t.profile_id.as_ref().and_then(|id| self.ctx.intel.scores(&[id.clone()], self.ctx.scenario()).into_iter().next());
                            hint(ui, format_args!(
                                "Connected · latency {} · ↑ {} ↓ {} through the proxy this session · quality {}",
                                t.latency_ms.map(|m| format!("{m} ms")).unwrap_or_else(|| "not measured yet".into()),
                                format_bytes(t.proxy_upload),
                                format_bytes(t.proxy_download),
                                score.and_then(|s| s.score).map(|v| format!("{v}/100")).unwrap_or_else(|| "not enough data".into())
                            ));
                        }
                        Hub::Direct => hint(ui, format_args!("↑ {} ↓ {} went direct this session (Iranian sites, your direct rules).", format_bytes(t.direct_upload), format_bytes(t.direct_download))),
                        Hub::Local => hint(ui, "Connections to this PC or your local network that passed through LoneShield."),
                    }
                }
                Some(NodeId::Dest(host)) => {
                    card_title(ui, host, Some("Destination"));
                    match dests.iter().find(|d| &d.host == host) {
                        None => hint(ui, "No traffic to it now."),
                        Some(d) => {
                            ui.row().gap(8).children(|ui| {
                                route_tag(ui, match d.hub {
                                    Hub::Direct => "DIRECT",
                                    Hub::Proxy => "PROXY",
                                    Hub::Local => "LOCAL",
                                });
                                tag(ui, &format!("{} open", d.open), if d.open > 0 { GREEN } else { TEXT_MUTED });
                            });
                            hint(ui, format_args!("Used by {} · ↑ {} ↓ {}", d.apps.join(", "), format_bytes(d.up), format_bytes(d.down)));
                            if !mask {
                                if ui.button(super::i18n::tr("Why this route?")).icon(IconName::Diagram).small().ghost().clicked() {
                                    self.open_simulator(d.apps.first().cloned(), Some(d.host.clone()));
                                }
                            }
                        }
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_masking() {
        assert!(is_local("192.168.1.10"));
        assert!(is_local("printer.local"));
        assert!(!is_local("8.8.8.8"));
        assert!(!is_local("github.com"));
        assert_eq!(mask_host("www.youtube.com"), "youtube.com");
        assert_eq!(mask_host("ganj.irandoc.ac.ir"), "irandoc.ac.ir");
        assert_eq!(mask_host("example.com"), "example.com");
        assert_eq!(mask_host("185.37.55.10"), "185.37.55.x");
    }
}
