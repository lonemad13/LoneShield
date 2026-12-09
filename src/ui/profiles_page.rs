//! LoneShield Profiles page: the usage scenarios, which one is active, and their management.

use super::kit::{self, hint, icon_tile, inset, tag, tag_neutral, DIRECT, GREEN, MIXED, PROXY, TEXT_MUTED};
use super::pages::{format_time, mode_label};
use super::{Done, LoneShield, Snap};
use crate::features;
use crate::model::{ProfileKind, UsageProfile};
use cpui::{Color, IconName, Ui};

fn kind_look(k: ProfileKind) -> (IconName, Color) {
    match k {
        ProfileKind::General => (IconName::Globe, DIRECT),
        ProfileKind::Gaming => (IconName::Play, PROXY),
        ProfileKind::Development => (IconName::Code, MIXED),
        ProfileKind::Privacy => (IconName::Lock, GREEN),
        ProfileKind::Custom => (IconName::Settings, TEXT_MUTED),
    }
}

enum Act {
    Activate(String),
    Default(Option<String>),
    Duplicate(String),
    Edit(UsageProfile),
    Delete(UsageProfile),
    Reset(String),
    Export(String),
    Server(String, Option<String>),
}

impl LoneShield {
    pub(crate) fn profiles_page(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let running = snap.running();
        let mut act: Option<Act> = None;
        let switching = self.is_busy("profile");
        kit::page(ui, 20.0, |ui| {
            let mut open_new = false;
            let mut open_import = false;
            kit::header(ui, "Profiles", "Each profile keeps its own server, mode, rules, DNS and connection behaviour.", |ui| {
                if ui.button(super::i18n::tr("Import")).icon(IconName::Download).outline().clicked() {
                    open_import = true;
                }
                if ui.button(super::i18n::tr("New profile")).icon(IconName::Plus).primary().clicked() {
                    open_new = true;
                }
            });
            if open_new {
                self.new_profile_name.clear();
                ui.open_dialog("profile-new");
            }
            if open_import {
                self.profile_import.clear();
                ui.open_dialog("profile-import");
            }
            if let Some(active) = snap.active_usage_profile() {
                ui.row().w_fill().gap(12).px(16).py(12).items_center().bg(GREEN.alpha(0.07)).border(1, GREEN.alpha(0.3)).rounded(11).children(|ui| {
                    let (icon, color) = kind_look(active.kind);
                    icon_tile(ui, icon, color, 30.0);
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(format_args!("{} is active", active.name)).font_semibold();
                        hint(ui, "Changes you make anywhere in LoneShield are saved into this profile.");
                    });
                    if switching {
                        ui.spinner();
                    }
                });
            }

            ui.grid(320).w_fill().gap(16).children(|ui| {
                for p in &snap.usage_profiles {
                    let is_active = snap.active_usage.as_deref() == Some(p.id.as_str());
                    let is_default = snap.default_usage.as_deref() == Some(p.id.as_str());
                    let (icon, color) = kind_look(p.kind);
                    let border = if is_active { GREEN.alpha(0.6) } else { kit::BORDER };
                    ui.key(&p.id, |ui| {
                        ui.column().w_fill().p(18).gap(10).bg(kit::SURFACE).border(1, border).rounded(14).children(|ui| {
                            ui.row().w_fill().gap(10).items_center().children(|ui| {
                                icon_tile(ui, icon, color, 34.0);
                                ui.column().w_fill().gap(2).children(|ui| {
                                    ui.text(&p.name).text_size(16).font_bold().truncate();
                                    ui.row().gap(6).children(|ui| {
                                        tag_neutral(ui, p.kind.label());
                                        if is_active {
                                            tag(ui, "Active", GREEN);
                                        }
                                        if is_default {
                                            tag(ui, "Default", DIRECT);
                                        }
                                    });
                                });
                            });
                            hint(ui, &p.description);
                            inset(ui).gap(6).children(|ui| {
                                // The active profile shows the live values.
                                let server = if is_active { snap.active.clone() } else { p.server_id.clone() };
                                let mode = if is_active { snap.settings.mode } else { p.mode };
                                let rules = if is_active { snap.rules.len() } else { p.rules.len() };
                                for (label, value) in [
                                    ("Server", server.as_ref().map(|id| snap.server_name(id)).unwrap_or_else(|| "Not chosen".into())),
                                    ("Mode", mode_label(mode).to_string()),
                                    ("Rules", format!("{rules}")),
                                    ("Last used", format_time(p.last_used)),
                                ] {
                                    ui.row().w_fill().justify_between().children(|ui| {
                                        hint(ui, label);
                                        ui.text(value).text_sm().font_semibold().truncate();
                                    });
                                }
                                if !is_active {
                                    let mut sel = p.server_id.clone().unwrap_or_default();
                                    let mut options: Vec<(String, String)> = vec![(String::new(), super::i18n::tr("Keep the current server").into())];
                                    options.extend(snap.profiles.iter().map(|s| (s.id.clone(), s.name.clone())));
                                    if ui.select(&mut sel, &options).w_fill().changed() {
                                        act = Some(Act::Server(p.id.clone(), Some(sel.clone()).filter(|s| !s.is_empty())));
                                    }
                                }
                            });
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                let label = if is_active { "Active" } else if running { "Switch (reconnects)" } else { "Switch to" };
                                if ui.button(label).small().primary().disabled(is_active || switching).clicked() {
                                    act = Some(Act::Activate(p.id.clone()));
                                }
                                ui.spacer();
                                let more = ui.button(super::i18n::tr("More")).icon_end(IconName::ChevronDown).small().ghost().response();
                                ui.dropdown_menu(&more).children(|ui| {
                                    if ui.menu_item("Rename").icon(IconName::Edit).clicked() {
                                        act = Some(Act::Edit(p.clone()));
                                    }
                                    if ui.menu_item("Duplicate").icon(IconName::Copy).clicked() {
                                        act = Some(Act::Duplicate(p.id.clone()));
                                    }
                                    if ui.menu_item(if is_default { "Remove as default" } else { "Set as default" }).icon(IconName::Star).clicked() {
                                        act = Some(Act::Default(if is_default { None } else { Some(p.id.clone()) }));
                                    }
                                    if ui.menu_item("Copy as file").icon(IconName::Share).clicked() {
                                        act = Some(Act::Export(p.id.clone()));
                                    }
                                    if p.builtin {
                                        ui.menu_separator();
                                        if ui.menu_item("Reset to defaults").icon(IconName::RotateCcw).disabled(is_active && running).clicked() {
                                            act = Some(Act::Reset(p.id.clone()));
                                        }
                                    } else {
                                        ui.menu_separator();
                                        if ui.menu_item("Delete").icon(IconName::Trash).danger().disabled(is_active).clicked() {
                                            act = Some(Act::Delete(p.clone()));
                                        }
                                    }
                                });
                            });
                        });
                    });
                }
            });
            hint(ui, "The default profile is applied when LoneShield starts. Built-in profiles can be changed and reset, not deleted.");

            // New profile
            let mut create = false;
            ui.dialog("profile-new").title(super::i18n::tr("New profile")).children(|ui| {
                hint(ui, "It starts from your current configuration; a scenario adds its own choices on top.");
                ui.field(super::i18n::tr("Name")).children(|ui| {
                    ui.text_input(&mut self.new_profile_name).placeholder(super::i18n::tr("Work")).w_fill();
                });
                let kinds = [
                    (ProfileKind::Custom, super::i18n::tr("Custom: exactly as now")),
                    (ProfileKind::General, super::i18n::tr("General")),
                    (ProfileKind::Gaming, super::i18n::tr("Gaming")),
                    (ProfileKind::Development, super::i18n::tr("Development")),
                    (ProfileKind::Privacy, super::i18n::tr("Privacy")),
                ];
                ui.field(super::i18n::tr("Scenario")).children(|ui| {
                    ui.select(&mut self.new_profile_kind, &kinds).w_fill();
                });
                hint(ui, crate::profiles::description(self.new_profile_kind));
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(super::i18n::tr("Create")).primary().disabled(self.new_profile_name.trim().is_empty()).clicked() {
                        create = true;
                    }
                });
            });
            if create {
                match features::create_profile(&self.ctx, &self.new_profile_name, self.new_profile_kind) {
                    Ok(_) => {
                        ui.close_dialog("profile-new");
                        self.toast_ok("Profile created");
                    }
                    Err(e) => self.toast_err(e),
                }
            }

            // Rename
            let mut save_edit = false;
            if let Some((_, name, desc)) = self.profile_edit.as_mut() {
                ui.dialog("profile-edit").title(super::i18n::tr("Rename profile")).children(|ui| {
                    ui.field(super::i18n::tr("Name")).children(|ui| {
                        ui.text_input(name).w_fill();
                    });
                    ui.field(super::i18n::tr("Description")).children(|ui| {
                        ui.text_input(desc).multiline(3).w_fill();
                    });
                    ui.row().w_fill().justify_end().children(|ui| {
                        if ui.button(super::i18n::tr("Save")).primary().clicked() {
                            save_edit = true;
                        }
                    });
                });
            }
            if save_edit {
                if let Some((id, name, desc)) = self.profile_edit.clone() {
                    match features::rename_profile(&self.ctx, &id, &name, &desc) {
                        Ok(()) => {
                            self.profile_edit = None;
                            ui.close_dialog("profile-edit");
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            }

            // Import
            let mut import = false;
            ui.dialog("profile-import").title(super::i18n::tr("Import a profile")).children(|ui| {
                hint(ui, "Paste a profile copied from LoneShield. Profile files never contain server credentials.");
                ui.text_input(&mut self.profile_import).multiline(8).w_fill();
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(super::i18n::tr("Import")).primary().disabled(self.profile_import.trim().is_empty()).clicked() {
                        import = true;
                    }
                });
            });
            if import {
                match features::import_profile(&self.ctx, &self.profile_import) {
                    Ok((name, note)) => {
                        ui.close_dialog("profile-import");
                        self.toast_ok(match note {
                            Some(n) => format!("Imported \"{name}\". {n}"),
                            None => format!("Imported \"{name}\""),
                        });
                    }
                    Err(e) => self.toast_err(e),
                }
            }

            // Switching while connected restarts the connection: ask first.
            let switch_name = self.pending_profile_switch.as_ref().and_then(|id| snap.usage_profiles.iter().find(|p| &p.id == id)).map(|p| p.name.clone()).unwrap_or_default();
            if ui
                .alert_dialog("profile-switch", format_args!("Switch to {switch_name}?"))
                .description(super::i18n::tr("LoneShield disconnects, applies the profile and connects again. Your connection drops for a few seconds."))
                .confirm(super::i18n::tr("Switch and reconnect"))
                .confirmed()
            {
                if let Some(id) = self.pending_profile_switch.take() {
                    self.activate_profile(id);
                }
            }
            let del_name = self.pending_profile_delete.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            if ui
                .alert_dialog("profile-delete", format_args!("Delete \"{del_name}\"?"))
                .description(super::i18n::tr("The profile and its settings are removed. Your servers are not affected."))
                .confirm(super::i18n::tr("Delete"))
                .danger()
                .confirmed()
            {
                if let Some(p) = self.pending_profile_delete.take() {
                    match features::delete_profile(&self.ctx, &p.id) {
                        Ok(()) => self.toast_ok("Profile deleted"),
                        Err(e) => self.toast_err(e),
                    }
                }
            }

            match act.take() {
                Some(Act::Activate(id)) => {
                    if running {
                        self.pending_profile_switch = Some(id);
                        ui.open_dialog("profile-switch");
                    } else {
                        let (ctx, app) = (self.ctx.clone(), self.app.clone());
                        self.spawn("profile", async move { features::activate_profile(&ctx, app, id, false).await.map(Done::ProfileApplied) });
                    }
                }
                Some(Act::Edit(p)) => {
                    self.profile_edit = Some((p.id.clone(), p.name.clone(), p.description.clone()));
                    ui.open_dialog("profile-edit");
                }
                Some(Act::Delete(p)) => {
                    self.pending_profile_delete = Some(p);
                    ui.open_dialog("profile-delete");
                }
                Some(Act::Duplicate(id)) => match features::duplicate_profile(&self.ctx, &id) {
                    Ok(_) => self.toast_ok("Profile duplicated"),
                    Err(e) => self.toast_err(e),
                },
                Some(Act::Default(id)) => {
                    if let Err(e) = features::set_default_profile(&self.ctx, id) {
                        self.toast_err(e);
                    }
                }
                Some(Act::Reset(id)) => match features::reset_profile(&self.ctx, &id) {
                    Ok(()) => self.toast_ok("Profile reset to its defaults"),
                    Err(e) => self.toast_err(e),
                },
                Some(Act::Export(id)) => match features::export_profile(&self.ctx, &id) {
                    Ok(text) => {
                        ui.copy_text(text);
                        self.toast_ok("Profile copied to the clipboard (without server credentials)");
                    }
                    Err(e) => self.toast_err(e),
                },
                Some(Act::Server(id, server)) => {
                    if let Err(e) = features::set_profile_server(&self.ctx, &id, server) {
                        self.toast_err(e);
                    }
                }
                None => {}
            }
        });
    }
}
