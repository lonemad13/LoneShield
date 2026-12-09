//! LoneShield Intelligence page: scores from real measurements, the recommendation for the current
//! scenario, insights, live quality and history.

use super::kit::{self, card_title, hint, icon_tile, inset, panel, tag, AMBER, DIRECT, GREEN, GREEN_TEXT, PROXY, RED, TEXT_FAINT, TEXT_MUTED};
use super::pages::{delay_color, format_bytes, format_time};
use super::{Done, LoneShield, Snap};
use crate::features;
use crate::intel::{Confidence, Scenario};
use cpui::{Color, IconName, Rect, Sizing, TableColumn, Ui};

pub fn score_color(v: u32) -> Color {
    if v >= 75 {
        GREEN_TEXT
    } else if v >= 50 {
        AMBER
    } else {
        RED
    }
}

fn mbps(b: u64) -> String {
    format!("{:.1} Mbit/s", b as f64 * 8.0 / 1e6)
}

impl LoneShield {
    pub(crate) fn intel_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let ids: Vec<String> = snap.profiles.iter().map(|p| p.id.clone()).collect();
        let scenario = features::scenario_or(&self.ctx, self.scenario);
        let scores = self.ctx.intel.scores(&ids, scenario);
        let recommended = self.ctx.intel.recommend(&ids, scenario);
        let active = snap.tunnel.profile_id.clone().or_else(|| snap.active.clone());
        let previous = snap.recent_servers.iter().find(|id| Some(*id) != active.as_ref()).cloned();
        let names = |id: &str| snap.server_name(id);
        let insights = self.ctx.intel.insights(&ids, active.as_deref(), previous.as_deref(), scenario, &names);
        let analyzing = self.is_busy("analyze");
        let mut switch_to: Option<String> = None;
        let mut speed: Option<String> = None;
        let mut open_settings = false;

        kit::page(ui, 20.0, |ui| {
            let mut analyze = false;
            kit::header(ui, "Intelligence", "Server quality from real measurements, and the best server for what you are doing.", |ui| {
                if ui.button(super::i18n::tr("Analyze servers")).icon(IconName::Sparkle).primary().loading(analyzing).disabled(snap.profiles.is_empty()).clicked() {
                    analyze = true;
                }
            });
            if analyze {
                let ctx = self.ctx.clone();
                self.spawn("analyze", async move {
                    features::analyze_servers(&ctx, 5).await.map(|n| Done::Toast(format!("Measured {n} servers with five requests each")))
                });
            }

            panel(ui).children(|ui| {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.text(super::i18n::tr("Optimize for")).font_semibold();
                    let mut choice = self.scenario;
                    let profile_kind = super::i18n::tr_dynamic(Scenario::for_profile(snap.active_usage_profile().map(|p| p.kind).unwrap_or_default()).label());
                    let profile_label = format!("{} ({profile_kind})", super::i18n::tr("Active profile"));
                    let changed = ui.segmented(&mut choice).children(|g| {
                        g.item(None, profile_label.as_str());
                        for s in Scenario::ALL {
                            let label = super::i18n::tr_dynamic(s.label());
                            g.item(Some(s), label.as_str());
                        }
                    });
                    if changed {
                        self.scenario = choice;
                    }
                });
                if super::i18n::is_persian() {
                    hint(ui, format!("سرورها برای {} بر اساس {} ارزیابی می‌شوند.", super::i18n::tr_dynamic(scenario.label()), super::i18n::tr_dynamic(scenario.focus())));
                } else {
                    hint(ui, format!("{} servers are judged on {}.", scenario.label(), scenario.focus()));
                }
            });

