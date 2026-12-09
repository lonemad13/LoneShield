//! Quick Actions: the action dispatcher shared by global shortcuts, the tray, the palette and
//! the mini window; the palette itself; mini mode; and their settings.

use super::kit::{self, card_title, dot, hint, inset, panel, tag, GREEN, RED, TEXT_FAINT, TEXT_MUTED};
use super::pages::{format_bytes, mode_label, state_look};
use super::{Done, Page, LoneShield, Snap};
use crate::features;
use crate::model::{default_hotkeys, default_quick_actions, Hotkey, Mode, QuickAction};
use cpui::{IconName, Options, TableColumn, Ui, Window};

/// Requests for `update` (which owns window opening) and for the next frame.
#[derive(Default)]
pub struct Pending {
    pub show: bool,
    pub mini: bool,
    pub palette: bool,
    /// Open (`true`) or close (`false`) the floating bubble.
    pub bubble: Option<bool>,
}

pub fn mini_window() -> Window {
    Window::named("mini")
}

pub fn mini_options() -> Options {
    let mut o = Options::new("LoneShield mini").size(340, 470).min_size(300, 420).always_on_top(true).theme(kit::theme());
    if let Ok(icon) = cpui::Bitmap::from_png(include_bytes!("../../assets/window.png")) {
        o = o.icon(icon);
    }
    o
}

impl LoneShield {
    /// Runs a quick action from any entry point.
    pub(crate) fn quick(&mut self, action: QuickAction) {
        let running = matches!(self.ctx.tunnel.snapshot().state.as_str(), "connected" | "starting");
        match action {
            QuickAction::ToggleConnection => self.toggle_tunnel(running),
            QuickAction::ShowWindow => self.pending.show = true,
            QuickAction::OpenQuickActions => {
                self.pending.show = true;
                self.pending.palette = true;
            }
            QuickAction::NextProfile => {
                let (ctx, app) = (self.ctx.clone(), self.app.clone());
                self.spawn("profile", async move { features::next_profile(&ctx, app).await.map(Done::ProfileApplied) });
            }
            QuickAction::ToggleGamingMode | QuickAction::ToggleProxyMode => {
                let current = self.ctx.data.lock().unwrap().settings.mode;
                let target = if action == QuickAction::ToggleGamingMode { Mode::Gaming } else { Mode::Proxy };
                let mode = if current == target { Mode::Vpn } else { target };
                let (ctx, app) = (self.ctx.clone(), self.app.clone());
                self.spawn("mode", async move { features::set_mode(&ctx, app, mode).await.map(Done::Toast) });
            }
            QuickAction::OpenServers => {
                self.pending.show = true;
                self.page = Page::Servers;
            }
            QuickAction::UseRecommendedServer => {
                let active = self.ctx.data.lock().unwrap().active_profile_id.clone();
                match features::recommended(&self.ctx) {
                    Some((id, _, _)) if Some(&id) != active.as_ref() => self.switch_server(id),
                    Some((_, name, _)) => self.toast_ok(format!("{name}, the recommended server, is already in use")),
                    None => {
                        self.toast_err("No recommendation yet: analyze your servers on the Intelligence page");
                        self.pending.show = true;
                        self.page = Page::Intelligence;
                    }
                }
            }
            QuickAction::RunDoctor => {
                self.pending.show = true;
                self.page = Page::Doctor;
                self.start_doctor_scan();
            }
            QuickAction::RunDiagnostics => {
                self.pending.show = true;
                self.page = Page::Diagnostics;
                self.start_scan();
            }
            QuickAction::OpenNetworkMap => {
                self.pending.show = true;
                self.page = Page::Map;
            }
            QuickAction::MiniMode => self.pending.mini = true,
            QuickAction::FloatingBubble => {
                let on = !self.ctx.data.lock().unwrap().settings.bubble;
                self.update_settings(|s| s.bubble = on);
                self.pending.bubble = Some(on);
            }
        }
        if let Some(w) = &self.waker {
            w.wake();
        }
    }

