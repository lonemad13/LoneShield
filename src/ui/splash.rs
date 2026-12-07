//! Start-up screen: logo, an update check, and — when a newer release exists — the offer, the
//! download progress and the hand-off to the installer.

use super::i18n::{is_persian, tr};
use super::pages::format_bytes;
use super::{LoneShield, Splash};
use cpui::{IconName, Ui};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Longest wait for GitHub before opening the app anyway.
const CHECK_TIMEOUT: Duration = Duration::from_secs(6);
/// Shortest time the screen stays, so it does not just flash.
const MIN_SHOWN: Duration = Duration::from_millis(1600);

impl LoneShield {
    /// Draws the start-up screen. Returns false once it is done and the app should show.
    pub(crate) fn splash_page(&mut self, ui: &mut Ui<'_>) -> bool {
        // Move on when the check takes too long, or once "no update" has been shown long enough.
        match &self.splash {
            Splash::Checking(since) if since.elapsed() > CHECK_TIMEOUT => self.splash = Splash::Hidden,
            Splash::Leaving(since) if since.elapsed() > MIN_SHOWN => self.splash = Splash::Hidden,
            _ => {}
        }
        if matches!(self.splash, Splash::Hidden) {
            return false;
        }

        // Fade in: the first frame targets 0, later frames 1, and CPUI animates between them.
        let target = if self.splash_started { 1.0 } else { 0.0 };
        self.splash_started = true;
        let fade = ui.animate("splash-fade", target);
        let lift = ui.animate("splash-lift", target);

        let mut update_now = None;
        let mut later = false;
        ui.column().fill().center().gap(14).opacity(fade).children(|ui| {
            ui.column().items_center().gap(14).pt((1.0 - lift) * 16.0).children(|ui| {
                if let Some(logo) = &self.logo {
                    ui.image(logo).size(96, 96);
                } else {
                    ui.icon(IconName::Navigation);
                }
                ui.title(tr("LoneShield")).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                ui.text(if is_persian() { format!("نسخهٔ {}", env!("CARGO_PKG_VERSION")) } else { format!("Version {}", env!("CARGO_PKG_VERSION")) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start }).muted();
            });

            match &self.splash {
                Splash::Checking(_) | Splash::Leaving(_) => {
                    ui.row().gap(10).items_center().children(|ui| {
                        ui.spinner();
                        ui.text(match self.splash {
                            Splash::Leaving(_) => tr("You have the latest version"),
                            _ => tr("Checking for updates…"),
                        }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                        .muted();
                    });
                }
                Splash::Offer(info) => {
                    let info = info.clone();
                    ui.card().w(420).gap(12).children(|ui| {
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.icon(IconName::Download);
                            ui.heading(if is_persian() { format!("نسخهٔ {} LoneShield در دسترس است", info.latest) } else { format!("LoneShield {} is available", info.latest) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                        });
                        ui.text(if is_persian() {
                            format!("نسخهٔ فعلی شما {} است. به‌روزرسانی نصب می‌شود و LoneShield را دوباره راه‌اندازی می‌کند؛ سرورها و تنظیمات شما حفظ می‌شوند.", info.current)
                        } else {
                            format!("You have {}. The update downloads, installs over this version and restarts LoneShield. Your servers and settings are kept.", info.current)
                        }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                        .muted();
                        ui.row().w_fill().justify_end().gap(8).children(|ui| {
                            if ui.button(tr("Later")).ghost().clicked() {
                                later = true;
                            }
                            if ui.button(tr("Update now")).icon(IconName::Download).primary().clicked() {
                                update_now = Some(info.clone());
                            }
                        });
                    });
                }
                Splash::Installing(info) => {
                    let done = self.download.done.load(Ordering::SeqCst);
                    let total = self.download.total.load(Ordering::SeqCst);
                    let installing = self.download.installing.load(Ordering::SeqCst);
                    ui.column().w(380).items_center().gap(10).children(|ui| {
                        if installing {
                            ui.row().gap(10).items_center().children(|ui| {
                                ui.spinner();
                                ui.text(if is_persian() { format!("در حال نصب LoneShield {}… برنامه لحظاتی دیگر راه‌اندازی می‌شود.", info.latest) } else { format!("Installing LoneShield {}… LoneShield restarts in a moment.", info.latest) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                            });
                        } else {
                            ui.text(if is_persian() { format!("در حال دریافت LoneShield {}", info.latest) } else { format!("Downloading LoneShield {}", info.latest) }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start });
                            let fraction = if total > 0 { done as f64 / total as f64 } else { 0.0 };
                            ui.progress(fraction).w_fill();
                            ui.text(if total > 0 {
                                if is_persian() { format!("{} از {}", format_bytes(done), format_bytes(total)) } else { format!("{} of {}", format_bytes(done), format_bytes(total)) }
                            } else {
                                format_bytes(done)
                            }).text_align(if super::i18n::is_persian() { cpui::Align::End } else { cpui::Align::Start })
                            .muted();
                        }
                    });
                }
                Splash::Hidden => {}
            }
        });

        if let Some(info) = update_now {
            self.start_install(info);
        }
        if later {
            self.splash = Splash::Hidden;
            self.toast_ok("You can update later from Settings");
        }
        // Keep drawing while the spinner turns, the fade runs or the download moves.
        ui.request_repaint_after(Duration::from_millis(60));
        true
    }
}
