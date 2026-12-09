//! Server groups, rule packs, the route simulator, app traffic analytics, and backup & restore.

use super::kit::{self, card_title, dot, hint, icon_tile, inset, panel, route_tag, tag, tag_neutral, AMBER, DIRECT, GREEN, PROXY, RED, TEXT_FAINT, TEXT_MUTED};
use super::pages::{delay_color, divider, field_w, format_bytes, format_time};
use super::{Done, Page, LoneShield, Snap};
use crate::backup::Category;
use crate::features;
use crate::model::{GroupStrategy, RulePack, ServerGroup, Via};
use crate::route_eval::{Request, StepStatus};
use cpui::{IconName, Rect, Sizing, TableColumn, Ui};
use std::collections::HashSet;

pub enum Restore {
    None,
    Password { path: std::path::PathBuf, header: crate::backup::Header },
    Preview { path: std::path::PathBuf, header: crate::backup::Header, payload: serde_json::Value, cats: Vec<Category>, replace: bool },
}

impl Default for Restore {
    fn default() -> Self {
        Restore::None
    }
}

#[derive(Default)]
pub struct AdvState {
    pub group_edit: Option<ServerGroup>,
    // Simulator
    pub sim_program: String,
    pub sim_dest: String,
    pub sim_port: u16,
    pub sim_resolve: bool,
    pub sim_result: Option<features::SimResult>,
    pub batch: String,
    pub batch_results: Vec<(String, Result<features::SimResult, String>)>,
    pub findings: Option<Vec<features::Finding>>,
    // Packs
    pub pack_preview: Option<(RulePack, crate::packs::Preview, Option<String>)>,
    pub open_pack_preview: bool,
    pub pack_details: Option<String>,
    pub pack_import: String,
    pub pack_name: String,
    pub pack_desc: String,
    pub pack_cat: String,
    pub pack_rules: HashSet<String>,
    pub pack_move: bool,
    pub source_name: String,
    pub source_url: String,
    // Analytics
    pub range: u8,
    pub custom_days: u32,
    pub app_search: String,
    pub route_filter: Option<&'static str>,
    pub sort: u8,
    pub active_only: bool,
    pub app: Option<String>,
    pub limit_program: String,
    pub limit_kbps: u32,
    // Backup
    pub cats: Vec<Category>,
    pub pw: String,
    pub pw2: String,
    pub restore_pw: String,
    pub auto_pw: String,
    pub restore: Restore,
    pub pending_backup: Option<(Vec<Category>, String)>,
}

/// "Direct", "Proxy (active)", "Server X", "Group G", "Automatic" choices for a rule or pack.
pub fn via_options(snap: &Snap) -> Vec<(Option<Via>, String)> {
    let mut v: Vec<(Option<Via>, String)> = vec![(None, "Active server".into()), (Some(Via::Auto), "Automatic (best measured)".into())];
    v.extend(snap.groups.iter().map(|g| (Some(Via::Group(g.id.clone())), format!("Group: {}", g.name))));
    v.extend(snap.profiles.iter().map(|p| (Some(Via::Server(p.id.clone())), format!("Server: {}", p.name))));
    v
}

pub fn via_label(via: &Option<Via>, snap: &Snap) -> String {
    match via {
        None => "Active server".into(),
        Some(Via::Auto) => "Automatic".into(),
        Some(Via::Group(id)) => snap.groups.iter().find(|g| &g.id == id).map(|g| format!("Group {}", g.name)).unwrap_or_else(|| "Removed group".into()),
        Some(Via::Server(id)) => snap.profiles.iter().find(|p| &p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| "Removed server".into()),
    }
}

impl LoneShield {
    // ---------------------------------------------------------------- server groups