    pub(crate) fn activate_profile(&mut self, id: String) {
        let (ctx, app) = (self.ctx.clone(), self.app.clone());
        self.spawn("profile", async move { features::activate_profile(&ctx, app, id, true).await.map(Done::ProfileApplied) });
    }

    pub(crate) fn switch_server(&mut self, id: String) {
        let (ctx, app) = (self.ctx.clone(), self.app.clone());
        self.spawn("switch", async move { features::switch_server(&ctx, app, id).await.map(Done::Toast) });
    }

    pub(crate) fn start_scan(&mut self) {
        if self.is_busy("scan") || self.is_busy("doctor") {
            return;
        }
        let ctx = self.ctx.clone();
        self.spawn("scan", async move { features::run_scan(&ctx, None).await.map(Done::Scan) });
    }

    pub(crate) fn start_doctor_scan(&mut self) {
        if self.is_busy("scan") || self.is_busy("doctor") {
            return;
        }
        let ctx = self.ctx.clone();
        self.spawn("doctor", async move { features::doctor_scan(&ctx).await.map(|(r, i)| Done::DoctorScan(r, i)) });
    }

    /// The Quick Actions palette (Ctrl+Alt+Q by default): search and run an action.
    pub(crate) fn palette(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        if std::mem::take(&mut self.pending.palette) {
            self.palette_search.clear();
            ui.open_dialog("quick");
        }
        let mut run: Option<QuickAction> = None;
        let mut profile: Option<String> = None;
        let mut server: Option<String> = None;
        let query = self.palette_search.trim().to_lowercase();
        ui.dialog("quick").title(super::i18n::tr("Quick Actions")).children(|ui| {
            ui.text_input(&mut self.palette_search).placeholder(super::i18n::tr("Search actions, profiles and servers")).w_fill();
            let (color, label) = state_look(&snap.tunnel.state);
            ui.row().gap(8).items_center().children(|ui| {
                dot(ui, color, 8.0);
                hint(ui, format_args!(
                    "{label} · {} · {}",
                    snap.tunnel.profile_name.clone().or_else(|| snap.active.as_ref().map(|id| snap.server_name(id))).unwrap_or_else(|| "no server".into()),
                    snap.active_usage_profile().map(|p| p.name.as_str()).unwrap_or("no profile")
                ));
            });
            let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
            ui.column().w_fill().gap(4).children(|ui| {
                for a in snap.settings.quick_actions.iter().filter(|a| matches(a.label())) {
                    let label = if *a == QuickAction::ToggleConnection { if snap.running() { "Disconnect" } else { "Connect" } } else { a.label() };
                    if ui.button(label).ghost().w_fill().clicked() {
                        run = Some(*a);
                    }
                }
            });
            let profiles: Vec<_> = snap.usage_profiles.iter().filter(|p| matches(&p.name) || matches("profile")).collect();
            if !profiles.is_empty() {
                hint(ui, if snap.running() { "Switch profile (reconnects)" } else { "Switch profile" });
                ui.flow().w_fill().gap(6).children(|ui| {
                    for p in profiles {
                        let active = snap.active_usage.as_deref() == Some(p.id.as_str());
                        let b = ui.button(&p.name).small();
                        if (if active { b.primary() } else { b.outline() }).disabled(active).clicked() {
                            profile = Some(p.id.clone());
                        }
                    }
                });
            }
            let servers: Vec<_> = snap.profiles.iter().filter(|p| !query.is_empty() && matches(&p.name)).take(6).collect();
            if !servers.is_empty() {
                hint(ui, if snap.running() { "Switch server (reconnects)" } else { "Select server" });
                for p in servers {
                    let active = snap.active.as_deref() == Some(p.id.as_str());
                    if ui.button(&p.name).ghost().small().disabled(active).clicked() {
                        server = Some(p.id.clone());
                    }
                }
            }
        });
        if let Some(a) = run {
            ui.close_dialog("quick");
            self.quick(a);
        }
        if let Some(id) = profile {
            ui.close_dialog("quick");
            self.activate_profile(id);
        }
        if let Some(id) = server {
            ui.close_dialog("quick");
            self.switch_server(id);
        }
    }

