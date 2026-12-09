//! Navigation: a tree of sections in the sidebar (expandable, remembered), pinned pages, a
//! search over pages and settings, and the breadcrumb shown above each page title.

use super::kit::{hint, TEXT_FAINT, TEXT_MUTED};
use super::{Page, LoneShield, Snap};
use crate::model::InterfaceMode;
use cpui::{IconName, Ui};
use std::cell::RefCell;

pub struct Section {
    pub key: &'static str,
    pub label: &'static str,
    pub icon: IconName,
    pub pages: &'static [Page],
}

/// The information architecture. A page appears in exactly one section.
pub const SECTIONS: &[Section] = &[
    Section { key: "connection", label: "Connection", icon: IconName::Server, pages: &[Page::Servers, Page::Groups, Page::Profiles, Page::Intelligence, Page::Sharing] },
    Section { key: "routing", label: "Routing", icon: IconName::GitBranch, pages: &[Page::Rules, Page::Packs, Page::Simulator, Page::Map] },
    Section { key: "monitoring", label: "Monitoring", icon: IconName::Monitor, pages: &[Page::Analytics, Page::Inspector, Page::Logs, Page::Timeline] },
    Section { key: "network", label: "Network", icon: IconName::Wifi, pages: &[Page::Health, Page::Networks, Page::Dns, Page::Benchmark, Page::Compat] },
    Section { key: "health", label: "Health", icon: IconName::ShieldCheck, pages: &[Page::Doctor, Page::Diagnostics] },
    Section { key: "app", label: "App", icon: IconName::Settings, pages: &[Page::Settings, Page::Backup] },
];

impl Page {
    fn english_label(self) -> &'static str {
        match self {
            Page::Dashboard => "Dashboard",
            Page::Profiles => "Profiles",
            Page::Servers => "Servers",
            Page::Add => "Add connection",
            Page::Groups => "Server groups",
            Page::Intelligence => "Intelligence",
            Page::Sharing => "LAN sharing",
            Page::Map => "Live Network Map",
            Page::Rules => "Rules",
            Page::Packs => "Rule packs",
            Page::Simulator => "Route simulator",
            Page::Logs => "Connection logs",
            Page::Analytics => "App traffic",
            Page::Doctor => "Doctor",
            Page::Diagnostics => "Diagnostics",
            Page::Health => "Internet health",
            Page::Networks => "Networks",
            Page::Dns => "Smart DNS",
            Page::Benchmark => "Benchmark",
            Page::Compat => "App compatibility",
            Page::Inspector => "Live connections",
            Page::Timeline => "Timeline",
            Page::Settings => "Settings",
            Page::Backup => "Backup & restore",
        }
    }

    pub fn label(self) -> &'static str {
        super::i18n::tr(self.english_label())
    }

    pub fn icon(self) -> IconName {
        match self {
            Page::Dashboard => IconName::Home,
            Page::Profiles => IconName::Layers,
            Page::Servers => IconName::Server,
            Page::Add => IconName::Plus,
            Page::Groups => IconName::Folders,
            Page::Intelligence => IconName::Sparkle,
            Page::Sharing => IconName::Share,
            Page::Map => IconName::Map,
            Page::Rules => IconName::ShieldCheck,
            Page::Packs => IconName::Package,
            Page::Simulator => IconName::Diagram,
            Page::Logs => IconName::List,
            Page::Analytics => IconName::Percent,
            Page::Doctor => IconName::Wrench,
            Page::Diagnostics => IconName::Compass,
            Page::Health => IconName::Globe,
            Page::Networks => IconName::Wifi,
            Page::Dns => IconName::Database,
            Page::Benchmark => IconName::Timer,
            Page::Compat => IconName::Modules,
            Page::Inspector => IconName::Eye,
            Page::Timeline => IconName::History,
            Page::Settings => IconName::Settings,
            Page::Backup => IconName::Archive,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Page::Dashboard => "dashboard",
            Page::Profiles => "profiles",
            Page::Servers => "servers",
            Page::Add => "add",
            Page::Groups => "groups",
            Page::Intelligence => "intelligence",
            Page::Sharing => "sharing",
            Page::Map => "map",
            Page::Rules => "rules",
            Page::Packs => "packs",
            Page::Simulator => "simulator",
            Page::Logs => "logs",
            Page::Analytics => "analytics",
            Page::Doctor => "doctor",
            Page::Diagnostics => "diagnostics",
            Page::Health => "health-check",
            Page::Networks => "networks",
            Page::Dns => "dns",
            Page::Benchmark => "benchmark",
            Page::Compat => "compat",
            Page::Inspector => "inspector",
            Page::Timeline => "timeline",
            Page::Settings => "settings",
            Page::Backup => "backup",
        }
    }

    pub fn all() -> Vec<Page> {
        std::iter::once(Page::Dashboard).chain(SECTIONS.iter().flat_map(|s| s.pages.iter().copied())).chain(std::iter::once(Page::Add)).collect()
    }

    pub fn from_key(k: &str) -> Option<Page> {
        Page::all().into_iter().find(|p| p.key() == k)
    }

    pub fn section(self) -> Option<&'static Section> {
        if self == Page::Add { SECTIONS.iter().find(|s| s.pages.contains(&Page::Servers)) }
        else { SECTIONS.iter().find(|s| s.pages.contains(&self)) }
    }
}

