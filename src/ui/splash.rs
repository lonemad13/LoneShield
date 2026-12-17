//! Branded LoneShield startup and update splash view.

use crate::ui::theme;
use crate::win::updater::{DownloadProgress, UpdateInfo};
use cpui::{t, Bitmap, Ui};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum SplashState {
    Checking { started: Instant },
    Offer(UpdateInfo),
    Installing { info: UpdateInfo, progress: Arc<DownloadProgress> },
    Hidden,
}

impl SplashState {
    pub fn is_visible(&self) -> bool {
        !matches!(self, SplashState::Hidden)
    }
}

pub enum SplashAction {
    None,
    Skip,
    Install(UpdateInfo),
}

pub fn render_splash(
    ui: &mut Ui<'_>,
    state: &mut SplashState,
    brand_mark: Option<&Bitmap>,
) -> SplashAction {
    let mut action = SplashAction::None;

    if let SplashState::Checking { started } = state {
        if started.elapsed() >= Duration::from_secs(5) {
            *state = SplashState::Hidden;
            return SplashAction::None;
        }
        ui.request_repaint_after(Duration::from_millis(80));
    }

    ui.column()
        .fill()
        .bg_gradient(theme::hero_gradient(false))
        .items_center()
        .justify_center()
        .p(32)
        .children(|ui| {
            ui.column()
                .w(420)
                .p(28)
                .gap(16)
                .bg(theme::SURFACE)
                .border(1, theme::BORDER_STRONG)
                .rounded_lg()
                .items_center()
                .children(|ui| {
                    if let Some(bmp) = brand_mark {
                        ui.row().rounded_lg().overflow_hidden().children(|ui| {
                            ui.image(bmp).w(72).h(72);
                        });
                    }
                    ui.title("LoneShield").font_bold();
                    ui.text(t!("app-tagline"))
                        .text_sm()
                        .text_color(theme::PRIMARY_HOVER);

                    match state {
                        SplashState::Checking { .. } => {
                            ui.row().items_center().gap(10).children(|ui| {
                                ui.spinner();
                                ui.text(t!("splash-checking")).muted();
                            });
                        }
                        SplashState::Offer(info) => {
                            ui.heading(t!("splash-update-title", version = info.latest.as_str()))
                                .font_semibold();
                            if !info.notes.trim().is_empty() {
                                ui.scroll().w_fill().h(120).children(|ui| {
                                    ui.text(&info.notes).text_sm().muted();
                                });
                            }
                            ui.row().gap(10).items_center().children(|ui| {
                                if ui.button(t!("splash-skip")).outline().clicked() {
                                    action = SplashAction::Skip;
                                }
                                if ui.button(t!("splash-install-now")).primary().clicked() {
                                    action = SplashAction::Install(info.clone());
                                }
                            });
                        }
                        SplashState::Installing { info, progress } => {
                            ui.text(t!("splash-downloading")).font_medium();
                            ui.text(format!("v{}", info.latest)).text_sm().muted();
                            ui.progress(progress.fraction().map(f64::from)).w_fill();
                            ui.request_repaint_after(Duration::from_millis(120));
                        }
                        SplashState::Hidden => {}
                    }
                });
        });

    action
}