    /// Mini mode: a small always-on-top window with the essentials.
    pub(crate) fn mini_ui(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let t = &snap.tunnel;
        let running = snap.running();
        let (color, label) = state_look(&t.state);
        let mut toggle = false;
        let mut profile: Option<String> = None;
        let mut server: Option<String> = None;
        let mut open_main = false;
        ui.column().fill().p(16).gap(12).bg(kit::BG).children(|ui| {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                dot(ui, color, 10.0);
                ui.text(label).text_size(18).font_extrabold().w_fill();
                if ui.button(super::i18n::tr("Open")).icon(IconName::WindowMaximize).icon_only().small().ghost().tooltip(super::i18n::tr("Open LoneShield")).clicked() {
                    open_main = true;
                }
            });
            inset(ui).children(|ui| {
                ui.row().w_fill().justify_between().children(|ui| {
                    hint(ui, "Server");
                    ui.text(t.profile_name.clone().or_else(|| snap.active.as_ref().map(|id| snap.server_name(id))).unwrap_or_else(|| "None".into())).font_semibold().truncate();
                });
                ui.row().w_fill().justify_between().children(|ui| {
                    hint(ui, "Profile");
                    ui.text(snap.active_usage_profile().map(|p| p.name.clone()).unwrap_or_else(|| "None".into())).font_semibold();
                });
                ui.row().w_fill().justify_between().children(|ui| {
                    hint(ui, "Mode");
                    ui.text(mode_label(t.mode.unwrap_or(snap.settings.mode))).font_semibold();
                });
                if t.state == "connected" {
                    ui.row().w_fill().justify_between().children(|ui| {
                        hint(ui, "Speed");
                        ui.text(format_args!("↓ {}/s  ↑ {}/s", format_bytes(t.download_speed), format_bytes(t.upload_speed))).mono().text_sm();
                    });
                    ui.row().w_fill().justify_between().children(|ui| {
                        hint(ui, "Latency");
                        match t.latency_ms {
                            Some(ms) => drop(ui.text(format_args!("{ms} ms")).mono().text_sm()),
                            None => drop(ui.text(super::i18n::tr("not measured yet")).text_sm().text_color(TEXT_FAINT)),
                        }
                    });
                }
            });
            if let Some(e) = &t.error {
                ui.text(e).text_sm().text_color(RED);
            }
            let b = ui.button(if running { "Disconnect" } else { "Connect" }).icon(IconName::Power).large().w_fill();
            if (if running { b.danger() } else { b.primary() }).loading(self.is_busy("tunnel")).disabled(t.state == "stopping").clicked() {
                toggle = true;
            }
            let mut sel_profile = snap.active_usage.clone().unwrap_or_default();
            let options: Vec<(String, String)> = snap.usage_profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
            hint(ui, if running { "Profile (switching reconnects)" } else { "Profile" });
            if ui.select(&mut sel_profile, &options).w_fill().disabled(self.is_busy("profile")).changed() {
                profile = Some(sel_profile.clone());
            }
            let mut sel_server = snap.active.clone().unwrap_or_default();
            let servers: Vec<(String, String)> = snap.profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
            hint(ui, if running { "Server (switching reconnects)" } else { "Server" });
            if ui.select(&mut sel_server, &servers).w_fill().disabled(self.is_busy("switch") || servers.is_empty()).changed() {
                server = Some(sel_server.clone());
            }
        });
        if toggle {
            self.toggle_tunnel(running);
        }
        if let Some(id) = profile.filter(|id| Some(id) != snap.active_usage.as_ref()) {
            self.activate_profile(id);
        }
        if let Some(id) = server.filter(|id| Some(id) != snap.active.as_ref()) {
            self.switch_server(id);
        }
        if open_main {
            self.pending.show = true;
            if let Some(w) = &self.waker {
                w.wake();
            }
        }
    }

    /// Settings: global shortcuts, quick action list and notifications.
    pub(crate) fn quick_settings(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let mut hotkeys: Vec<Hotkey> = snap.settings.hotkeys.clone();
        let mut changed_keys = false;
        let states = self.hotkeys.as_ref().map(|h| h.states()).unwrap_or_default();
        // Recording: the next shortcut pressed in the window becomes the binding.
        if let Some(i) = self.recording {
            if let Some(sc) = ui.input().shortcuts.first().copied() {
                if let Some(text) = sc.to_text() {
                    match crate::hotkeys::parse(&text) {
                        Ok(_) => {
                            if let Some(h) = hotkeys.get_mut(i) {
                                h.keys = text;
                                h.enabled = true;
                                changed_keys = true;
                            }
                            self.recording = None;
                        }
                        Err(e) => {
                            self.toast_err(e);
                            self.recording = None;
                        }
                    }
                }
            }
            if ui.key_pressed(cpui::Key::Escape) {
                self.recording = None;
            }
        }
        panel(ui).children(|ui| {
            card_title(ui, "Keyboard shortcuts", Some("Work while LoneShield is in the background"));
            let dups = crate::hotkeys::duplicates(&hotkeys);
            let columns = [TableColumn::new(super::i18n::tr("Action")).w_fill(), TableColumn::new(super::i18n::tr("Shortcut")).w(190), TableColumn::new(super::i18n::tr("Status")).w(190), TableColumn::new(super::i18n::tr("")).w(150)];
            let mut remove = None;
            let mut record = None;
            let mut toggle = None;
            let recording = self.recording;
            let height = kit::table_height(ui, hotkeys.len());
            ui.table(&columns, hotkeys.len()).h(height).show(|row, i| {
                let h = &hotkeys[i];
                row.text(super::i18n::tr_dynamic(h.action.label()));
                row.cell(|ui| {
                    if recording == Some(i) {
                        tag(ui, "Press the keys…", kit::AMBER);
                    } else {
                        ui.kbd(crate::hotkeys::display(&h.keys));
                    }
                });
                row.cell(|ui| {
                    let state = states.iter().find(|s| s.action == h.action && s.keys == h.keys);
                    match state.map(|s| s.result.clone()) {
                        _ if !h.enabled => tag(ui, "Off", TEXT_MUTED),
                        _ if dups.contains(&h.keys) => tag(ui, "Conflict inside LoneShield", RED),
                        Some(Ok(())) => tag(ui, "Active", GREEN),
                        Some(Err(e)) => tag(ui, &e, RED),
                        None => tag(ui, "Applying…", TEXT_MUTED),
                    }
                });
                row.cell(|ui| {
                    ui.row().gap(4).children(|ui| {
                        let mut on = h.enabled;
                        if ui.switch(&mut on, super::i18n::tr("")).aria_label(super::i18n::tr("Enabled")).changed() {
                            toggle = Some((i, on));
                        }
                        if ui.button(super::i18n::tr("Change")).small().ghost().clicked() {
                            record = Some(i);
                        }
                        if ui.button(super::i18n::tr("Remove")).icon(IconName::Close).icon_only().small().ghost().tooltip(super::i18n::tr("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            });
            if let Some((i, on)) = toggle {
                hotkeys[i].enabled = on;
                changed_keys = true;
            }
            if let Some(i) = record {
                self.recording = Some(i);
            }
            if let Some(i) = remove {
                hotkeys.remove(i);
                changed_keys = true;
            }
            ui.row().gap(8).items_center().children(|ui| {
                let unused: Vec<(QuickAction, &str)> = QuickAction::ALL.iter().filter(|a| !hotkeys.iter().any(|h| h.action == **a)).map(|a| (*a, a.label())).collect();
                if !unused.is_empty() {
                    let more = ui.button(super::i18n::tr("Add shortcut")).icon(IconName::Plus).small().outline().response();
                    ui.dropdown_menu(&more).children(|ui| {
                        for (a, label) in &unused {
                            if ui.menu_item(*label).clicked() {
                                hotkeys.push(Hotkey { action: *a, keys: String::new(), enabled: false });
                                self.recording = Some(hotkeys.len() - 1);
                                changed_keys = true;
                            }
                        }
                    });
                }
                if ui.button(super::i18n::tr("Restore defaults")).small().ghost().clicked() {
                    hotkeys = default_hotkeys();
                    changed_keys = true;
                }
            });
            hint(ui, "\"Taken by another program\" means Windows gave that shortcut to another app first; choose different keys.");
        });
        if changed_keys {
            let list = hotkeys.clone();
            if self.update_settings(|s| s.hotkeys = list.clone()) {
                if let Some(h) = &self.hotkeys {
                    h.reload(list);
                }
                ui.request_repaint_after(std::time::Duration::from_millis(300));
            }
        }

        panel(ui).children(|ui| {
            card_title(ui, "Quick actions", Some("Shown in the Quick Actions palette and the tray menu"));
            let mut list = snap.settings.quick_actions.clone();
            let mut changed = false;
            ui.grid(260).w_fill().gap(6).children(|ui| {
                for a in QuickAction::ALL {
                    let mut on = list.contains(&a);
                    if ui.checkbox(&mut on, super::i18n::tr_dynamic(a.label())).changed() {
                        if on {
                            list.push(a);
                        } else {
                            list.retain(|x| *x != a);
                        }
                        changed = true;
                    }
                }
            });
            if ui.button(super::i18n::tr("Restore defaults")).small().ghost().clicked() {
                list = default_quick_actions();
                changed = true;
            }
            if changed {
                self.update_settings(|s| s.quick_actions = list.clone());
            }
            card_title(ui, "Floating bubble", None);
            hint(ui, "A small round button that stays on top of every window. Click it for a half-circle menu of the actions above with your connection's state; drag it anywhere, double-click to open LoneShield, right-click to hide it.");
            let mut on = snap.settings.bubble;
            if ui.switch(&mut on, super::i18n::tr("Show the floating bubble")).changed() {
                self.update_settings(|s| s.bubble = on);
                self.pending.bubble = Some(on);
            }
            ui.row().gap(10).items_center().children(|ui| {
                let mut op = snap.settings.bubble_opacity;
                hint(ui, "Opacity when the pointer is elsewhere");
                if ui.number_input(&mut op, 15..=100).w(90).changed() && op != snap.settings.bubble_opacity {
                    self.update_settings(|s| s.bubble_opacity = op);
                }
                hint(ui, "%");
            });
            ui.row().gap(8).children(|ui| {
                if ui.button(super::i18n::tr("Open mini mode")).icon(IconName::FloatingWindow).small().outline().clicked() {
                    self.pending.mini = true;
                }
                if ui.button(super::i18n::tr("Open Quick Actions")).icon(IconName::Zap).small().outline().clicked() {
                    self.pending.palette = true;
                }
            });
        });

        panel(ui).children(|ui| {
            card_title(ui, "Notifications", None);
            let mut n = snap.settings.notifications.clone();
            let before = n.clone();
            ui.switch(&mut n.connected, super::i18n::tr("Connection established"));
            ui.switch(&mut n.interrupted, super::i18n::tr("Connection interrupted or server not answering"));
            ui.switch(&mut n.profile_switched, super::i18n::tr("Profile switched"));
            ui.switch(&mut n.server_changed, super::i18n::tr("Server changed"));
            ui.switch(&mut n.recovery, super::i18n::tr("Automatic recovery and repairs"));
            if n != before {
                self.update_settings(|s| s.notifications = n.clone());
            }
            if ui.button(super::i18n::tr("Send a test notification")).small().ghost().clicked() {
                crate::notify::send(true, "LoneShield", "Notifications work.");
            }
        });
    }
}