            // Recommendation
            panel(ui).children(|ui| {
                card_title(ui, "Recommendation", None);
                match &recommended {
                    None => {
                        ui.empty(super::i18n::tr("No recommendation yet")).icon(IconName::Sparkle).description(super::i18n::tr_dynamic(if snap.profiles.is_empty() {
                            "Add servers first."
                        } else {
                            "There are not enough recent measurements. Analyze your servers, or stay connected for a while: LoneShield measures the server in use every 15 seconds."
                        }));
                    }
                    Some(r) => {
                        let v = r.score.unwrap_or(0);
                        let in_use = active.as_deref() == Some(r.server_id.as_str());
                        ui.row().w_fill().gap(14).items_center().children(|ui| {
                            ui.row().w(58).h(58).rounded(14).bg(score_color(v).alpha(0.14)).center().children(|ui| {
                                ui.text(v).text_size(24).font_extrabold().text_color(score_color(v));
                            });
                            ui.column().w_fill().gap(3).children(|ui| {
                                ui.text(snap.server_name(&r.server_id)).text_size(17).font_bold();
                                let m = &r.metrics;
                                hint(ui, format_args!(
                                    "Median {} · jitter {} · loss {} · {} requests in the last 6 hours",
                                    m.median_ms.map(|x| format!("{x} ms")).unwrap_or_else(|| "—".into()),
                                    m.jitter_ms.map(|x| format!("{x} ms")).unwrap_or_else(|| "—".into()),
                                    m.loss.map(|x| format!("{:.0}%", x * 100.0)).unwrap_or_else(|| "—".into()),
                                    m.attempts
                                ));
                                for n in &r.notes {
                                    ui.text(super::i18n::tr_dynamic(n)).text_sm().text_color(AMBER);
                                }
                            });
                            if in_use {
                                tag(ui, "In use", GREEN);
                            } else if ui.button(super::i18n::tr(if snap.running() { "Switch (reconnects)" } else { "Use this server" })).primary().loading(self.is_busy("switch")).clicked() {
                                switch_to = Some(r.server_id.clone());
                            }
                        });
                    }
                }
            });