    pub(crate) fn groups_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let live = self.ctx.groups.snapshot();
        let events = self.ctx.groups.events();
        let mut edit: Option<ServerGroup> = None;
        let mut delete: Option<String> = None;
        let mut test: Option<String> = None;
        let mut toggle: Option<(ServerGroup, bool)> = None;
        kit::page(ui, 20.0, |ui| {
            let mut create = false;
            kit::header(ui, "Server groups", "Route traffic through a group of servers that fails over, picks the best one, or stays fixed.", |ui| {
                if ui.button(super::i18n::tr("New group")).icon(IconName::Plus).primary().disabled(snap.profiles.is_empty()).clicked() {
                    create = true;
                }
            });
            if create {
                edit = Some(ServerGroup { id: String::new(), name: String::new(), description: String::new(), members: Vec::new(), strategy: GroupStrategy::Failover, preferred: None, enabled: true, check_secs: 60, fail_threshold: 3, recover_threshold: 3 });
            }
            if snap.groups.is_empty() {
                panel(ui).children(|ui| {
                    ui.empty(super::i18n::tr("No groups yet")).icon(IconName::Folders).description(super::i18n::tr("Make a group, then choose it as the server of a rule or a rule pack: Gaming through two low-latency servers that fail over, Streaming through the fastest one, and so on."));
                });
            }
            for g in &snap.groups {
                let l = live.iter().find(|x| x.group_id.as_deref() == Some(g.id.as_str()));
                let users = snap.rules.iter().filter(|r| r.via == Some(Via::Group(g.id.clone()))).count() + snap.packs.iter().filter(|p| p.via == Some(Via::Group(g.id.clone()))).count();
                ui.key(&g.id, |ui| {
                    panel(ui).children(|ui| {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            icon_tile(ui, IconName::Folders, if g.enabled { DIRECT } else { TEXT_FAINT }, 32.0);
                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.row().gap(8).items_center().children(|ui| {
                                    ui.text(&g.name).text_size(16).font_bold();
                                    tag_neutral(ui, g.strategy.label());
                                    if !g.enabled {
                                        tag(ui, "Off", TEXT_MUTED);
                                    }
                                    if let Some(h) = l.and_then(|l| l.held.clone()) {
                                        let ((), r) = ui.row().children_with_response(|ui| tag(ui, "Paused", AMBER));
                                        ui.tooltip(&r, h);
                                    }
                                });
                                hint(ui, format_args!("{}{} · used by {users} rule(s) or pack(s) · checked every {} s", if g.description.is_empty() { String::new() } else { format!("{} · ", g.description) }, match g.strategy {
                                    GroupStrategy::Failover => "first healthy server in priority order",
                                    GroupStrategy::Auto => "best measured server",
                                    GroupStrategy::Fixed => "always the preferred server",
                                }, g.check_secs));
                            });
                            let mut on = g.enabled;
                            if ui.switch(&mut on, super::i18n::tr("")).aria_label(super::i18n::tr("Enabled")).changed() {
                                toggle = Some((g.clone(), on));
                            }
                            if ui.button(super::i18n::tr("Test")).small().outline().loading(self.is_busy(&format!("group:{}", g.id))).clicked() {
                                test = Some(g.id.clone());
                            }
                            if ui.button(super::i18n::tr("Edit")).small().ghost().clicked() {
                                edit = Some(g.clone());
                            }
                            if ui.button(super::i18n::tr("Delete")).icon(IconName::Trash).icon_only().small().ghost().tooltip(super::i18n::tr("Delete")).clicked() {
                                delete = Some(g.id.clone());
                            }
                        });
                        let columns = [TableColumn::new(super::i18n::tr("#")).w(32), TableColumn::new(super::i18n::tr("Server")).w_fill(), TableColumn::new(super::i18n::tr("Health")).w(150), TableColumn::new(super::i18n::tr("Score")).w(70), TableColumn::new(super::i18n::tr("")).w(90)];
                        let scores = self.ctx.intel.scores(&g.members, self.ctx.scenario());
                        let height = kit::table_height(ui, g.members.len());
                        ui.table(&columns, g.members.len()).h(height).show(|row, i| {
                            let id = &g.members[i];
                            row.text(i + 1).mono().text_sm().text_color(TEXT_MUTED);
                            row.cell(|ui| {
                                ui.row().gap(6).items_center().children(|ui| {
                                    ui.text(snap.server_name(id)).truncate();
                                    if g.preferred.as_ref() == Some(id) {
                                        tag(ui, "Preferred", DIRECT);
                                    }
                                });
                            });
                            let m = l.and_then(|l| l.members.iter().find(|m| &m.server_id == id));
                            row.cell(|ui| match m {
                                Some(m) if m.checked_at.is_some() => match m.last_ms {
                                    Some(ms) => drop(ui.text(format_args!("{ms} ms · {} ok", m.ok_streak)).mono().text_sm().text_color(delay_color(ms as u64))),
                                    None => drop(ui.text(format_args!("no answer ×{}", m.fail_streak)).text_sm().text_color(RED)),
                                },
                                _ if l.is_some() => drop(ui.text(super::i18n::tr("not checked yet")).text_sm().text_color(TEXT_FAINT)),
                                _ => drop(ui.text(super::i18n::tr("checked while connected")).text_sm().text_color(TEXT_FAINT)),
                            });
                            row.cell(|ui| match scores.iter().find(|s| &s.server_id == id).and_then(|s| s.score) {
                                Some(v) => drop(ui.text(v).mono().text_sm().text_color(super::intel_page::score_color(v))),
                                None => drop(ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT)),
                            });
                            row.cell(|ui| {
                                if l.map(|l| l.members.iter().any(|m| &m.server_id == id && m.tag == l.active)).unwrap_or(false) {
                                    tag(ui, "Active", GREEN);
                                }
                            });
                        });
                    });
                });
            }
            panel(ui).children(|ui| {
                card_title(ui, "Recent switches", Some("This session"));
                if events.is_empty() {
                    hint(ui, "No group has switched servers yet.");
                }
                for e in events.iter().take(12) {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        dot(ui, if e.ok { GREEN } else { RED }, 7.0);
                        ui.text(format_time(Some(e.ts))).mono().text_sm().text_color(TEXT_MUTED);
                        ui.text(format_args!("{}: {} → {}", e.group, e.from, e.to)).text_sm().w_fill().truncate();
                        hint(ui, &e.reason);
                    });
                }
            });
            self.group_dialog(ui, snap);
        });
        if let Some(g) = edit {
            self.adv.group_edit = Some(g);
            ui.open_dialog("group-edit");
        }
        if let Some((mut g, on)) = toggle {
            g.enabled = on;
            if let Err(e) = features::save_group(&self.ctx, g) {
                self.toast_err(e);
            } else if snap.running() {
                self.toast_ok("Saved; applies on the next connect");
            }
        }
        if let Some(id) = delete {
            match features::delete_group(&self.ctx, &id) {
                Ok(0) => self.toast_ok("Group deleted"),
                Ok(n) => self.toast_ok(format!("Group deleted; {n} rule(s) that used it now use the active server")),
                Err(e) => self.toast_err(e),
            }
        }
        if let Some(id) = test {
            let ctx = self.ctx.clone();
            self.spawn(&format!("group:{id}"), async move { features::test_group(&ctx, id).await.map(Done::Toast) });
        }
        if !live.is_empty() {
            ui.request_repaint_after(std::time::Duration::from_secs(5));
        }
    }

    fn group_dialog(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let mut save = false;
        if let Some(g) = self.adv.group_edit.as_mut() {
            ui.dialog("group-edit").title(if g.id.is_empty() { "New server group" } else { "Edit server group" }).children(|ui| {
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, "Name", |ui| {
                        ui.text_input(&mut g.name).placeholder(super::i18n::tr("Gaming")).w_fill();
                    });
                    field_w(ui, Some(200.0), "Strategy", |ui| {
                        let opts = [(GroupStrategy::Failover, super::i18n::tr("Failover")), (GroupStrategy::Auto, super::i18n::tr("Automatic")), (GroupStrategy::Fixed, super::i18n::tr("Fixed priority"))];
                        ui.select(&mut g.strategy, &opts).w_fill();
                    });
                });
                ui.field(super::i18n::tr("Description")).children(|ui| {
                    ui.text_input(&mut g.description).w_fill();
                });
                hint(ui, match g.strategy {
                    GroupStrategy::Failover => "Uses the first server that answers, in the order below; returns to a higher one once it answers again.",
                    GroupStrategy::Auto => "Uses the server with the best measured quality for your profile, switching only for a clear and lasting gain.",
                    GroupStrategy::Fixed => "Always uses the preferred server; the others are only checked.",
                });
                ui.text(super::i18n::tr("Servers, highest priority first")).font_semibold();
                let mut up = None;
                let mut remove = None;
                for (i, id) in g.members.iter().enumerate() {
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        ui.text(i + 1).mono().text_sm().text_color(TEXT_MUTED).w(20);
                        ui.text(snap.server_name(id)).w_fill().truncate();
                        if ui.button(super::i18n::tr("Up")).icon(IconName::ArrowUp).icon_only().small().ghost().disabled(i == 0).tooltip(super::i18n::tr("Move up")).clicked() {
                            up = Some(i);
                        }
                        let mut pref = g.preferred.as_ref() == Some(id);
                        if ui.checkbox(&mut pref, super::i18n::tr("Preferred")).changed() {
                            g.preferred = if pref { Some(id.clone()) } else { None };
                        }
                        if ui.button(super::i18n::tr("Remove")).icon(IconName::Close).icon_only().small().ghost().tooltip(super::i18n::tr("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = up {
                    g.members.swap(i, i - 1);
                }
                if let Some(i) = remove {
                    g.members.remove(i);
                }
                let mut add = String::new();
                let options: Vec<(String, String)> = std::iter::once((String::new(), super::i18n::tr("Add a server…").to_string())).chain(snap.profiles.iter().filter(|p| !g.members.contains(&p.id)).map(|p| (p.id.clone(), p.name.clone()))).collect();
                if ui.select(&mut add, &options).w_fill().changed() && !add.is_empty() {
                    g.members.push(add);
                }
                ui.collapsible("Health checks").children(|ui| {
                    ui.row().w_fill().gap(12).children(|ui| {
                        field_w(ui, None, "Check every (s)", |ui| {
                            ui.number_input(&mut g.check_secs, 30..=3600).w_fill();
                        });
                        field_w(ui, None, "Leave after failed checks", |ui| {
                            ui.number_input(&mut g.fail_threshold, 1..=10).w_fill();
                        });
                        field_w(ui, None, "Return after good checks", |ui| {
                            ui.number_input(&mut g.recover_threshold, 1..=20).w_fill();
                        });
                    });
                    hint(ui, "A group never switches more than once a minute or six times an hour.");
                });
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(super::i18n::tr("Save")).primary().disabled(g.name.trim().is_empty() || g.members.is_empty()).clicked() {
                        save = true;
                    }
                });
            });
        }
        if save {
            if let Some(g) = self.adv.group_edit.clone() {
                match features::save_group(&self.ctx, g) {
                    Ok(_) => {
                        self.adv.group_edit = None;
                        ui.close_dialog("group-edit");
                        self.toast_ok(if snap.running() { "Group saved; applies on the next connect" } else { "Group saved" });
                    }
                    Err(e) => self.toast_err(e),
                }
            }
        }
    }

    // ---------------------------------------------------------------- route simulator

    pub(crate) fn open_simulator(&mut self, program: Option<String>, dest: Option<String>) {
        self.adv.sim_program = program.unwrap_or_default();
        self.adv.sim_dest = dest.unwrap_or_default();
        self.adv.sim_resolve = true;
        self.page = Page::Simulator;
        self.run_simulation();
    }

    fn run_simulation(&mut self) {
        let req = Request { process: Some(self.adv.sim_program.clone()), domain: Some(self.adv.sim_dest.clone()), ip: None, port: if self.adv.sim_port == 0 { 443 } else { self.adv.sim_port }, udp: false };
        let (ctx, resolve) = (self.ctx.clone(), self.adv.sim_resolve);
        self.spawn("sim", async move { features::simulate(&ctx, req, resolve).await.map(Done::Sim) });
    }

    pub(crate) fn simulator_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let history = features::sim_history(&self.ctx);
        let mut rerun: Option<Request> = None;
        let mut batch = false;
        let mut inspect = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "Route simulator", "See which route a connection would take, and why, without connecting anywhere.", |_| {});
            panel(ui).children(|ui| {
                let mut run = false;
                ui.row().w_fill().gap(10).items_end().children(|ui| {
                    field_w(ui, Some(220.0), "Program (name or path)", |ui| {
                        ui.text_input(&mut self.adv.sim_program).placeholder(super::i18n::tr("chrome.exe")).w_fill();
                    });
                    field_w(ui, None, "Site or address", |ui| {
                        if ui.text_input(&mut self.adv.sim_dest).placeholder(super::i18n::tr("github.com")).w_fill().submitted() {
                            run = true;
                        }
                    });
                    field_w(ui, Some(90.0), "Port", |ui| {
                        if self.adv.sim_port == 0 {
                            self.adv.sim_port = 443;
                        }
                        ui.number_input(&mut self.adv.sim_port, 1..=65535).w_fill();
                    });
                    if ui.button(super::i18n::tr("Simulate")).icon(IconName::Play).primary().loading(self.is_busy("sim")).clicked() {
                        run = true;
                    }
                });
                ui.row().gap(16).items_center().children(|ui| {
                    ui.checkbox(&mut self.adv.sim_resolve, super::i18n::tr("Resolve the name (to check address rules)"));
                    hint(ui, format_args!("Profile: {} · mode {}", snap.active_usage_profile().map(|p| p.name.as_str()).unwrap_or("none"), super::pages::mode_label(snap.settings.mode)));
                });
                if run {
                    self.run_simulation();
                }
            });

            if let Some(r) = self.adv.sim_result.clone() {
                panel(ui).children(|ui| {
                    ui.row().w_fill().gap(14).items_center().children(|ui| {
                        let direct = r.outbound == "Direct";
                        icon_tile(ui, if direct { IconName::Globe } else { IconName::Server }, if direct { DIRECT } else { PROXY }, 40.0);
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text(&r.outbound).text_size(18).font_extrabold();
                            ui.text(format_args!("Decided by: {}", r.rule)).text_sm();
                        });
                        if r.decision.estimated {
                            let ((), rr) = ui.row().children_with_response(|ui| tag(ui, "Estimated", AMBER));
                            ui.tooltip(&rr, super::i18n::tr("Part of the decision depends on information only real traffic provides (see below)."));
                        } else {
                            tag(ui, "Rules fully evaluated", GREEN);
                        }
                    });
                    inset(ui).gap(6).children(|ui| {
                        for (k, v) in [
                            ("Request", format!("{}{}{}", r.request.process.clone().map(|p| format!("{p} → ")).unwrap_or_default(), r.request.domain.clone().unwrap_or_default(), r.request.ip.map(|i| format!(" ({i})")).unwrap_or_default())),
                            ("DNS", r.dns.clone()),
                            ("Profile", format!("{} · {} mode", r.profile, super::pages::mode_label(r.mode))),
                        ] {
                            ui.row().w_fill().gap(10).children(|ui| {
                                ui.text(k).text_sm().font_semibold().w(70);
                                ui.text(v).text_sm().w_fill();
                            });
                        }
                        if let Some(res) = &r.resolved {
                            ui.row().w_fill().gap(10).children(|ui| {
                                ui.text(super::i18n::tr("Address")).text_sm().font_semibold().w(70);
                                ui.text(res).text_sm().w_fill();
                            });
                        }
                    });
                    for n in &r.decision.runtime {
                        ui.row().gap(8).children(|ui| {
                            ui.icon(IconName::Info).size(14).text_color(AMBER);
                            ui.text(n).text_sm().text_color(TEXT_MUTED);
                        });
                    }
                    for w in &r.warnings {
                        ui.alert(w).warning();
                    }
                    divider(ui);
                    ui.text(super::i18n::tr("How the decision was made")).font_semibold();
                    // The flow: every rule in order; the deciding one highlighted, the rest faded.
                    ui.column().w_fill().gap(0).children(|ui| {
                        for (n, s) in r.decision.steps.iter().enumerate() {
                            let (color, mark) = match s.status {
                                StepStatus::Decided => (GREEN, "Decided"),
                                StepStatus::Applied => (DIRECT, "Applied"),
                                StepStatus::Depends => (AMBER, "Runtime-dependent"),
                                StepStatus::NotMatched => (TEXT_MUTED, "No match"),
                                StepStatus::NotReached => (TEXT_FAINT, "Not reached"),
                            };
                            let label = match s.rule {
                                Some(i) => r.rule_labels.get(i).cloned().unwrap_or_else(|| s.label.clone()),
                                None => s.source.clone(),
                            };
                            ui.row().w_fill().gap(10).items_center().children(|ui| {
                                ui.column().w(18).items_center().children(|ui| {
                                    dot(ui, color, if s.status == StepStatus::Decided { 12.0 } else { 8.0 });
                                });
                                ui.column().w_fill().py(4).gap(1).children(|ui| {
                                    let t = ui.text(format_args!("{}. {label}", n + 1)).text_sm();
                                    drop(if s.status == StepStatus::Decided { t.font_bold() } else if s.status == StepStatus::NotReached { t.text_color(TEXT_FAINT) } else { t });
                                    if s.status != StepStatus::NotReached {
                                        ui.text(&s.reason).text_sm().text_color(TEXT_MUTED);
                                    }
                                });
                                tag(ui, mark, color);
                            });
                        }
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            ui.column().w(18).items_center().children(|ui| dot(ui, if r.decision.decided_by.is_none() { GREEN } else { TEXT_FAINT }, 8.0));
                            ui.text(super::i18n::tr("Final rule: everything else goes through the proxy")).text_sm().text_color(if r.decision.decided_by.is_none() { kit::TEXT } else { TEXT_FAINT }).w_fill();
                        });
                    });
                });
            }

            // Batch
            panel(ui).children(|ui| {
                card_title(ui, "Batch simulation", Some("One per line: site, or program and site"));
                ui.text_input(&mut self.adv.batch).multiline(4).placeholder(super::i18n::tr("github.com\nchrome.exe youtube.com\ntelegram.exe 149.154.167.51")).w_fill();
                ui.row().gap(8).children(|ui| {
                    if ui.button(super::i18n::tr("Simulate all")).outline().loading(self.is_busy("batch")).disabled(self.adv.batch.trim().is_empty()).clicked() {
                        batch = true;
                    }
                });
                if !self.adv.batch_results.is_empty() {
                    let rows = &self.adv.batch_results;
                    let columns = [TableColumn::new(super::i18n::tr("Destination")).w_fill(), TableColumn::new(super::i18n::tr("Program")).w(120), TableColumn::new(super::i18n::tr("Rule")).w(260), TableColumn::new(super::i18n::tr("Route")).w(180)];
                    let height = kit::table_height(ui, rows.len());
                    ui.table(&columns, rows.len()).h(height).show(|row, i| {
                        let (line, res) = &rows[i];
                        match res {
                            Ok(r) => {
                                row.text(r.request.domain.clone().or(r.request.ip.map(|i| i.to_string())).unwrap_or_default()).mono().text_sm();
                                row.text(r.request.process.clone().unwrap_or_else(|| "—".into())).text_sm().text_color(TEXT_MUTED);
                                row.text(&r.rule).text_sm().truncate().tooltip(r.rule.as_str());
                                row.cell(|ui| {
                                    ui.row().gap(6).items_center().children(|ui| {
                                        ui.text(&r.outbound).text_sm().truncate();
                                        if r.decision.estimated {
                                            tag(ui, "est.", AMBER);
                                        }
                                    });
                                });
                            }
                            Err(e) => {
                                row.text(line).mono().text_sm();
                                row.text("—");
                                row.text(e).text_sm().text_color(RED);
                                row.text("—");
                            }
                        }
                    });
                }
            });

            // Rule inspector
            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(super::i18n::tr("Rule inspector")).text_size(16).font_bold();
                    if ui.button(super::i18n::tr("Check all rules")).icon(IconName::Search).small().outline().loading(self.is_busy("inspect")).clicked() {
                        inspect = true;
                    }
                });
                hint(ui, "Finds rules that never apply because an earlier one always decides, rules that disagree, and rules whose server is gone.");
                match &self.adv.findings {
                    None => {}
                    Some(f) if f.is_empty() => {
                        ui.alert(super::i18n::tr("Every rule can apply and none contradict each other.")).success();
                    }
                    Some(f) => {
                        for x in f {
                            inset(ui).gap(4).children(|ui| {
                                ui.row().gap(8).items_center().children(|ui| {
                                    tag(ui, match x.kind {
                                        "conflict" => "Conflict",
                                        "redundant" => "Redundant",
                                        _ => "Ineffective",
                                    }, if x.kind == "redundant" { TEXT_MUTED } else { AMBER });
                                    ui.text(&x.rule).text_sm().font_semibold().w_fill().truncate();
                                });
                                ui.text(&x.problem).text_sm();
                                ui.text(&x.suggestion).text_sm().text_color(TEXT_MUTED);
                            });
                        }
                    }
                }
            });

            // History
            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(super::i18n::tr("Recent simulations")).text_size(16).font_bold();
                    if !history.is_empty() && ui.button(super::i18n::tr("Clear")).small().ghost().clicked() {
                        features::sim_history_clear(&self.ctx);
                    }
                });
                if history.is_empty() {
                    hint(ui, "Simulations you run are kept here (on this computer only).");
                }
                for h in history.iter().take(10) {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(format_time(Some(h.ts))).mono().text_sm().text_color(TEXT_MUTED);
                        ui.text(format_args!("{}{}", h.request.process.clone().map(|p| format!("{p} → ")).unwrap_or_default(), h.request.domain.clone().or(h.request.ip.map(|i| i.to_string())).unwrap_or_default())).text_sm().w_fill().truncate();
                        ui.text(&h.outbound).text_sm().truncate();
                        if ui.button(super::i18n::tr("Again")).small().ghost().tooltip(super::i18n::tr("Run again with today's rules, to compare")).clicked() {
                            rerun = Some(h.request.clone());
                        }
                    });
                }
            });
        });
        if let Some(req) = rerun {
            self.adv.sim_program = req.process.unwrap_or_default();
            self.adv.sim_dest = req.domain.or(req.ip.map(|i| i.to_string())).unwrap_or_default();
            self.run_simulation();
        }
        if batch {
            let lines: Vec<String> = self.adv.batch.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(100).collect();
            let (ctx, resolve) = (self.ctx.clone(), self.adv.sim_resolve);
            self.spawn("batch", async move {
                let mut out = Vec::new();
                for line in lines {
                    let mut parts = line.split_whitespace();
                    let (a, b) = (parts.next().unwrap_or(""), parts.next());
                    let req = match b {
                        Some(dest) => Request { process: Some(a.into()), domain: Some(dest.into()), port: 443, ..Default::default() },
                        None => Request { domain: Some(a.into()), port: 443, ..Default::default() },
                    };
                    out.push((line.clone(), features::simulate(&ctx, req, resolve).await));
                }
                Ok(Done::Batch(out))
            });
        }
        if inspect {
            let ctx = self.ctx.clone();
            self.spawn("inspect", async move { tokio::task::spawn_blocking(move || features::inspect_rules(&ctx)).await.map_err(|e| e.to_string())?.map(Done::Inspect) });
        }
    }

    // ---------------------------------------------------------------- rule packs

    pub(crate) fn packs_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let updates = features::pack_updates(&self.ctx);
        let catalog = self.ctx.pack_catalog.lock().unwrap().clone();
        let builtin = crate::packs::builtin();
        let mut act: Option<PackAct> = None;
        kit::page(ui, 20.0, |ui| {
            let mut import_file = false;
            let mut open_new = false;
            kit::header(ui, "Rule packs", "Install ready-made sets of rules, share your own, and keep them up to date.", |ui| {
                if ui.button(super::i18n::tr("Import file")).icon(IconName::FolderOpen).outline().clicked() {
                    import_file = true;
                }
                if ui.button(super::i18n::tr("Pack my rules")).icon(IconName::Package).outline().disabled(snap.rules.is_empty()).clicked() {
                    open_new = true;
                }
            });
            if import_file {
                ui.show_file_dialog("pack-file", cpui::FileDialog::open_file().title(super::i18n::tr("Choose a rule pack")).filter(super::i18n::tr("LoneShield rule pack"), &["json", "loneshieldpack"]));
            }
            if let Some(path) = ui.file_dialog_result("pack-file").and_then(|p| p.first()).cloned() {
                match std::fs::metadata(&path).map(|m| m.len()) {
                    Ok(n) if n > 2 * 1024 * 1024 => self.toast_err("The file is larger than 2 MB"),
                    _ => match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| crate::packs::parse(&t)) {
                        Ok(p) => act = Some(PackAct::Preview(p, None)),
                        Err(e) => self.toast_err(e),
                    },
                }
            }
            if open_new {
                self.adv.pack_rules.clear();
                self.adv.pack_name.clear();
                self.adv.pack_desc.clear();
                self.adv.pack_cat = "Custom".into();
                ui.open_dialog("pack-new");
            }

            panel(ui).children(|ui| {
                card_title(ui, "Installed", Some(&format!("{} packs", snap.packs.len())));
                if snap.packs.is_empty() {
                    hint(ui, "No packs installed. Pick one below.");
                }
                let vias = via_options(snap);
                for p in &snap.packs {
                    ui.key(&p.id, |ui| {
                        inset(ui).children(|ui| {
                            ui.row().w_fill().gap(10).items_center().children(|ui| {
                                ui.column().w_fill().gap(2).children(|ui| {
                                    ui.row().gap(8).items_center().children(|ui| {
                                        ui.text(&p.name).font_bold();
                                        tag_neutral(ui, &p.category);
                                        tag_neutral(ui, &format!("v{}", p.version));
                                        if let Some((_, _, v)) = updates.iter().find(|u| u.0 == p.id) {
                                            tag(ui, &format!("Update v{v}"), GREEN);
                                        }
                                    });
                                    hint(ui, format_args!("{} rules · {}", p.rules.len(), if p.description.is_empty() { "no description" } else { &p.description }));
                                });
                                let mut via = p.via.clone();
                                ui.column().w(200).children(|ui| {
                                    if ui.select(&mut via, &vias).w_fill().tooltip(super::i18n::tr("Server for this pack's Proxy rules")).changed() {
                                        act = Some(PackAct::Via(p.id.clone(), via.clone()));
                                    }
                                });
                                let mut on = p.enabled;
                                if ui.switch(&mut on, super::i18n::tr("")).aria_label(super::i18n::tr("Enabled")).changed() {
                                    act = Some(PackAct::Enable(p.id.clone(), on));
                                }
                                let more = ui.button(super::i18n::tr("More")).icon_end(IconName::ChevronDown).small().ghost().response();
                                ui.dropdown_menu(&more).children(|ui| {
                                    if ui.menu_item("Rules").icon(IconName::List).clicked() {
                                        act = Some(PackAct::Details(p.id.clone()));
                                    }
                                    if let Some((_, src, _)) = updates.iter().find(|u| u.0 == p.id) {
                                        if ui.menu_item("Review update").icon(IconName::Download).clicked() {
                                            act = Some(PackAct::Update(p.id.clone(), src.clone()));
                                        }
                                    }
                                    if p.previous.is_some() && ui.menu_item(format!("Back to v{}", p.previous.as_ref().map(|x| x.version.clone()).unwrap_or_default())).icon(IconName::Rollback).clicked() {
                                        act = Some(PackAct::Rollback(p.id.clone()));
                                    }
                                    if ui.menu_item("Export").icon(IconName::Share).clicked() {
                                        act = Some(PackAct::Export(p.id.clone()));
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item("Remove").icon(IconName::Trash).danger().clicked() {
                                        act = Some(PackAct::Remove(p.id.clone()));
                                    }
                                });
                            });
                            if self.adv.pack_details.as_deref() == Some(p.id.as_str()) {
                                for r in p.rules.iter().take(200) {
                                    ui.row().w_fill().gap(8).children(|ui| {
                                        route_tag(ui, if r.action == crate::model::RouteAction::Direct { "DIRECT" } else { "PROXY" });
                                        ui.text(&r.value).mono().text_sm();
                                        if let Some(pr) = &r.program {
                                            hint(ui, format_args!("in {pr}"));
                                        }
                                    });
                                }
                            }
                        });
                    });
                }
                if snap.running() && !snap.packs.is_empty() {
                    hint(ui, "Changes to packs apply on the next connect.");
                }
            });

            panel(ui).children(|ui| {
                card_title(ui, "Available", Some("Examples that ship with LoneShield, and your sources"));
                ui.grid(260).w_fill().gap(12).children(|ui| {
                    for b in &builtin {
                        let installed = snap.packs.iter().any(|p| p.id == b.id);
                        inset(ui).gap(6).children(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(&b.name).font_semibold();
                                tag_neutral(ui, &b.category);
                            });
                            hint(ui, &b.description);
                            if ui.button(super::i18n::tr(if installed { "Installed" } else { "Review and install" })).small().outline().disabled(installed).clicked() {
                                act = Some(PackAct::Preview(b.clone(), Some("builtin".into())));
                            }
                        });
                    }
                    for (src, list) in &catalog {
                        for e in list {
                            let installed = snap.packs.iter().any(|p| p.id == e.id);
                            inset(ui).gap(6).children(|ui| {
                                ui.row().gap(8).items_center().children(|ui| {
                                    ui.text(&e.name).font_semibold();
                                    tag_neutral(ui, &e.category);
                                });
                                hint(ui, format_args!("v{} · {}", e.version, e.description));
                                if ui.button(super::i18n::tr(if installed { "Installed" } else { "Download and review" })).small().outline().disabled(installed).loading(self.busy.contains(&format!("pack:{}", e.id))).clicked() {
                                    act = Some(PackAct::Fetch(src.clone(), e.clone()));
                                }
                            });
                        }
                    }
                });
            });

            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(super::i18n::tr("Sources")).text_size(16).font_bold();
                    if ui.button(super::i18n::tr("Refresh")).icon(IconName::Refresh).small().outline().loading(self.is_busy("sources")).disabled(snap.sources.is_empty()).clicked() {
                        act = Some(PackAct::Refresh);
                    }
                });
                hint(ui, "Only sources you add are used. A source is an HTTPS index file that lists packs with their SHA-256; a pack that does not match is refused.");
                for s in &snap.sources {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        dot(ui, if s.last_error.is_some() { RED } else if s.last_refreshed.is_some() { GREEN } else { TEXT_FAINT }, 7.0);
                        ui.text(&s.name).font_semibold();
                        ui.text(&s.url).mono().text_sm().text_color(TEXT_MUTED).w_fill().truncate();
                        if let Some(e) = &s.last_error {
                            ui.text(e).text_sm().text_color(RED);
                        }
                        if ui.button(super::i18n::tr("Remove")).small().ghost().clicked() {
                            act = Some(PackAct::RemoveSource(s.id.clone()));
                        }
                    });
                }
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text_input(&mut self.adv.source_name).placeholder(super::i18n::tr("Name")).w(160);
                    ui.text_input(&mut self.adv.source_url).placeholder(super::i18n::tr("https://example.com/loneshield-packs.json")).w_fill();
                    if ui.button(super::i18n::tr("Add source")).small().disabled(self.adv.source_url.trim().is_empty()).clicked() {
                        act = Some(PackAct::AddSource);
                    }
                });
            });
            self.pack_dialogs(ui, snap);
        });
        if self.adv.open_pack_preview {
            self.adv.open_pack_preview = false;
            ui.open_dialog("pack-preview");
        }
        match act {
            None => {}
            Some(PackAct::Preview(p, src)) => {
                let pv = crate::packs::preview(&self.ctx.data.lock().unwrap(), &p);
                self.adv.pack_preview = Some((p, pv, src));
                ui.open_dialog("pack-preview");
            }
            Some(PackAct::Update(id, src)) => {
                if src == "builtin" {
                    if let Some(p) = crate::packs::builtin().into_iter().find(|b| b.id == id) {
                        let pv = crate::packs::preview(&self.ctx.data.lock().unwrap(), &p);
                        self.adv.pack_preview = Some((p, pv, Some(src)));
                        ui.open_dialog("pack-preview");
                    }
                } else if let Some(e) = catalog.get(&src).and_then(|l| l.iter().find(|e| e.id == id)).cloned() {
                    self.fetch_pack(src, e);
                }
            }
            Some(PackAct::Fetch(src, e)) => self.fetch_pack(src, e),
            Some(PackAct::Enable(id, on)) => self.report(features::set_pack(&self.ctx, &id, Some(on), None)),
            Some(PackAct::Via(id, via)) => self.report(features::set_pack(&self.ctx, &id, None, Some(via))),
            Some(PackAct::Details(id)) => self.adv.pack_details = if self.adv.pack_details.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            Some(PackAct::Rollback(id)) => match features::rollback_pack(&self.ctx, &id) {
                Ok(v) => self.toast_ok(format!("Back to version {v}")),
                Err(e) => self.toast_err(e),
            },
            Some(PackAct::Export(id)) => {
                if let Some(p) = snap.packs.iter().find(|p| p.id == id) {
                    match crate::packs::export(p) {
                        Ok(text) => {
                            ui.copy_text(text);
                            self.toast_ok("Pack copied to the clipboard; save it as a .json file to share it");
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            }
            Some(PackAct::Remove(id)) => self.report(features::remove_pack(&self.ctx, &id)),
            Some(PackAct::Refresh) => {
                let ctx = self.ctx.clone();
                self.spawn("sources", async move { features::refresh_sources(&ctx).await.map(|n| Done::Toast(format!("{n} packs listed by your sources"))) });
            }
            Some(PackAct::AddSource) => {
                match features::add_source(&self.ctx, &self.adv.source_name, &self.adv.source_url) {
                    Ok(()) => {
                        self.adv.source_name.clear();
                        self.adv.source_url.clear();
                        let ctx = self.ctx.clone();
                        self.spawn("sources", async move { features::refresh_sources(&ctx).await.map(|n| Done::Toast(format!("{n} packs listed by your sources"))) });
                    }
                    Err(e) => self.toast_err(e),
                }
            }
            Some(PackAct::RemoveSource(id)) => self.report(features::remove_source(&self.ctx, &id)),
        }
    }

    fn report(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.toast_err(e);
        }
    }

    fn fetch_pack(&mut self, src: String, e: crate::packs::IndexEntry) {
        let ctx = self.ctx.clone();
        self.spawn(&format!("pack:{}", e.id), async move { crate::packs::fetch_pack(&ctx.http, &e).await.map(|p| Done::PackLoaded(p, Some(src))) });
    }

    fn pack_dialogs(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let mut install = false;
        if let Some((p, pv, _)) = &self.adv.pack_preview {
            ui.dialog("pack-preview").title(format_args!("{} v{}", p.name, p.version)).children(|ui| {
                hint(ui, if p.description.is_empty() { "No description" } else { &p.description });
                if let Some(v) = &pv.installed_version {
                    ui.text(format_args!("Update from v{v}")).font_semibold();
                }
                let section = |ui: &mut Ui<'_>, title: &str, items: &[String], color| {
                    if items.is_empty() {
                        return;
                    }
                    ui.collapsible(format_args!("{title} ({})", items.len())).default_open(items.len() <= 6).children(|ui| {
                        for i in items.iter().take(100) {
                            ui.text(i).text_sm().text_color(color);
                        }
                    });
                };
                section(ui, "Added", &pv.added, kit::TEXT);
                section(ui, "Removed", &pv.removed, TEXT_MUTED);
                section(ui, "Changed", &pv.changed, AMBER);
                section(ui, "Already present", &pv.duplicates, TEXT_MUTED);
                section(ui, "Conflicts", &pv.conflicts, AMBER);
                if !pv.missing_dependencies.is_empty() {
                    ui.alert(format_args!("It expects these packs, which are not installed: {}", pv.missing_dependencies.join(", "))).warning();
                }
                hint(ui, "Your own rules are never changed: they come first and win any conflict.");
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(super::i18n::tr(if pv.installed_version.is_some() { "Update" } else { "Install" })).primary().clicked() {
                        install = true;
                    }
                });
            });
        }
        if install {
            if let Some((p, _, src)) = self.adv.pack_preview.take() {
                let name = p.name.clone();
                match features::install_pack(&self.ctx, p, src) {
                    Ok(()) => self.toast_ok(format!("{name} installed{}", if snap.running() { "; applies on the next connect" } else { "" })),
                    Err(e) => self.toast_err(e),
                }
                ui.close_dialog("pack-preview");
            }
        }

        let mut create = false;
        ui.dialog("pack-new").title(super::i18n::tr("Make a pack from your rules")).children(|ui| {
            ui.row().w_fill().gap(12).children(|ui| {
                field_w(ui, None, "Name", |ui| {
                    ui.text_input(&mut self.adv.pack_name).w_fill();
                });
                field_w(ui, Some(180.0), "Category", |ui| {
                    let cats: Vec<(String, String)> = crate::packs::CATEGORIES.iter().map(|c| (c.to_string(), super::i18n::tr_dynamic(c))).collect();
                    ui.select(&mut self.adv.pack_cat, &cats).w_fill();
                });
            });
            ui.field(super::i18n::tr("Description")).children(|ui| {
                ui.text_input(&mut self.adv.pack_desc).w_fill();
            });
            ui.text(super::i18n::tr("Rules")).font_semibold();
            ui.column().w_fill().max_h(260).children(|ui| {
                ui.scroll().w_fill().h(240).children(|ui| {
                    for r in &snap.rules {
                        let mut on = self.adv.pack_rules.contains(&r.id);
                        let route = super::i18n::tr(if r.action == crate::model::RouteAction::Direct { "Direct" } else { "Proxy" });
                        let scope = r.program.as_ref().map(|p| if super::i18n::is_persian() { format!(" در {p}") } else { format!(" in {p}") }).unwrap_or_default();
                        let label = if super::i18n::is_persian() { format!("{} ← {route}{scope}", r.value) } else { format!("{} → {route}{scope}", r.value) };
                        if ui.checkbox(&mut on, label).changed() {
                            if on {
                                self.adv.pack_rules.insert(r.id.clone());
                            } else {
                                self.adv.pack_rules.remove(&r.id);
                            }
                        }
                    }
                });
            });
            ui.checkbox(&mut self.adv.pack_move, super::i18n::tr("Move them into the pack (instead of keeping copies in your rules)"));
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button(super::i18n::tr("Create")).primary().disabled(self.adv.pack_rules.is_empty() || self.adv.pack_name.trim().is_empty()).clicked() {
                    create = true;
                }
            });
        });
        if create {
            let ids: Vec<String> = self.adv.pack_rules.iter().cloned().collect();
            let r = {
                let mut d = self.ctx.data.lock().unwrap();
                crate::packs::from_user_rules(&mut d, &ids, &self.adv.pack_name, &self.adv.pack_desc, &self.adv.pack_cat, self.adv.pack_move)
            };
            match r.and_then(|_| self.ctx.save()) {
                Ok(()) => {
                    ui.close_dialog("pack-new");
                    self.toast_ok("Pack created; export it from its menu to share it");
                }
                Err(e) => self.toast_err(e),
            }
        }
    }

    // ---------------------------------------------------------------- analytics

    pub(crate) fn analytics_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let now = crate::model::now_ms();
        let days = match self.adv.range {
            0 => 0,
            1 => 1,
            2 => 7,
            3 => 30,
            _ => self.adv.custom_days.clamp(1, 365),
        };
        let from = if self.adv.range == 0 { now - 3_600_000 } else { now - days as u64 * 86_400_000 };
        let totals = self.ctx.analytics.totals(from);
        let series = self.ctx.analytics.series(from, self.adv.app.as_deref());
        let enabled = snap.settings.analytics.enabled;
        let mut reset: Option<String> = None;
        let mut clear = false;
        kit::page(ui, 18.0, |ui| {
            kit::header(ui, "App traffic", "How much each program sends and receives through LoneShield, live and over time. Kept on this computer only.", |_| {});
            if !enabled {
                ui.alert(super::i18n::tr("Collection is off. Turn it on below to record traffic per program.")).warning();
            }
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.segmented(&mut self.adv.range).children(|g| {
                    g.item(0, super::i18n::tr("Last hour"));
                    g.item(1, super::i18n::tr("24 hours"));
                    g.item(2, super::i18n::tr("7 days"));
                    g.item(3, super::i18n::tr("30 days"));
                    g.item(4, super::i18n::tr("Custom"));
                });
                if self.adv.range == 4 {
                    if self.adv.custom_days == 0 {
                        self.adv.custom_days = 14;
                    }
                    ui.number_input(&mut self.adv.custom_days, 1..=365).w(90);
                    hint(ui, "days");
                }
            });
            let sum = totals.iter().fold(crate::analytics::Counters::default(), |mut a, t| {
                a.up_direct += t.c.up_direct;
                a.down_direct += t.c.down_direct;
                a.up_proxy += t.c.up_proxy;
                a.down_proxy += t.c.down_proxy;
                a
            });
            let live_down: u64 = snap.tunnel.apps.iter().map(|a| a.down_speed).sum();
            let live_up: u64 = snap.tunnel.apps.iter().map(|a| a.up_speed).sum();
            let active = snap.tunnel.apps.iter().filter(|a| a.direct + a.proxy > 0).count();
            ui.grid(170).w_fill().gap(14).children(|ui| {
                kit::stat(ui, IconName::Download, PROXY, "Downloaded", &format_bytes(sum.down()), "", false);
                kit::stat(ui, IconName::Upload, GREEN, "Uploaded", &format_bytes(sum.up()), "", false);
                let (v, u) = super::pages::rate_parts(live_down);
                kit::stat(ui, IconName::Zap, DIRECT, &format!("Now · ↑ {}/s", format_bytes(live_up)), &format!("↓ {v}"), &u, false);
                kit::stat(ui, IconName::Monitor, kit::MIXED, "Active programs", &active.to_string(), "", false);
            });
            panel(ui).children(|ui| {
                card_title(ui, &match &self.adv.app {
                    Some(a) => format!("Traffic of {a}"),
                    None => "Traffic".into(),
                }, Some("Download (orange) and upload (green) per interval"));
                let max = series.iter().map(|(_, c)| c.total()).max().unwrap_or(0).max(1) as f32;
                if series.iter().all(|(_, c)| c.total() == 0) {
                    hint(ui, "No traffic recorded in this period.");
                } else {
                    let chart = ui.canvas(Sizing::FILL, 120).paint(|p| {
                        let (w, h) = p.size();
                        let slot = w / series.len().max(1) as f32;
                        let bar = (slot * 0.7).max(1.0);
                        for (i, (_, c)) in series.iter().enumerate() {
                            let x = i as f32 * slot + (slot - bar) / 2.0;
                            let dh = c.down() as f32 / max * h;
                            let uh = c.up() as f32 / max * h;
                            if dh > 0.0 {
                                p.rect(Rect::new(x, h - dh, bar, dh), PROXY);
                            }
                            if uh > 0.0 {
                                p.rect(Rect::new(x, h - dh - uh, bar, uh), GREEN);
                            }
                        }
                    });
                    if let Some((x, _)) = ui.pointer().filter(|_| chart.hovered()) {
                        let r = chart.rect();
                        let i = (((x - r.x) / r.w) * series.len() as f32).floor().clamp(0.0, series.len() as f32 - 1.0) as usize;
                        let (t, c) = &series[i];
                        ui.tooltip(&chart, format_args!("{} · ↓ {} ↑ {} · direct {} · proxy {}", format_time(Some(*t)), format_bytes(c.down()), format_bytes(c.up()), format_bytes(c.down_direct + c.up_direct), format_bytes(c.down_proxy + c.up_proxy)));
                    }
                }
                let direct = sum.down_direct + sum.up_direct;
                let total = sum.total().max(1);
                hint(ui, format_args!("Direct {} ({:.0}%) · Proxy {} ({:.0}%)", format_bytes(direct), direct as f64 * 100.0 / total as f64, format_bytes(total - direct), (total - direct) as f64 * 100.0 / total as f64));
            });

            panel(ui).children(|ui| {
                card_title(ui, "Programs", Some(&format!("{} with traffic", totals.len())));
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text_input(&mut self.adv.app_search).placeholder(super::i18n::tr("Search programs")).w(220);
                    ui.segmented(&mut self.adv.route_filter).children(|g| {
                        g.item(None, super::i18n::tr("All routes"));
                        g.item(Some("DIRECT"), super::i18n::tr("Mostly direct"));
                        g.item(Some("PROXY"), super::i18n::tr("Mostly proxy"));
                    });
                    ui.checkbox(&mut self.adv.active_only, super::i18n::tr("Active now"));
                });
                ui.row().gap(8).items_center().children(|ui| {
                    hint(ui, "Sort by");
                    ui.segmented(&mut self.adv.sort).children(|g| {
                        g.item(0, super::i18n::tr("Total"));
                        g.item(1, super::i18n::tr("Download"));
                        g.item(2, super::i18n::tr("Upload"));
                    });
                });
                let q = self.adv.app_search.to_lowercase();
                let mut rows: Vec<&crate::analytics::AppTotal> = totals
                    .iter()
                    .filter(|t| q.is_empty() || t.app.to_lowercase().contains(&q))
                    .filter(|t| match self.adv.route_filter {
                        Some("DIRECT") => t.c.down_direct + t.c.up_direct >= t.c.down_proxy + t.c.up_proxy,
                        Some(_) => t.c.down_proxy + t.c.up_proxy > t.c.down_direct + t.c.up_direct,
                        None => true,
                    })
                    .filter(|t| !self.adv.active_only || snap.tunnel.apps.iter().any(|a| a.name == t.app && a.direct + a.proxy > 0))
                    .collect();
                match self.adv.sort {
                    1 => rows.sort_by(|a, b| b.c.down().cmp(&a.c.down())),
                    2 => rows.sort_by(|a, b| b.c.up().cmp(&a.c.up())),
                    _ => {}
                }
                if rows.is_empty() {
                    hint(ui, "No program matches.");
                    return;
                }
                let columns = [TableColumn::new(super::i18n::tr("Program")).w_fill(), TableColumn::new(super::i18n::tr("Download")).w(78), TableColumn::new(super::i18n::tr("Upload")).w(72), TableColumn::new(super::i18n::tr("Now")).w(124), TableColumn::new(super::i18n::tr("Route")).w(70), TableColumn::new(super::i18n::tr("Server")).w(100), TableColumn::new(super::i18n::tr("")).w(70)];
                let height = kit::table_height(ui, rows.len().min(40));
                let selected = self.adv.app.clone();
                let mut pick = None;
                ui.table(&columns, rows.len().min(40)).h(height).show(|row, i| {
                    let t = rows[i];
                    let live = snap.tunnel.apps.iter().find(|a| a.name == t.app);
                    row.text(&t.app).font_semibold();
                    row.text(format_bytes(t.c.down())).mono().text_sm();
                    row.text(format_bytes(t.c.up())).mono().text_sm();
                    row.text(live.map(|a| format!("↓{} ↑{}", format_bytes(a.down_speed), format_bytes(a.up_speed))).unwrap_or_else(|| "idle".into())).mono().text_sm().text_color(TEXT_MUTED);
                    row.cell(|ui| match live {
                        Some(a) => route_tag(ui, &a.route),
                        None => route_tag(ui, if t.c.down_direct + t.c.up_direct >= t.c.down_proxy + t.c.up_proxy { "DIRECT" } else { "PROXY" }),
                    });
                    let server = live.and_then(|a| a.outbound.clone()).and_then(|tag| self.ctx.tunnel.trace.lock().unwrap().as_ref().map(|tr| crate::route_eval::outbound_label(&tag, tr, &|id| snap.server_name(id), &|g| self.ctx.groups.active_of(g))));
                    row.text(server.unwrap_or_else(|| "—".into())).text_sm().truncate();
                    row.cell(|ui| {
                        let b = ui.button(super::i18n::tr(if selected.as_deref() == Some(t.app.as_str()) { "Hide" } else { "Details" })).small();
                        if b.ghost().clicked() {
                            pick = Some(t.app.clone());
                        }
                    });
                });
                if let Some(a) = pick {
                    self.adv.app = if self.adv.app.as_ref() == Some(&a) { None } else { Some(a) };
                }
                if let Some(app) = self.adv.app.clone() {
                    if let Some(t) = totals.iter().find(|t| t.app == app) {
                        inset(ui).children(|ui| {
                            ui.row().w_fill().justify_between().items_center().children(|ui| {
                                ui.text(&app).font_bold();
                                if ui.button(super::i18n::tr("Reset its statistics")).small().ghost().clicked() {
                                    reset = Some(app.clone());
                                }
                            });
                            let secs = t.c.active_secs.max(1) as u64;
                            hint(ui, format_args!(
                                "↓ {} · ↑ {} · average while active ↓ {}/s ↑ {}/s · peak ↓ {}/s ↑ {}/s · direct {} · proxy {}",
                                format_bytes(t.c.down()),
                                format_bytes(t.c.up()),
                                format_bytes(t.c.down() / secs),
                                format_bytes(t.c.up() / secs),
                                format_bytes(t.c.peak_down),
                                format_bytes(t.c.peak_up),
                                format_bytes(t.c.down_direct + t.c.up_direct),
                                format_bytes(t.c.down_proxy + t.c.up_proxy)
                            ));
                            let daily = self.ctx.analytics.series(now - 30 * 86_400_000, Some(&app));
                            let used: Vec<String> = daily.iter().rev().filter(|(_, c)| c.total() > 0).take(7).map(|(d, c)| format!("{} {}", chrono::DateTime::from_timestamp_millis(*d as i64).map(|x| x.with_timezone(&chrono::Local).format("%a %d").to_string()).unwrap_or_default(), format_bytes(c.total()))).collect();
                            hint(ui, format_args!("Daily: {}", if used.is_empty() { "no history yet".into() } else { used.join(" · ") }));
                        });
                    }
                }
            });

            self.limits_card(ui, snap);

            panel(ui).children(|ui| {
                card_title(ui, "Alerts and privacy", None);
                let mut a = snap.settings.analytics.clone();
                let before = a.clone();
                ui.switch(&mut a.enabled, super::i18n::tr("Record traffic per program"));
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, "Keep daily history (days)", |ui| {
                        ui.number_input(&mut a.retention_days, 1..=365).w_fill();
                    });
                    field_w(ui, None, "Alert: a program uses more than (MB/day, 0 = off)", |ui| {
                        ui.number_input(&mut a.app_daily_mb, 0..=1_000_000).w_fill();
                    });
                    field_w(ui, None, "Alert: all traffic above (MB/day, 0 = off)", |ui| {
                        ui.number_input(&mut a.total_daily_mb, 0..=10_000_000).w_fill();
                    });
                });
                ui.switch(&mut a.spike_alerts, super::i18n::tr("Alert when a program suddenly uses far more bandwidth than usual"));
                if a != before {
                    self.update_settings(|s| s.analytics = a.clone());
                }
                hint(ui, "Only program names and byte counts are stored, never sites. Nothing is uploaded. Hourly detail is kept for 7 days.");
                if ui.button(super::i18n::tr("Clear all statistics")).small().danger().clicked() {
                    clear = true;
                }
            });
        });
        if let Some(app) = reset {
            self.ctx.analytics.reset_app(&app);
            self.toast_ok(format!("Statistics of {app} reset"));
        }
        if clear {
            self.ctx.analytics.clear();
            self.toast_ok("All traffic statistics cleared");
        }
        if snap.tunnel.state == "connected" {
            ui.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    fn limits_card(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let state = self.ctx.limits_state.lock().unwrap().clone();
        let mut changed: Option<Vec<crate::model::BandwidthLimit>> = None;
        panel(ui).children(|ui| {
            card_title(ui, "Upload limits", Some("Optional"));
            hint(ui, "Windows can limit how fast a program sends (upload) through a QoS policy. There is no download limit: Windows cannot throttle what a program receives. A limit counts as active only when Windows reports the policy.");
            let mut list = snap.settings.bandwidth_limits.clone();
            let mut remove = None;
            for (i, l) in list.iter_mut().enumerate() {
                let enforced = state.as_ref().and_then(|s| s.as_ref().ok()).and_then(|v| v.iter().find(|(p, _)| p == &l.program).map(|(_, k)| *k));
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text(&l.program).mono().w_fill();
                    ui.text(format_args!("{} kbit/s up", l.upload_kbps)).mono().text_sm();
                    match (l.enabled, enforced) {
                        (true, Some(k)) => tag(ui, &format!("Enforced by Windows ({k} kbit/s)"), GREEN),
                        (true, None) => tag(ui, "Not enforced", AMBER),
                        (false, _) => tag(ui, "Off", TEXT_MUTED),
                    }
                    let measured = snap.tunnel.apps.iter().find(|a| a.name == l.program).map(|a| a.up_speed * 8 / 1000);
                    if let Some(m) = measured {
                        hint(ui, format_args!("measured now {m} kbit/s"));
                    }
                    let mut on = l.enabled;
                    if ui.switch(&mut on, super::i18n::tr("")).aria_label(super::i18n::tr("Enabled")).changed() {
                        l.enabled = on;
                        changed = Some(Vec::new());
                    }
                    if ui.button(super::i18n::tr("Remove")).icon(IconName::Close).icon_only().small().ghost().tooltip(super::i18n::tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                list.remove(i);
                changed = Some(Vec::new());
            }
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.adv.limit_program).placeholder(super::i18n::tr("program.exe")).w_fill();
                if self.adv.limit_kbps == 0 {
                    self.adv.limit_kbps = 1000;
                }
                ui.number_input(&mut self.adv.limit_kbps, 64..=10_000_000).w(140);
                hint(ui, "kbit/s");
                if ui.button(super::i18n::tr("Add limit")).small().disabled(self.adv.limit_program.trim().is_empty()).clicked() {
                    match crate::model::program_name(&self.adv.limit_program) {
                        Ok(p) => {
                            list.retain(|l| l.program != p);
                            list.push(crate::model::BandwidthLimit { program: p, upload_kbps: self.adv.limit_kbps, enabled: true });
                            self.adv.limit_program.clear();
                            changed = Some(Vec::new());
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            });
            if let Some(Err(e)) = &state {
                ui.alert(e).danger().title(super::i18n::tr("Windows refused the limits"));
            }
            if !snap.elevated {
                hint(ui, "Limits need administrator rights.");
            }
            if changed.is_some() {
                changed = Some(list);
            }
        });
        if let Some(list) = changed {
            if self.update_settings(|s| s.bandwidth_limits = list.clone()) {
                let ctx = self.ctx.clone();
                self.spawn("limits", async move {
                    features::apply_limits(&ctx).await.map(|v| Done::Toast(format!("Windows now enforces {} upload limit(s)", v.len())))
                });
            }
        }
    }

    // ---------------------------------------------------------------- backup & restore

    pub(crate) fn backup_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        if self.adv.cats.is_empty() {
            self.adv.cats = Category::ALL.to_vec();
        }
        let files = features::list_backups(&self.ctx);
        let folder = features::backup_folder(&self.ctx);
        let mut create = false;
        let mut open_file: Option<std::path::PathBuf> = None;
        let mut delete: Option<std::path::PathBuf> = None;
        kit::page(ui, 18.0, |ui| {
            let mut choose = false;
            kit::header(ui, "Backup & restore", "Encrypted backups of your LoneShield setup, to restore here or on another computer.", |ui| {
                if ui.button(super::i18n::tr("Restore from file")).icon(IconName::FolderOpen).outline().clicked() {
                    choose = true;
                }
            });
            if choose {
                ui.show_file_dialog("backup-open", cpui::FileDialog::open_file().title(super::i18n::tr("Choose a LoneShield backup")).filter(super::i18n::tr("LoneShield backup"), &[crate::backup::EXTENSION]));
            }
            if let Some(p) = ui.file_dialog_result("backup-open").and_then(|p| p.first()).cloned() {
                open_file = Some(p);
            }
            self.restore_flow(ui, snap);

            panel(ui).children(|ui| {
                card_title(ui, "New backup", None);
                ui.grid(260).w_fill().gap(6).children(|ui| {
                    for c in Category::ALL {
                        let mut on = self.adv.cats.contains(&c);
                        if ui.checkbox(&mut on, c.label()).changed() {
                            if on {
                                self.adv.cats.push(c);
                            } else {
                                self.adv.cats.retain(|x| *x != c);
                            }
                        }
                    }
                });
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, "Password", |ui| {
                        ui.text_input(&mut self.adv.pw).password().w_fill();
                    });
                    field_w(ui, None, "Repeat password", |ui| {
                        ui.text_input(&mut self.adv.pw2).password().w_fill();
                    });
                });
                hint(ui, "Encrypted with XChaCha20-Poly1305; the key comes from your password through Argon2id. LoneShield does not keep the password: without it the backup cannot be opened.");
                let mismatch = !self.adv.pw2.is_empty() && self.adv.pw != self.adv.pw2;
                if mismatch {
                    ui.text(super::i18n::tr("The passwords differ")).text_sm().text_color(RED);
                }
                if ui.button(super::i18n::tr("Create backup…")).icon(IconName::Save).primary().loading(self.is_busy("backup")).disabled(self.adv.cats.is_empty() || self.adv.pw.chars().count() < 8 || mismatch || self.adv.pw2.is_empty()).clicked() {
                    create = true;
                }
            });

            panel(ui).children(|ui| {
                card_title(ui, "Backups in your folder", Some(&folder.display().to_string()));
                if files.is_empty() {
                    hint(ui, "No backups here yet.");
                }
                for f in files.iter().take(30) {
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        icon_tile(ui, IconName::Archive, DIRECT, 26.0);
                        ui.column().w_fill().gap(1).children(|ui| {
                            ui.text(f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).text_sm().font_semibold().truncate();
                            match &f.header {
                                Ok(h) => hint(ui, format_args!("{} · LoneShield {} · {} · {} categories · encrypted", format_time(Some(h.created)), h.app_version, format_bytes(f.size), h.categories.len())),
                                Err(e) => drop(ui.text(e).text_sm().text_color(RED)),
                            }
                        });
                        if ui.button(super::i18n::tr("Restore")).small().outline().disabled(f.header.is_err()).clicked() {
                            open_file = Some(f.path.clone());
                        }
                        if ui.button(super::i18n::tr("Delete")).icon(IconName::Trash).icon_only().small().ghost().tooltip(super::i18n::tr("Delete")).clicked() {
                            delete = Some(f.path.clone());
                        }
                    });
                }
            });

            panel(ui).children(|ui| {
                card_title(ui, "Automatic backups", None);
                let mut b = snap.settings.backup.clone();
                let before = b.clone();
                ui.switch(&mut b.auto, super::i18n::tr("Back up automatically"));
                ui.row().w_fill().gap(12).children(|ui| {
                    field_w(ui, None, "Every (days)", |ui| {
                        ui.number_input(&mut b.every_days, 1..=90).w_fill();
                    });
                    field_w(ui, None, "Keep the newest", |ui| {
                        ui.number_input(&mut b.keep, 1..=100).w_fill();
                    });
                });
                ui.field(super::i18n::tr("Folder (empty: Documents\\LoneShield Backups)")).children(|ui| {
                    ui.text_input(&mut b.folder).w_fill();
                });
                ui.switch(&mut b.before_changes, super::i18n::tr("Also back up before a restore, a rule pack update or deleting a profile"));
                if b != before {
                    self.update_settings(|s| {
                        let (key, salt, last) = (s.backup.key.clone(), s.backup.salt.clone(), s.backup.last_auto);
                        s.backup = b.clone();
                        s.backup.key = key;
                        s.backup.salt = salt;
                        s.backup.last_auto = last;
                    });
                }
                ui.row().w_fill().gap(8).items_end().children(|ui| {
                    field_w(ui, None, if b.key.is_some() { "Change the password of automatic backups" } else { "Password for automatic backups" }, |ui| {
                        ui.text_input(&mut self.adv.auto_pw).password().w_fill();
                    });
                    if ui.button(super::i18n::tr("Set")).loading(self.is_busy("autopw")).disabled(self.adv.auto_pw.chars().count() < 8).clicked() {
                        let pw = zeroize::Zeroizing::new(std::mem::take(&mut self.adv.auto_pw));
                        let ctx = self.ctx.clone();
                        self.spawn("autopw", async move {
                            tokio::task::spawn_blocking(move || features::set_auto_backup_password(&ctx, &pw)).await.map_err(|e| e.to_string())?.map(|_| Done::Toast("Password set for automatic backups".into()))
                        });
                    }
                });
                hint(ui, if b.key.is_some() {
                    "Ready. Only a key derived from the password is kept, protected by Windows for your account; restoring needs the password itself."
                } else {
                    "Automatic backups need a password first. Nothing is ever written unencrypted."
                });
                if let Some(t) = b.last_auto {
                    hint(ui, format_args!("Last automatic backup: {}", format_time(Some(t))));
                }
                divider(ui);
                if ui.button(super::i18n::tr("Undo the last restore")).small().ghost().tooltip(super::i18n::tr("Loads the copy of your setup LoneShield saved just before the last restore")).clicked() {
                    match features::undo_restore(&self.ctx) {
                        Ok(()) => self.toast_ok("Your setup from before the last restore is back"),
                        Err(e) => self.toast_err(e),
                    }
                }
            });
        });
        if create {
            let name = format!("LoneShield-{}.{}", chrono::Local::now().format("%Y%m%d-%H%M"), crate::backup::EXTENSION);
            let _ = std::fs::create_dir_all(&folder);
            ui.show_file_dialog("backup-save", cpui::FileDialog::save_file().title(super::i18n::tr("Save the backup")).directory(folder.clone()).file_name(name).filter(super::i18n::tr("LoneShield backup"), &[crate::backup::EXTENSION]));
            self.adv.pending_backup = Some((self.adv.cats.clone(), std::mem::take(&mut self.adv.pw)));
            self.adv.pw2.clear();
        }
        if let Some(path) = ui.file_dialog_result("backup-save").and_then(|p| p.first()).cloned() {
            if let Some((cats, pw)) = self.adv.pending_backup.take() {
                let pw = zeroize::Zeroizing::new(pw);
                let ctx = self.ctx.clone();
                self.spawn("backup", async move {
                    tokio::task::spawn_blocking(move || {
                        let bytes = {
                            let d = ctx.data.lock().unwrap();
                            crate::backup::create(&d, &cats, &pw, "manual")?
                        };
                        std::fs::write(&path, bytes).map_err(|e| format!("Cannot save the backup: {e}"))?;
                        Ok(Done::Toast(format!("Encrypted backup saved: {}", path.display())))
                    })
                    .await
                    .map_err(|e| e.to_string())?
                });
            }
        }
        if let Some(p) = open_file {
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| crate::backup::read_header(&b).map(|(h, _)| h)) {
                Ok(header) => {
                    self.adv.restore_pw.clear();
                    self.adv.restore = Restore::Password { path: p, header };
                }
                Err(e) => self.toast_err(e),
            }
        }
        if let Some(p) = delete {
            match std::fs::remove_file(&p) {
                Ok(()) => self.toast_ok("Backup deleted"),
                Err(e) => self.toast_err(e.to_string()),
            }
        }
    }

    fn restore_flow(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let mut cancel = false;
        let mut verify: Option<std::path::PathBuf> = None;
        let mut apply: Option<crate::backup::Plan> = None;
        match &mut self.adv.restore {
            Restore::None => {}
            Restore::Password { path, header } => {
                panel(ui).border(1, DIRECT.alpha(0.5)).children(|ui| {
                    card_title(ui, "Restore · 1. Unlock", Some(&path.display().to_string()));
                    hint(ui, format_args!("Made {} by LoneShield {} · contains: {}", format_time(Some(header.created)), header.app_version, header.categories.iter().map(|c| c.label()).collect::<Vec<_>>().join(", ")));
                    ui.row().w_fill().gap(8).items_end().children(|ui| {
                        field_w(ui, None, "Backup password", |ui| {
                            if ui.text_input(&mut self.adv.restore_pw).password().w_fill().submitted() {
                                verify = Some(path.clone());
                            }
                        });
                        if ui.button(super::i18n::tr("Verify and open")).primary().loading(self.busy.contains("unlock")).disabled(self.adv.restore_pw.is_empty()).clicked() {
                            verify = Some(path.clone());
                        }
                        if ui.button(super::i18n::tr("Cancel")).ghost().clicked() {
                            cancel = true;
                        }
                    });
                });
            }
            Restore::Preview { path, header, payload, cats, replace } => {
                let summary = crate::backup::summary(payload);
                let current = self.ctx.data.lock().unwrap().clone();
                let plan = crate::backup::plan(&current, payload, cats, if *replace { crate::backup::Mode::Replace } else { crate::backup::Mode::Merge });
                panel(ui).border(1, GREEN.alpha(0.5)).children(|ui| {
                    card_title(ui, "Restore · 2. Choose and review", Some(&path.display().to_string()));
                    ui.alert(format_args!("Integrity verified: made {} by LoneShield {}.", format_time(Some(header.created)), header.app_version)).success();
                    ui.text(super::i18n::tr("What to restore")).font_semibold();
                    ui.grid(300).w_fill().gap(6).children(|ui| {
                        for (c, n) in &summary {
                            let mut on = cats.contains(c);
                            if ui.checkbox(&mut on, format!("{} ({n})", super::i18n::tr_dynamic(c.label()))).changed() {
                                if on {
                                    cats.push(*c);
                                } else {
                                    cats.retain(|x| x != c);
                                }
                            }
                        }
                    });
                    ui.segmented(replace).children(|g| {
                        g.item(false, super::i18n::tr("Merge: keep what is here, add what is new"));
                        g.item(true, super::i18n::tr("Replace the chosen parts"));
                    });
                    let list = |ui: &mut Ui<'_>, title: &str, items: &[String], color| {
                        if !items.is_empty() {
                            ui.collapsible(format_args!("{title} ({})", items.len())).default_open(true).children(|ui| {
                                for i in items {
                                    ui.text(i).text_sm().text_color(color);
                                }
                            });
                        }
                    };
                    list(ui, "Changes", &plan.changes, kit::TEXT);
                    list(ui, "Already here", &plan.conflicts, AMBER);
                    list(ui, "Cannot be restored", &plan.skipped, RED);
                    list(ui, "Notes", &plan.notes, TEXT_MUTED);
                    if snap.running() {
                        ui.alert(super::i18n::tr("Disconnect before restoring.")).warning();
                    }
                    hint(ui, "Before anything changes, LoneShield keeps a protected copy of your current setup, so you can undo the restore.");
                    ui.row().gap(8).children(|ui| {
                        if ui.button(super::i18n::tr("Restore")).primary().disabled(cats.is_empty() || snap.running()).clicked() {
                            apply = Some(plan.clone());
                        }
                        if ui.button(super::i18n::tr("Cancel")).ghost().clicked() {
                            cancel = true;
                        }
                    });
                });
            }
        }
        if let Some(path) = verify {
            let pw = zeroize::Zeroizing::new(std::mem::take(&mut self.adv.restore_pw));
            self.spawn("unlock", async move {
                tokio::task::spawn_blocking(move || {
                    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                    let (h, v) = crate::backup::open(&bytes, &pw)?;
                    Ok(Done::BackupOpened(path, h, v))
                })
                .await
                .map_err(|e| e.to_string())?
            });
        }
        if let Some(plan) = apply {
            match features::apply_restore(&self.ctx, plan) {
                Ok(()) => {
                    // The decrypted payload is dropped now.
                    self.adv.restore = Restore::None;
                    self.slow = None;
                    self.toast_ok("Restored. Your previous setup was kept and can be brought back with \"Undo the last restore\".");
                    if let Some(h) = &self.hotkeys {
                        h.reload(self.ctx.data.lock().unwrap().settings.hotkeys.clone());
                    }
                    let ctx = self.ctx.clone();
                    self.spawn("limits", async move { features::apply_limits(&ctx).await.map(|_| Done::Silent) });
                }
                Err(e) => self.toast_err(e),
            }
        }
        if cancel {
            self.adv.restore = Restore::None;
        }
    }
}

enum PackAct {
    Preview(RulePack, Option<String>),
    Update(String, String),
    Fetch(String, crate::packs::IndexEntry),
    Enable(String, bool),
    Via(String, Option<Via>),
    Details(String),
    Rollback(String),
    Export(String),
    Remove(String),
    Refresh,
    AddSource,
    RemoveSource(String),
}
