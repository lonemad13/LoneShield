//! LoneShield Doctor (problems, repairs, history) and Network Diagnostics (tests and reports).

use super::kit::{self, card_title, hint, icon_tile, inset, panel, tag, tag_neutral, AMBER, DIRECT, GREEN, RED, TEXT_FAINT, TEXT_MUTED};
use super::pages::format_time;
use super::{Done, LoneShield, Snap};
use crate::diagnostics::{Category, Status};
use crate::doctor::{RecordStatus, Severity};
use crate::features;
use cpui::{Color, IconName, TableColumn, Ui};
use std::sync::atomic::Ordering;

fn severity_color(s: Severity) -> Color {
    match s {
        Severity::Critical => RED,
        Severity::High => RED,
        Severity::Medium => AMBER,
        Severity::Low => DIRECT,
    }
}

fn status_look(s: Status) -> (IconName, Color) {
    match s {
        Status::Passed => (IconName::Check, GREEN),
        Status::Warning => (IconName::Warning, AMBER),
        Status::Failed => (IconName::Error, RED),
        Status::NotApplicable => (IconName::MinusCircle, TEXT_FAINT),
    }
}

impl LoneShield {
    fn scan_progress(&self, ui: &mut Ui<'_>) {
        let p = &self.ctx.diag_progress;
        let total = p.total.load(Ordering::SeqCst).max(1);
        let done = p.done.load(Ordering::SeqCst).min(total);
        inset(ui).children(|ui| {
            ui.row().w_fill().justify_between().children(|ui| {
                ui.text(p.current.lock().unwrap().clone()).font_semibold();
                hint(ui, format_args!("{done} of {total} checks"));
            });
            ui.progress(done as f64 / total as f64).w_fill();
            hint(ui, "Tests do not change anything and do not interrupt your connection.");
        });
    }

    fn run_fix(&mut self, issue: crate::doctor::Issue, fix: crate::doctor::FixOption) {
        let (ctx, app) = (self.ctx.clone(), self.app.clone());
        let key = issue.key.clone();
        self.spawn(&format!("fix:{key}"), async move {
            features::apply_fix(&ctx, app, issue, fix.fix, fix.label).await.map(|(text, gone)| Done::Fixed(key, text, gone))
        });
    }