            // Insights
            panel(ui).children(|ui| {
                card_title(ui, "Insights", Some("Each one is backed by measurements"));
                if insights.is_empty() {
                    hint(ui, "Nothing notable in the measurements right now.");
                }
                for i in &insights {
                    let (icon, color) = match i.tone {
                        "warning" => (IconName::Warning, AMBER),
                        "good" => (IconName::ThumbsUp, GREEN),
                        _ => (IconName::Lightbulb, DIRECT),
                    };
                    inset(ui).children(|ui| {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            icon_tile(ui, icon, color, 28.0);
                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.text(&i.text).font_semibold();
                                hint(ui, &i.evidence);
                            });
                        });
                    });
                }
                if insights.iter().any(|i| i.tone == "warning") && ui.button(super::i18n::tr("Investigate with Doctor")).icon(IconName::Wrench).small().outline().clicked() {
                    self.page = super::Page::Doctor;
                    self.start_doctor_scan();
                }
            });

            // Scores
            panel(ui).children(|ui| {
                let scenario_label = super::i18n::tr_dynamic(scenario.label());
                let scores_note = if super::i18n::is_persian() {
                    format!("{} {scenario_label}", super::i18n::tr("scores"))
                } else {
                    format!("{scenario_label} scores")
                };
                card_title(ui, "Server quality", Some(&scores_note));
                if scores.is_empty() {
                    hint(ui, "No servers yet.");
                    return;
                }
                let columns = [
                    TableColumn::new(super::i18n::tr("Server")).w_fill(),
                    TableColumn::new(super::i18n::tr("Score")).w(96),
                    TableColumn::new(super::i18n::tr("Latency")).w(68),
                    TableColumn::new(super::i18n::tr("Jitter")).w(56),
                    TableColumn::new(super::i18n::tr("Loss")).w(48),
                    TableColumn::new(super::i18n::tr("Uptime")).w(60),
                    TableColumn::new(super::i18n::tr("Download")).w(88),
                    TableColumn::new(super::i18n::tr("")).w(150),
                ];
                let busy = &self.busy;
                let selected = self.history_server.clone();
                let mut history = None;
                let height = kit::table_height(ui, scores.len());
                ui.table(&columns, scores.len()).h(height).show(|row, i| {
                    let s = &scores[i];
                    let m = &s.metrics;
                    row.cell(|ui| {
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            ui.text(snap.server_name(&s.server_id)).truncate().w_fill();
                            if active.as_deref() == Some(s.server_id.as_str()) {
                                tag(ui, "In use", GREEN);
                            }
                        });
                    });
                    row.cell(|ui| match s.score {
                        Some(v) => {
                            let conf = match s.confidence {
                                Confidence::High => super::i18n::tr("high confidence"),
                                Confidence::Medium => super::i18n::tr("medium confidence"),
                                Confidence::Low => super::i18n::tr("low confidence"),
                            };
                            let tip = if s.notes.is_empty() { conf.to_string() } else { format!("{conf} · {}", s.notes.join(" · ")) };
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.text(v).mono().font_bold().text_color(score_color(v)).tooltip(tip.as_str());
                                ui.canvas(44, 6).paint(|p| {
                                    let (w, h) = p.size();
                                    p.rounded(Rect::new(0.0, 0.0, w, h), 3.0, kit::INSET);
                                    p.rounded(Rect::new(0.0, 0.0, (w * v as f32 / 100.0).max(h), h), 3.0, score_color(v));
                                });
                            });
                        }
                        None => drop(ui.text(super::i18n::tr("no data")).text_sm().text_color(TEXT_FAINT).tooltip(s.notes.join(" · ").as_str())),
                    });
                    row.cell(|ui| match m.median_ms {
                        Some(ms) => drop(ui.text(format_args!("{ms} ms")).mono().text_sm().text_color(delay_color(ms as u64))),
                        None => drop(ui.text(super::i18n::tr("—")).text_color(TEXT_FAINT)),
                    });
                    row.text(m.jitter_ms.map(|j| format!("{j} ms")).unwrap_or_else(|| "—".into())).mono().text_sm().text_color(TEXT_MUTED);
                    row.text(m.loss.map(|l| format!("{:.0}%", l * 100.0)).unwrap_or_else(|| "—".into())).mono().text_sm().text_color(TEXT_MUTED);
                    row.text(m.reliability.map(|r| format!("{:.0}%", r * 100.0)).unwrap_or_else(|| "—".into())).mono().text_sm().text_color(TEXT_MUTED);
                    row.cell(|ui| {
                        let text = match (m.download, m.observed_down) {
                            (Some(d), _) => mbps(d),
                            (None, Some(o)) => format!("{} seen", mbps(o)),
                            _ => "—".into(),
                        };
                        ui.text(text).mono().text_sm().text_color(TEXT_MUTED).tooltip(match (m.download, m.upload) {
                            (Some(d), Some(u)) => format!("Speed test: down {}, up {}", mbps(d), mbps(u)),
                            _ => "\"seen\" is the peak speed LoneShield carried through it while connected, not a test".to_string(),
                        });
                    });
                    row.cell(|ui| {
                        ui.row().gap(4).children(|ui| {
                            if ui.button(super::i18n::tr("Speed test")).small().ghost().loading(busy.contains(&format!("speed:{}", s.server_id))).tooltip(super::i18n::tr("Downloads up to 25 MB and uploads 4 MB through this server")).clicked() {
                                speed = Some(s.server_id.clone());
                            }
                            let b = ui.button(super::i18n::tr("History")).small();
                            if (if selected.as_deref() == Some(s.server_id.as_str()) { b.outline() } else { b.ghost() }).clicked() {
                                history = Some(s.server_id.clone());
                            }
                        });
                    });
                });
                if let Some(id) = history {
                    self.history_server = if self.history_server.as_ref() == Some(&id) { None } else { Some(id) };
                }
            });

            // History
            let shown = self.history_server.clone().or_else(|| active.clone());
            if let Some(id) = shown {
                history_card(ui, &self.ctx, &id, &snap.server_name(&id));
            }

            // Automatic optimization
            panel(ui).children(|ui| {
                card_title(ui, "Automatic optimization", None);
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text(if snap.settings.auto_failover { super::i18n::tr("Automatic failover is on") } else { super::i18n::tr("Automatic failover is off") }).font_semibold();
                        hint(ui, "When enabled in Settings, LoneShield switches to a reachable server after the chosen number of failed checks.");
                    });
                    if ui.button(super::i18n::tr("Settings")).icon(IconName::Settings).small().outline().clicked() {
                        open_settings = true;
                    }
                });
            });
        });

        if open_settings {
            self.page = super::Page::Settings;
        }

        if let Some(id) = switch_to {
            self.switch_server(id);
        }
        if let Some(id) = speed {
            let ctx = self.ctx.clone();
            let key = format!("speed:{id}");
            self.spawn(&key, async move { features::speed_test(&ctx, id).await.map(Done::Toast) });
        }
    }
}

