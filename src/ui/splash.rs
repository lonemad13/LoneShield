//! Branded LoneShield v3.1 startup and update splash view:
//! Frameless draggable window surface with glowing violet radial emblem aura and soft shadow.

use crate::ui::locale::is_rtl;
use crate::ui::theme;
use crate::platform::updater::{DownloadProgress, UpdateInfo};
use cpui::{t, Align, Bitmap, ColorStop, GradientShape, IconName, Rect, Ui};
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
    let pal = theme::palette();
    let rtl = is_rtl();

    if let SplashState::Checking { started } = state {
        if started.elapsed() >= Duration::from_secs(5) {
            *state = SplashState::Hidden;
            return SplashAction::Skip;
        }
        ui.request_repaint_after(Duration::from_millis(80));
    }

    let mut do_close = false;
    ui.column()
        .fill()
        .bg_gradient(theme::hero_gradient(false))
        .items_stretch()
        .children(|ui| {
            // Minimal frameless top drag bar with accessible Close button so users are never trapped.
            ui.row()
                .w_fill()
                .h(38)
                .px(12)
                .items_center()
                .justify_end()
                .drag_window()
                .children(|ui| {
                    let close_lbl = t!("win-close").to_string();
                    if ui
                        .button(&close_lbl)
                        .icon(IconName::Close)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(&close_lbl)
                        .clicked()
                    {
                        do_close = true;
                    }
                });

            ui.column()
                .fill()
                .items_center()
                .justify_center()
                .p(28)
                .children(|ui| {
                    ui.column()
                        .w(430)
                        .p(32)
                        .gap(16)
                        .bg(pal.surface)
                        .border(1, pal.border_strong)
                        .rounded_lg()
                        .shadow_lg()
                        .items_center()
                        .children(|ui| {
                    // Ambient radial violet emblem halo
                    ui.row()
                        .w(96)
                        .h(96)
                        .bg(pal.primary.alpha(0.14))
                        .border(1, pal.primary_hover.alpha(0.28))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .children(|ui| {
                            if let Some(bmp) = brand_mark {
                                ui.image(bmp).w(68).h(68);
                            } else {
                                let glow_col = pal.primary_hover;
                                ui.canvas(80.0, 80.0).paint(move |p| {
                                    let (w, h) = p.size();
                                    p.fill_gradient(
                                        Rect::new(0.0, 0.0, w, h),
                                        w * 0.5,
                                        GradientShape::Radial,
                                        &[
                                            ColorStop::new(glow_col.alpha(0.35), 0.0),
                                            ColorStop::new(glow_col.alpha(0.0), 1.0),
                                        ],
                                    );
                                });
                            }
                        });

                    ui.column().gap(4).items_center().children(|ui| {
                        ui.title("LoneShield").font_bold();
                        ui.text(t!("app-tagline"))
                            .text_sm()
                            .text_color(pal.primary_hover);
                        ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .text_size(11)
                            .muted();
                    });

                    match state {
                        SplashState::Checking { .. } => {
                            ui.row().items_center().gap(10).children(|ui| {
                                ui.spinner();
                                ui.text(t!("splash-checking")).muted();
                            });
                            if ui.button(t!("splash-skip")).ghost().small().clicked() {
                                action = SplashAction::Skip;
                            }
                        }
                        SplashState::Offer(info) => {
                            ui.heading(t!("splash-update-title", version = info.latest.as_str()))
                                .font_semibold()
                                .text_align(Align::Center);
                            if !info.notes.trim().is_empty() {
                                ui.scroll().w_fill().h(120).children(|ui| {
                                    ui.text(&info.notes).text_sm().muted();
                                });
                            }
                            let mut skip_clicked = false;
                            let mut install_clicked = false;
                            let can_install = info.installer_url.is_some();
                            ui.row().gap(10).items_center().children(|ui| {
                                if rtl {
                                    if can_install
                                        && ui.button(t!("splash-install-now")).primary().clicked()
                                    {
                                        install_clicked = true;
                                    }
                                    if ui.button(t!("splash-skip")).outline().clicked() {
                                        skip_clicked = true;
                                    }
                                } else {
                                    if ui.button(t!("splash-skip")).outline().clicked() {
                                        skip_clicked = true;
                                    }
                                    if can_install
                                        && ui.button(t!("splash-install-now")).primary().clicked()
                                    {
                                        install_clicked = true;
                                    }
                                }
                            });
                            if install_clicked {
                                action = SplashAction::Install(info.clone());
                            } else if skip_clicked {
                                action = SplashAction::Skip;
                            }
                        }
                        SplashState::Installing { info, progress } => {
                            ui.text(t!("splash-downloading")).font_medium();
                            ui.text(format!("v{}", info.latest)).text_sm().muted();
                            ui.progress(progress.fraction().map(f64::from)).w_fill();
                            ui.request_repaint_after(Duration::from_millis(120));
                            if ui.button(t!("action-cancel")).ghost().small().clicked() {
                                progress.cancel();
                                action = SplashAction::Skip;
                            }
                        }
                        SplashState::Hidden => {}
                    }
                        });
                });
        });

    if do_close {
        ui.request_close();
    }

    action
}