    pub(crate) fn doctor_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let scanning = self.is_busy("doctor") || self.is_busy("scan");
        let history = self.ctx.doctor.list();
        let mut fix_now: Option<(crate::doctor::Issue, crate::doctor::FixOption)> = None;
        let mut confirm: Option<(crate::doctor::Issue, crate::doctor::FixOption)> = None;
        kit::page(ui, 20.0, |ui| {
            let mut scan = false;
            kit::header(ui, "LoneShield Doctor", "Finds what is wrong with your connection, explains it, and fixes what it safely can.", |ui| {
                if ui.button(super::i18n::tr("Scan now")).icon(IconName::Wrench).primary().loading(scanning).clicked() {
                    scan = true;
                }
            });
            if scan {
                self.start_doctor_scan();
            }
            if scanning {
                self.scan_progress(ui);
            }

            // Problems the watchdog recorded while no scan ran.
            let monitor_open: Vec<_> = history.iter().filter(|r| r.status == RecordStatus::Open && r.source == "monitor").collect();
            for r in &monitor_open {
                ui.alert(format_args!("{} Detected {}.", r.description, format_time(Some(r.detected_at)))).warning().title(&r.title);
            }

            match &self.doctor {
                None if !scanning => {
                    panel(ui).children(|ui| {
                        ui.empty(super::i18n::tr("Not scanned yet")).icon(IconName::Wrench).description(super::i18n::tr("Run a scan: LoneShield checks your network, DNS, the core, your server, the tunnel adapter and routing, then explains anything wrong."));
                    });
                }
                None => {}
                Some((report, issues)) => {
                    let (report, issues) = (report.clone(), issues.clone());
                    if issues.is_empty() {
                        panel(ui).children(|ui| {
                            ui.row().w_fill().gap(12).items_center().children(|ui| {
                                icon_tile(ui, IconName::ShieldCheck, GREEN, 40.0);
                                ui.column().w_fill().gap(2).children(|ui| {
                                    ui.text(super::i18n::tr("No problems found")).text_size(17).font_bold();
                                    hint(ui, format_args!("{} checks at {}; {} warnings that need nothing from you.", report.checks.len(), format_time(Some(report.finished_at)), report.count(Status::Warning)));
                                });
                            });
                        });
                    } else {
                        hint(ui, format_args!("{} problem{} found at {}", issues.len(), if issues.len() == 1 { "" } else { "s" }, format_time(Some(report.finished_at))));
                    }
                    for issue in &issues {
                        let color = severity_color(issue.severity);
                        ui.key(&issue.key, |ui| {
                            ui.column().w_fill().p(20).gap(10).bg(kit::SURFACE).border(1, color.alpha(0.45)).rounded(14).children(|ui| {
                                ui.row().w_fill().gap(12).items_center().children(|ui| {
                                    icon_tile(ui, if issue.severity >= Severity::High { IconName::Error } else { IconName::Warning }, color, 34.0);
                                    ui.column().w_fill().gap(2).children(|ui| {
                                        ui.text(&issue.title).text_size(16).font_bold();
                                        ui.row().gap(6).children(|ui| tag(ui, issue.severity.label(), color));
                                    });
                                });
                                ui.text(&issue.explanation);
                                ui.row().gap(6).children(|ui| {
                                    ui.text(super::i18n::tr("Impact:")).text_sm().font_semibold().text_color(TEXT_MUTED);
                                    ui.text(&issue.impact).text_sm().text_color(TEXT_MUTED);
                                });
                                if let Some(g) = &issue.guidance {
                                    inset(ui).children(|ui| {
                                        ui.row().gap(8).children(|ui| {
                                            ui.icon(IconName::Lightbulb).size(14).text_color(AMBER);
                                            ui.text(g).text_sm();
                                        });
                                    });
                                }
                                if let Some((text, gone)) = self.fix_results.get(&issue.key) {
                                    if *gone {
                                        ui.alert(text).success().title(super::i18n::tr("Fixed"));
                                    } else {
                                        ui.alert(text).warning().title(super::i18n::tr("Done, but the problem is still detected"));
                                    }
                                }
                                if !issue.fixes.is_empty() {
                                    let busy = self.busy.contains(&format!("fix:{}", issue.key));
                                    ui.flow().w_fill().gap(8).children(|ui| {
                                        for (n, f) in issue.fixes.iter().enumerate() {
                                            let b = ui.button(&f.label).small().loading(busy).tooltip(f.what_happens.as_str());
                                            if (if n == 0 { b.primary() } else { b.outline() }).clicked() {
                                                if f.fix.disruptive() {
                                                    confirm = Some((issue.clone(), f.clone()));
                                                } else {
                                                    fix_now = Some((issue.clone(), f.clone()));
                                                }
                                            }
                                        }
                                    });
                                }
                                if !issue.evidence.is_empty() {
                                    ui.collapsible("Technical details").children(|ui| {
                                        for e in &issue.evidence {
                                            ui.text(e).mono().text_sm().text_color(TEXT_MUTED);
                                        }
                                    });
                                }
                            });
                        });
                    }
                }
            }

            panel(ui).children(|ui| {
                card_title(ui, "Continuous monitoring", Some("Always on while LoneShield runs"));
                hint(ui, "LoneShield watches the connection and the server's answers in the background, records problems below and notifies you.");
                let mut on = snap.settings.auto_reconnect;
                if ui.switch(&mut on, super::i18n::tr("Reconnect automatically after an unexpected drop")).changed() {
                    self.update_settings(|s| s.auto_reconnect = on);
                }
                hint(ui, "One attempt on the same server; you are told whether it worked. Saved in the active profile.");
            });

            // History
            panel(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(super::i18n::tr("History")).text_size(16).font_bold();
                    if !history.is_empty() && ui.button(super::i18n::tr("Clear finished")).small().ghost().clicked() {
                        self.ctx.doctor.clear();
                    }
                });
                if history.is_empty() {
                    hint(ui, "No problems recorded yet.");
                    return;
                }
                let columns = [TableColumn::new(super::i18n::tr("Detected")).w(140), TableColumn::new(super::i18n::tr("Problem")).w_fill(), TableColumn::new(super::i18n::tr("Severity")).w(90), TableColumn::new(super::i18n::tr("Status")).w(120), TableColumn::new(super::i18n::tr("Actions")).w(220)];
                let rows = history.len().min(40);
                let height = kit::table_height(ui, rows);
                ui.table(&columns, rows).h(height).show(|row, i| {
                    let r = &history[i];
                    row.text(format_time(Some(r.detected_at))).mono().text_sm().text_color(TEXT_MUTED);
                    row.text(&r.title).truncate().tooltip(format!("{}{}", r.description, r.resolution.as_ref().map(|x| format!("\n{x}")).unwrap_or_default()).as_str());
                    row.cell(|ui| tag(ui, r.severity.label(), severity_color(r.severity)));
                    row.cell(|ui| match r.status {
                        RecordStatus::Resolved => tag(ui, "Resolved", GREEN),
                        RecordStatus::Unresolved => tag(ui, "Repair failed", RED),
                        RecordStatus::Open => tag(ui, "Open", AMBER),
                        RecordStatus::Dismissed => tag_neutral(ui, "Dismissed"),
                    });
                    let actions = if r.actions.is_empty() {
                        "—".to_string()
                    } else {
                        r.actions.iter().map(|a| format!("{} ({})", a.label, if a.ok { "done" } else { "failed" })).collect::<Vec<_>>().join(", ")
                    };
                    let detail = r.actions.iter().map(|a| format!("{}  {}: {}", format_time(Some(a.ts)), a.label, a.outcome)).collect::<Vec<_>>().join("\n");
                    row.text(actions).text_sm().truncate().tooltip(if detail.is_empty() { "No action taken" } else { detail.as_str() });
                });
            });

            // Confirmation of repairs that interrupt the connection or change settings.
            let (title, what) = self.pending_fix.as_ref().map(|(_, f)| (f.label.clone(), f.what_happens.clone())).unwrap_or_default();
            if ui.alert_dialog("doctor-fix", format_args!("{title}?")).description(what).confirm(super::i18n::tr("Continue")).confirmed() {
                if let Some((issue, fix)) = self.pending_fix.take() {
                    self.run_fix(issue, fix);
                }
            }
            if confirm.is_some() {
                self.pending_fix = confirm.take();
                ui.open_dialog("doctor-fix");
            }
        });
        if let Some((issue, fix)) = fix_now {
            self.run_fix(issue, fix);
        }
    }

    pub(crate) fn diagnostics_page(&mut self, ui: &mut Ui<'_>, _snap: &Snap) {
        let scanning = self.is_busy("scan") || self.is_busy("doctor");
        let report = self.ctx.last_report.lock().unwrap().clone();
        kit::page(ui, 20.0, |ui| {
            let mut scan = false;
            let mut export = false;
            kit::header(ui, "Network Diagnostics", "Tests and measurements of your network, DNS, proxy, tunnel adapter, routing and IPv4/IPv6.", |ui| {
                if ui.button(super::i18n::tr("Export report")).icon(IconName::Save).outline().disabled(report.is_none() || scanning).loading(self.is_busy("export")).clicked() {
                    export = true;
                }
                if ui.button(super::i18n::tr("Run full scan")).icon(IconName::Compass).primary().loading(scanning).clicked() {
                    scan = true;
                }
            });
            if scan {
                self.start_scan();
            }
            if export {
                if let Some(r) = report.clone() {
                    let ctx = self.ctx.clone();
                    self.spawn("export", async move { Ok(Done::ReportText(features::export_report(&ctx, r).await)) });
                }
            }
            if let Some(text) = self.report_text.take() {
                let name = format!("LoneShield-diagnostics-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M"));
                ui.show_file_dialog("diag-save", cpui::FileDialog::save_file().title(super::i18n::tr("Save the diagnostic report")).file_name(name).filter(super::i18n::tr("Text"), &["txt"]));
                self.pending_report = Some(text);
            }
            if let Some(path) = ui.file_dialog_result("diag-save").and_then(|p| p.first()).cloned() {
                if let Some(text) = self.pending_report.take() {
                    match std::fs::write(&path, text) {
                        Ok(()) => self.toast_ok(format!("Report saved to {}", path.display())),
                        Err(e) => self.toast_err(format!("Could not save the report: {e}")),
                    }
                }
            }
            if scanning {
                self.scan_progress(ui);
            }
            let Some(report) = report else {
                if !scanning {
                    panel(ui).children(|ui| {
                        ui.empty(super::i18n::tr("No results yet")).icon(IconName::Compass).description(super::i18n::tr("Run a full scan. It takes about half a minute and does not interrupt your connection."));
                    });
                }
                return;
            };
            panel(ui).children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text(format_args!("Scan at {}", format_time(Some(report.finished_at)))).font_semibold().w_fill();
                    tag(ui, &format!("{} passed", report.count(Status::Passed)), GREEN);
                    tag(ui, &format!("{} warnings", report.count(Status::Warning)), AMBER);
                    tag(ui, &format!("{} failed", report.count(Status::Failed)), RED);
                    tag_neutral(ui, &format!("{} n/a", report.count(Status::NotApplicable)));
                });
                hint(ui, format_args!("Tunnel was {} during the scan. Took {:.1} s.", report.tunnel_state, (report.finished_at - report.started_at) as f64 / 1000.0));
                if report.count(Status::Failed) + report.count(Status::Warning) > 0 && ui.button(super::i18n::tr("Explain and fix with Doctor")).icon(IconName::Wrench).small().outline().clicked() {
                    let issues = features::doctor_issues(&self.ctx, &report);
                    for i in &issues {
                        self.ctx.doctor.report(i, "scan");
                    }
                    self.doctor = Some((report.clone(), issues));
                    self.page = super::Page::Doctor;
                }
            });
            for cat in Category::ALL {
                let checks: Vec<_> = report.checks.iter().filter(|c| c.category == cat).collect();
                if checks.is_empty() {
                    continue;
                }
                panel(ui).children(|ui| {
                    let worst = checks.iter().map(|c| c.status).fold(Status::Passed, |a, b| match (a, b) {
                        (Status::Failed, _) | (_, Status::Failed) => Status::Failed,
                        (Status::Warning, _) | (_, Status::Warning) => Status::Warning,
                        _ => Status::Passed,
                    });
                    let (icon, color) = status_look(worst);
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        icon_tile(ui, icon, color, 28.0);
                        ui.text(super::i18n::tr_dynamic(cat.label())).text_size(16).font_bold();
                    });
                    for c in checks {
                        let (icon, color) = status_look(c.status);
                        ui.key(c.id, |ui| {
                            ui.column().w_fill().gap(4).children(|ui| {
                                ui.row().w_fill().gap(10).items_center().children(|ui| {
                                    ui.icon(icon).size(16).text_color(color);
                                    ui.text(c.name).font_semibold().w(220);
                                    ui.text(&c.result).text_sm().text_color(TEXT_MUTED).w_fill().truncate();
                                    if let Some(ms) = c.duration_ms {
                                        ui.text(format_args!("{ms} ms")).mono().text_sm().text_color(TEXT_MUTED);
                                    }
                                    tag(ui, c.status.label(), color);
                                });
                                if c.status != Status::NotApplicable {
                                    ui.row().w_fill().pl(26).children(|ui| {
                                        ui.collapsible("Details").children(|ui| {
                                            ui.text(&c.explanation).text_sm();
                                            if !c.detail.is_empty() {
                                                ui.text(&c.detail).mono().text_sm().text_color(TEXT_MUTED);
                                            }
                                        });
                                    });
                                }
                            });
                        });
                    }
                });
            }
        });
    }
}