/// Last 24 hours of one server: median latency per hour (bars) and loss (red marks).
fn history_card(ui: &mut Ui<'_>, ctx: &crate::AppCtx, id: &str, name: &str) {
    let points = ctx.intel.history(id, 24);
    let rec = ctx.intel.record(id);
    panel(ui).children(|ui| {
        card_title(ui, &format!("Last 24 hours · {name}"), Some("Median latency per hour · loss in red"));
        if points.iter().all(|p| p.attempts == 0) {
            hint(ui, "No measurements of this server in the last 24 hours.");
            return;
        }
        let max = points.iter().filter_map(|p| p.median_ms).max().unwrap_or(1).max(100) as f32;
        let chart = ui.canvas(Sizing::FILL, 110).paint(|p| {
            let (w, h) = p.size();
            let slot = w / points.len() as f32;
            let bar = (slot * 0.62).max(2.0);
            for (i, pt) in points.iter().enumerate() {
                let x = i as f32 * slot + (slot - bar) / 2.0;
                p.rounded(Rect::new(x, 0.0, bar, h), 3.0, kit::INSET);
                if let Some(ms) = pt.median_ms {
                    let bh = (ms as f32 / max * (h - 8.0)).max(3.0);
                    p.rounded(Rect::new(x, h - bh, bar, bh), 3.0, delay_color(ms as u64));
                }
                if let Some(loss) = pt.loss.filter(|l| *l > 0.0) {
                    let lh = (loss * h).max(3.0);
                    p.rect(Rect::new(x, 0.0, bar, lh.min(h)), RED.alpha(0.55));
                }
            }
        });
        if let Some((x, _)) = ui.pointer().filter(|_| chart.hovered()) {
            let r = chart.rect();
            let i = (((x - r.x) / r.w) * points.len() as f32).floor().clamp(0.0, points.len() as f32 - 1.0) as usize;
            let pt = &points[i];
            ui.tooltip(
                &chart,
                format_args!(
                    "{} · {} · loss {} · {} requests",
                    format_time(Some(pt.hour_start)),
                    pt.median_ms.map(|m| format!("{m} ms")).unwrap_or_else(|| "no answer".into()),
                    pt.loss.map(|l| format!("{:.0}%", l * 100.0)).unwrap_or_else(|| "—".into()),
                    pt.attempts
                ),
            );
        }
        let drops = rec.events.iter().filter(|e| e.kind == crate::intel::EventKind::Dropped).count();
        let speeds: Vec<String> = rec.speeds.iter().rev().filter(|s| s.source == crate::intel::Source::Test).take(3).map(|s| format!("{} ↓ {}", format_time(Some(s.ts)), s.down.map(format_bytes).map(|b| format!("{b}/s")).unwrap_or_else(|| "failed".into()))).collect();
        hint(ui, format_args!("{drops} unexpected drops in the last 7 days{}", if speeds.is_empty() { String::new() } else { format!(" · speed tests: {}", speeds.join(", ")) }));
        let _ = PROXY;
    });
}