/// Words that find a page (its own name is always included), and settings that live on it.
fn keywords(p: Page) -> &'static [&'static str] {
    match p {
        Page::Servers => &["subscription", "import", "relay delay", "vless", "vmess", "trojan", "shadowsocks"],
        Page::Add => &["subscription", "import", "vless", "vmess", "trojan", "shadowsocks"],
        Page::Groups => &["failover", "group", "automatic server", "priority"],
        Page::Profiles => &["gaming", "development", "privacy", "default profile"],
        Page::Sharing => &["share", "lan", "phone", "hotspot", "other devices", "qr", "console"],
        Page::Intelligence => &["score", "recommendation", "speed test", "jitter", "loss", "automatic optimization"],
        Page::Rules => &["direct", "proxy", "domain", "program", "rule order", "iranian rule-set", "conflict", "inspector"],
        Page::Packs => &["rule pack", "source", "ai services", "streaming", "messaging"],
        Page::Simulator => &["simulate", "why", "which server", "test route", "batch"],
        Page::Map => &["network map", "connections", "destinations"],
        Page::Logs => &["log", "history", "core output"],
        Page::Analytics => &["traffic", "usage", "bandwidth", "upload limit", "alerts", "data"],
        Page::Doctor => &["problem", "fix", "repair", "auto reconnect"],
        Page::Diagnostics => &["test", "tun", "ipv6", "report", "export"],
        Page::Health => &["reality check", "internet works", "offline", "domestic", "international", "tls", "stability"],
        Page::Networks => &["isp", "provider", "wi-fi", "wifi", "mobile", "hotspot", "asn", "network profile"],
        Page::Dns => &["dns", "resolver", "leak", "private dns", "doh", "dot", "cache", "filtered"],
        Page::Benchmark => &["speed", "download", "upload", "jitter", "throttle", "stability test"],
        Page::Compat => &["udp", "discord", "steam", "game", "voice", "compatible", "stun"],
        Page::Inspector => &["connections", "inspector", "live", "rule matched", "sniff"],
        Page::Timeline => &["history", "events", "drops", "what happened"],
        Page::Settings => &["kill switch", "start with windows", "dns", "mtu", "sing-box", "proxy port", "updates", "shortcuts", "hotkeys", "notifications", "quick actions"],
        Page::Backup => &["backup", "restore", "migrate", "password", "encrypted", "recovery"],
        Page::Dashboard => &["connect", "status", "speed"],
    }
}

pub fn search(q: &str) -> Vec<(Page, String)> {
    let q = q.trim().to_lowercase();
    if q.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in Page::all() {
        if p.label().to_lowercase().contains(&q) || p.english_label().to_lowercase().contains(&q) {
            out.push((p, p.label().to_string()));
        } else if let Some(k) = keywords(p).iter().find(|k| k.contains(&q)) {
            out.push((p, format!("{} › {k}", p.label())));
        }
    }
    out.truncate(8);
    out
}

thread_local! {
    static CRUMB: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Set before a page is built; `kit::header` shows it above the title.
pub fn set_crumb(page: Page) {
    let text = page.section().map(|s| {
        if super::i18n::is_persian() {
            format!("{} ‹ {}", page.label(), super::i18n::tr(s.label))
        } else {
            format!("{} › {}", super::i18n::tr(s.label), page.label())
        }
    });
    CRUMB.with(|c| *c.borrow_mut() = text);
}

pub fn crumb() -> Option<String> {
    CRUMB.with(|c| c.borrow().clone())
}

impl LoneShield {
    pub(crate) fn nav_tree(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        if snap.settings.interface_mode == InterfaceMode::Simple {
            ui.sidebar_label(super::i18n::tr("Main"));
            ui.sidebar_item(&mut self.page, Page::Dashboard, super::i18n::tr("Connect")).icon(IconName::Home);
            let server_page = if self.page == Page::Add { Page::Add } else { Page::Servers };
            ui.sidebar_item(&mut self.page, server_page, super::i18n::tr("Servers")).icon(IconName::Server);
            ui.sidebar_label(super::i18n::tr("App"));
            ui.sidebar_item(&mut self.page, Page::Settings, super::i18n::tr("Settings")).icon(IconName::Settings);
            return;
        }
        let mut go: Option<Page> = None;
        let mut toggle: Option<&'static str> = None;
        let mut pin: Option<(Page, bool)> = None;
        ui.text_input(&mut self.nav_search).placeholder(super::i18n::tr("Search pages and settings")).w_fill();
        let results = search(&self.nav_search);
        if !self.nav_search.trim().is_empty() {
            if results.is_empty() {
                hint(ui, "Nothing found");
            }
            for (p, text) in &results {
                if ui.button(text.as_str()).icon(p.icon()).ghost().small().w_fill().clicked() {
                    go = Some(*p);
                }
            }
            ui.row().h(6).children(|_| {});
        }
        ui.sidebar_item(&mut self.page, Page::Dashboard, Page::Dashboard.label()).icon(IconName::Home);
        let pins: Vec<Page> = snap.settings.nav_pins.iter().filter_map(|k| Page::from_key(k)).collect();
        if !pins.is_empty() {
            ui.sidebar_label(super::i18n::tr("Pinned"));
            for p in &pins {
                ui.sidebar_item(&mut self.page, *p, p.label()).icon(p.icon());
            }
        }
        let open_count = self.ctx.doctor.open_keys().len();
        for s in SECTIONS {
            let open = snap.settings.nav_open.iter().any(|k| k == s.key) || s.pages.contains(&self.page) || (self.page == Page::Add && s.pages.contains(&Page::Servers));
            // A section heading: left-aligned like the sidebar labels, the whole row toggles it.
            let ((), header) = ui.row().w_fill().h(30).px(10).gap(8).items_center().rounded(7).children_with_response(|ui| {
                ui.icon(s.icon).size(14).text_color(TEXT_MUTED);
                ui.text(super::i18n::tr(s.label)).text_sm().font_semibold().text_color(TEXT_MUTED).w_fill();
                ui.icon(if open { IconName::ChevronDown } else if super::i18n::is_persian() { IconName::ChevronLeft } else { IconName::ChevronRight }).size(14).text_color(TEXT_FAINT);
            });
            ui.tooltip(&header, super::i18n::tr(if open { "Collapse" } else { "Expand" }));
            if header.clicked() {
                toggle = Some(s.key);
            }
            if open {
                for p in s.pages {
                    ui.row().w_fill().pl(14).children(|ui| {
                        let nav_page = if *p == Page::Servers && self.page == Page::Add { Page::Add } else { *p };
                        let item = ui.sidebar_item(&mut self.page, nav_page, p.label()).icon(p.icon());
                        let item = if *p == Page::Doctor && open_count > 0 { item.badge(open_count) } else { item };
                        let r = item.response();
                        if r.secondary_clicked() {
                            pin = Some((*p, !pins.contains(p)));
                        }
                        let _ = TEXT_FAINT;
                    });
                }
            }
        }
        if let Some(p) = go {
            self.page = p;
            self.nav_search.clear();
        }
        if let Some(k) = toggle {
            let currently = snap.settings.nav_open.iter().any(|x| x == k);
            self.update_settings(|s| {
                if currently {
                    s.nav_open.retain(|x| x != k);
                } else {
                    s.nav_open.push(k.to_string());
                }
            });
        }
        if let Some((p, add)) = pin {
            self.update_settings(|s| {
                s.nav_pins.retain(|x| x != p.key());
                if add {
                    s.nav_pins.push(p.key().to_string());
                }
            });
            self.toast_ok(if add { format!("{} pinned", p.label()) } else { format!("{} unpinned", p.label()) });
        }
        let _ = TEXT_MUTED;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_reachable_once_and_searchable() {
        let all = Page::all();
        for p in &all {
            let n = SECTIONS.iter().filter(|s| s.pages.contains(p)).count();
            // Add is a transient child of Servers: it shares that breadcrumb and nav highlight,
            // but is intentionally not a second sidebar entry.
            assert!(n == 1 || matches!(p, Page::Dashboard | Page::Add), "{p:?} in {n} sections");
            assert_eq!(Page::from_key(p.key()), Some(*p));
        }
        assert!(search("kill switch").iter().any(|(p, _)| *p == Page::Settings));
        assert!(search("failover").iter().any(|(p, _)| *p == Page::Groups));
        assert!(search("x").is_empty());
    }
}
