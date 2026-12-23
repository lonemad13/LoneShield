//! Reusable LoneShield v3.0 Modern Desktop Components & Custom Vector Canvas Widgets:
//! Tonal borderless wells, hairline dividers, whisper-border cards, RTL-mirrored sidebar items,
//! horizontal tab strips, Power Shield Orb, dual-series throughput sparkline, signal bars,
//! traffic split donut ring, 7-day stacked bar chart, and scannable QR canvas.

use crate::core::ConnectionState;
use crate::state::{DayTraffic, RuleAction};
use crate::ui::locale::{format_bytes, is_rtl, rtl_right_align};
use crate::ui::theme;
use cpui::{
    accesskit, t, Color, ColorStop, CursorIcon, FillRule, Font, GradientShape, IconName,
    Key, LineCap, Path, Rect, Response, Sizing, StrokeStyle, Ui,
};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Static non-scrolling full-viewport page canvas with generous breathing room.
/// Dynamic lists (Active Apps, Servers, Custom Rules, Logs) own their own internal scroll.
pub fn static_page(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.column()
        .fill()
        .px(22)
        .py(16)
        .gap(14)
        .items_stretch()
        .children(body);
}

/// Clean page header strip with bold title, subtle subtitle, and trailing action buttons.
pub fn page_banner(
    ui: &mut Ui<'_>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    actions: impl FnOnce(&mut Ui<'_>),
) {
    let title = title.into();
    let subtitle = subtitle.into();
    let rtl = is_rtl();

    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(14)
        .children(|ui| {
            let draw_titles = |ui: &mut Ui<'_>| {
                let col = ui.column().w_fill().gap(2);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    ui.heading(&title).text_size(21).font_bold();
                    if !subtitle.is_empty() {
                        let txt = ui.text(&subtitle).text_sm().muted();
                        if rtl {
                            txt.text_align(rtl_right_align(&subtitle));
                        }
                    }
                });
            };
            let draw_actions = |ui: &mut Ui<'_>| {
                ui.row().items_center().gap(8).children(actions);
            };
            if rtl {
                draw_actions(ui);
                draw_titles(ui);
            } else {
                draw_titles(ui);
                draw_actions(ui);
            }
        });
}

/// Primary architectural surface card with whisper hairline border & subtle elevation shadow.
pub fn card(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    let p = theme::palette();
    ui.column()
        .w_fill()
        .p(16)
        .gap(12)
        .bg(p.surface)
        .border(1, p.border)
        .rounded_lg()
        .shadow_sm()
        .items_stretch()
        .children(body);
}

/// Full-height stretching architectural surface card with subtle elevation shadow.
pub fn card_fill(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    let p = theme::palette();
    ui.column()
        .fill()
        .p(16)
        .gap(12)
        .bg(p.surface)
        .border(1, p.border)
        .rounded_lg()
        .shadow_sm()
        .items_stretch()
        .children(body);
}

/// Borderless tonal inset well inside a card (zero box-in-box border fatigue).
pub fn inset(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    let p = theme::palette();
    ui.column()
        .w_fill()
        .p(11)
        .gap(7)
        .bg(p.surface_elevated)
        .rounded_md()
        .items_stretch()
        .children(body);
}

/// Subtle 1px horizontal hairline divider.
pub fn hairline(ui: &mut Ui<'_>) {
    let p = theme::palette();
    ui.row().w_fill().h(1).bg(p.border).children(|_| {});
}

/// Subtle 1px vertical hairline divider for unified KPI strips and toolbars.
pub fn v_hairline(ui: &mut Ui<'_>, height: f32) {
    let p = theme::palette();
    ui.column()
        .w(1)
        .h(height)
        .bg(p.border_strong.alpha(0.65))
        .children(|_| {});
}

/// Small glowing status dot indicator (10×10).
pub fn status_dot(ui: &mut Ui<'_>, color: Color) {
    ui.canvas(10, 10).paint(move |p| {
        p.rounded(Rect::new(0.2, 0.2, 9.6, 9.6), 4.8, color.alpha(0.24));
        p.rounded(Rect::new(2.0, 2.0, 6.0, 6.0), 3.0, color);
    });
}

/// Flagship RTL-mirrored sidebar navigation row (Linear / Proton VPN style):
/// Soft violet tinted active state + crisp 3px leading accent bar + silky hover + optional trailing badge.
pub fn sidebar_nav_item(
    ui: &mut Ui<'_>,
    active: bool,
    icon: IconName,
    label: &str,
    badge: Option<(&str, Color)>,
) -> bool {
    let pal = theme::palette();
    let dark = theme::is_dark();
    let rtl = is_rtl();
    let bg = if active {
        pal.primary.alpha(if dark { 0.16 } else { 0.11 })
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    let hover_bg = if active {
        pal.primary.alpha(if dark { 0.21 } else { 0.15 })
    } else {
        pal.surface_elevated
    };
    let icon_col = if active {
        pal.primary_hover
    } else {
        pal.text_faint
    };
    let text_col = if active { pal.text } else { pal.text_secondary };

    let (_, resp) = ui
        .row()
        .w_fill()
        .h(38)
        .px(10)
        .gap(10)
        .bg(bg)
        .rounded(10)
        .items_center()
        .justify_between()
        .hover(move |s| s.bg(hover_bg))
        .children_with_response(|ui| {
            let draw_accent = |ui: &mut Ui<'_>| {
                if active {
                    ui.column()
                        .w(3)
                        .h(18)
                        .bg(pal.primary_hover)
                        .rounded(99)
                        .children(|_| {});
                } else {
                    ui.column().w(3).h(18).children(|_| {});
                }
            };
            let draw_main = |ui: &mut Ui<'_>| {
                let row = ui.row().w_fill().items_center().gap(9);
                let row = if rtl { row.justify_end() } else { row };
                row.children(|ui| {
                    if rtl {
                        let t = ui.text(label).text_color(text_col).truncate();
                        if active {
                            t.font_semibold();
                        } else {
                            t.font_medium();
                        }
                        ui.icon(icon).text_color(icon_col);
                    } else {
                        ui.icon(icon).text_color(icon_col);
                        let t = ui.text(label).text_color(text_col).truncate();
                        if active {
                            t.font_semibold();
                        } else {
                            t.font_medium();
                        }
                    }
                });
            };
            let draw_badge = |ui: &mut Ui<'_>| {
                if let Some((btxt, bcol)) = badge {
                    if btxt.is_empty() {
                        status_dot(ui, bcol);
                    } else {
                        pill(ui, btxt, bcol);
                    }
                }
            };

            if rtl {
                draw_badge(ui);
                draw_main(ui);
                draw_accent(ui);
            } else {
                draw_accent(ui);
                draw_main(ui);
                draw_badge(ui);
            }
        });

    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

pub type TabItem<T> = (T, IconName, String, Option<(String, Color)>);

/// Sleek horizontal RTL-aware pill tab bar for Tools & Settings where any status badge sits
/// cleanly INSIDE its own tab container so badges never visually drift toward neighboring tabs.
pub fn tab_bar<T: Copy + PartialEq>(
    ui: &mut Ui<'_>,
    current: &mut T,
    items: &[TabItem<T>],
) {
    let p = theme::palette();
    let dark = theme::is_dark();
    let rtl = is_rtl();
    let mut clicked_tab: Option<T> = None;

    let row = ui
        .row()
        .w_fill()
        .p(4)
        .gap(6)
        .bg(p.surface)
        .border(1, p.border)
        .rounded(12)
        .items_center();
    let row = if rtl { row.justify_end() } else { row };

    row.children(|ui| {
        let mut draw_one =
            |ui: &mut Ui<'_>, tab: T, icon: IconName, label: &str, badge: Option<&(String, Color)>| {
                let active = *current == tab;
                let bg = if active {
                    p.primary
                } else {
                    Color::hex(0x000000).alpha(0.0)
                };
                let hover_bg = if active {
                    p.primary_hover
                } else {
                    p.surface_elevated
                };
                let fg = if active {
                    Color::hex(0xFFFFFF)
                } else {
                    p.text_secondary
                };
                let icon_fg = if active {
                    Color::hex(0xFFFFFF)
                } else {
                    p.text_faint
                };

                let (_, resp) = ui
                    .row()
                    .h(30)
                    .px(11)
                    .gap(6)
                    .bg(bg)
                    .rounded(8)
                    .items_center()
                    .hover(move |s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        let draw_badge = |ui: &mut Ui<'_>| {
                            if let Some((btxt, bcol)) = badge {
                                if active {
                                    ui.row()
                                        .px(6)
                                        .py(1)
                                        .bg(Color::hex(0xFFFFFF).alpha(0.20))
                                        .rounded(999)
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(btxt)
                                                .text_size(10.5)
                                                .font_semibold()
                                                .text_color(Color::hex(0xFFFFFF));
                                        });
                                } else {
                                    ui.row()
                                        .px(6)
                                        .py(1)
                                        .bg(bcol.alpha(if dark { 0.16 } else { 0.12 }))
                                        .rounded(999)
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(btxt)
                                                .text_size(10.5)
                                                .font_semibold()
                                                .text_color(*bcol);
                                        });
                                }
                            }
                        };
                        if rtl {
                            draw_badge(ui);
                            let t = ui.text(label).text_sm().text_color(fg);
                            if active {
                                t.font_semibold();
                            } else {
                                t.font_medium();
                            }
                            ui.icon(icon).text_color(icon_fg);
                        } else {
                            ui.icon(icon).text_color(icon_fg);
                            let t = ui.text(label).text_sm().text_color(fg);
                            if active {
                                t.font_semibold();
                            } else {
                                t.font_medium();
                            }
                            draw_badge(ui);
                        }
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    clicked_tab = Some(tab);
                }
            };

        if rtl {
            for (tab, icon, label, badge) in items.iter().rev() {
                draw_one(ui, *tab, *icon, label, badge.as_ref());
            }
        } else {
            for (tab, icon, label, badge) in items {
                draw_one(ui, *tab, *icon, label, badge.as_ref());
            }
        }
    });

    if let Some(t) = clicked_tab {
        *current = t;
    }
}

/// RTL-aware labeled form field (right-aligned label in Persian, left-aligned in English).
pub fn rtl_field(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    control: impl FnOnce(&mut Ui<'_>),
) {
    let label = label.to_string();
    let rtl = is_rtl();
    ui.column().w_fill().gap(5).items_stretch().children(|ui| {
        if rtl {
            ui.text(&label)
                .text_sm()
                .muted()
                .font_medium()
                .text_align(rtl_right_align(&label));
        } else {
            ui.text(&label).text_sm().muted().font_medium();
        }
        control(ui);
    });
}

/// RTL-aware dialog footer action row (bottom-left in RTL, bottom-right in LTR).
pub fn rtl_dialog_actions(ui: &mut Ui<'_>, actions: impl FnOnce(&mut Ui<'_>)) {
    let row = ui.row().w_fill().gap(8).items_center();
    let row = if is_rtl() {
        row.justify_start()
    } else {
        row.justify_end()
    };
    row.children(actions);
}

/// Reusable warning banner prompting user to reconnect when live tunnel settings/rules diverged.
pub fn reconnect_banner(
    ui: &mut Ui<'_>,
    message: impl std::fmt::Display,
    busy: bool,
    on_reconnect: impl FnOnce(),
) {
    let p = theme::palette();
    let msg = message.to_string();
    let rtl = is_rtl();
    let mut clicked = false;

    ui.row()
        .w_fill()
        .px(14)
        .py(9)
        .bg(p.warning.alpha(if theme::is_dark() { 0.12 } else { 0.10 }))
        .border(1, p.warning.alpha(0.32))
        .rounded(12)
        .items_center()
        .justify_between()
        .gap(12)
        .children(|ui| {
            let draw_msg = |ui: &mut Ui<'_>| {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    if rtl {
                        ui.text(&msg)
                            .text_sm()
                            .font_medium()
                            .w_fill()
                            .text_align(rtl_right_align(&msg));
                        ui.icon(IconName::Warning).text_color(p.warning);
                    } else {
                        ui.icon(IconName::Warning).text_color(p.warning);
                        ui.text(&msg).text_sm().font_medium().w_fill();
                    }
                });
            };
            let mut draw_btn = |ui: &mut Ui<'_>| {
                if ui
                    .button(t!("action-reconnect"))
                    .icon(IconName::Refresh)
                    .primary()
                    .small()
                    .loading(busy)
                    .disabled(busy)
                    .clicked()
                {
                    clicked = true;
                }
            };
            if rtl {
                draw_btn(ui);
                draw_msg(ui);
            } else {
                draw_msg(ui);
                draw_btn(ui);
            }
        });

    if clicked {
        on_reconnect();
    }
}

/// RTL-aware card header row with title, optional subtitle, and trailing widget(s).
pub fn card_header(
    ui: &mut Ui<'_>,
    title: impl Into<String>,
    subtitle: Option<String>,
    trailing: impl FnOnce(&mut Ui<'_>),
) {
    let title = title.into();
    let rtl = is_rtl();
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(12)
        .children(|ui| {
            let draw_heading = |ui: &mut Ui<'_>| {
                let col = ui.column().w_fill().gap(2);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    ui.heading(&title).text_size(15).font_semibold();
                    if let Some(sub) = &subtitle {
                        let txt = ui.text(sub).text_sm().muted();
                        if rtl {
                            txt.text_align(rtl_right_align(sub));
                        }
                    }
                });
            };
            if rtl {
                ui.row().items_center().gap(8).children(trailing);
                draw_heading(ui);
            } else {
                draw_heading(ui);
                ui.row().items_center().gap(8).children(trailing);
            }
        });
}

/// RTL-aware label + control row with balanced padding.
pub fn setting_row(
    ui: &mut Ui<'_>,
    label: impl Into<String>,
    description: Option<String>,
    control: impl FnOnce(&mut Ui<'_>),
) {
    let label = label.into();
    let rtl = is_rtl();
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(14)
        .children(|ui| {
            let draw_text = |ui: &mut Ui<'_>| {
                let col = ui.column().w_fill().gap(2);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    if rtl {
                        ui.text(&label)
                            .font_medium()
                            .text_align(rtl_right_align(&label));
                    } else {
                        ui.text(&label).font_medium();
                    }
                    if let Some(d) = &description {
                        if rtl {
                            ui.text(d)
                                .text_sm()
                                .muted()
                                .text_align(rtl_right_align(d));
                        } else {
                            ui.text(d).text_sm().muted();
                        }
                    }
                });
            };
            if rtl {
                control(ui);
                draw_text(ui);
            } else {
                draw_text(ui);
                control(ui);
            }
        });
}

/// Clean borderless KPI cell used inside the unified Home Telemetry strip.
pub fn kpi_cell(
    ui: &mut Ui<'_>,
    icon: IconName,
    accent: Color,
    label: impl Into<String>,
    value: impl Into<String>,
) {
    let label = label.into();
    let value = value.into();
    let rtl = is_rtl();
    let col = ui.column().w_fill().px(3).py(2).gap(4);
    let col = if rtl { col.items_end() } else { col.items_start() };
    col.children(|ui| {
        ui.row().items_center().gap(4).children(|ui| {
            if rtl {
                ui.text(&label).text_sm().muted().truncate();
                ui.icon(icon).text_color(accent);
            } else {
                ui.icon(icon).text_color(accent);
                ui.text(&label).text_sm().muted().truncate();
            }
        });
        ui.text(&value)
            .text_size(14)
            .font_bold()
            .tabular_nums(true)
            .truncate();
    });
}

/// Sleek 4px dual-color ratio bar (Proxy Violet + Direct Sky Cyan) for Active Apps rows.
pub fn traffic_ratio_bar(ui: &mut Ui<'_>, direct: u64, proxy: u64) {
    let pal = theme::palette();
    let total = direct.saturating_add(proxy).max(1);
    let proxy_frac = (proxy as f32 / total as f32).clamp(0.0, 1.0);
    let direct_frac = (direct as f32 / total as f32).clamp(0.0, 1.0);

    ui.canvas(Sizing::FILL, 4).paint(move |p| {
        let (w, h) = p.size();
        p.rounded(Rect::new(0.0, 0.0, w, h), 2.0, pal.surface_elevated);
        let pw = w * proxy_frac;
        let dw = w * direct_frac;
        if pw > 1.0 {
            p.rounded(Rect::new(0.0, 0.0, pw, h), 2.0, pal.route_proxy);
        }
        if dw > 1.0 {
            let x = (pw + if pw > 1.0 { 2.0 } else { 0.0 }).min(w);
            let rw = (w - x).min(dw);
            if rw > 0.5 {
                p.rounded(Rect::new(x, 0.0, rw, h), 2.0, pal.route_direct);
            }
        }
    });
}

pub fn state_color(state: ConnectionState) -> Color {
    let p = theme::palette();
    match state {
        ConnectionState::Connected => p.success,
        ConnectionState::Starting
        | ConnectionState::Reconnecting
        | ConnectionState::Stopping => p.warning,
        ConnectionState::Error => p.danger,
        ConnectionState::Disconnected => p.primary_hover,
    }
}

pub fn state_label(state: ConnectionState) -> String {
    match state {
        ConnectionState::Disconnected => t!("state-disconnected").to_string(),
        ConnectionState::Starting => t!("state-starting").to_string(),
        ConnectionState::Connected => t!("state-connected").to_string(),
        ConnectionState::Reconnecting => t!("state-reconnecting").to_string(),
        ConnectionState::Stopping => t!("state-stopping").to_string(),
        ConnectionState::Error => t!("state-error").to_string(),
    }
}

pub fn action_color(action: RuleAction) -> Color {
    let p = theme::palette();
    match action {
        RuleAction::Direct => p.route_direct,
        RuleAction::Proxy => p.route_proxy,
        RuleAction::Block => p.route_block,
    }
}

pub fn action_label(action: RuleAction) -> String {
    match action {
        RuleAction::Direct => t!("rules-action-direct").to_string(),
        RuleAction::Proxy => t!("rules-action-proxy").to_string(),
        RuleAction::Block => t!("rules-action-block").to_string(),
    }
}

/// Borderless soft translucent badge with intrinsic content width (Linear/Apple style).
pub fn pill(ui: &mut Ui<'_>, text: impl Into<String>, color: Color) {
    pill_inner(ui, text.into(), color, None);
}

/// Borderless soft translucent badge with hover tooltip.
pub fn pill_with_tooltip(
    ui: &mut Ui<'_>,
    text: impl Into<String>,
    color: Color,
    tooltip: impl Into<String>,
) {
    pill_inner(ui, text.into(), color, Some(tooltip.into()));
}

fn pill_inner(ui: &mut Ui<'_>, text: String, color: Color, tooltip: Option<String>) {
    let dark = theme::is_dark();
    ui.row()
        .px(8)
        .py(2)
        .bg(color.alpha(if dark { 0.14 } else { 0.10 }))
        .rounded(999)
        .items_center()
        .children(|ui| {
            if let Some(tip) = tooltip {
                ui.text(&text)
                    .text_sm()
                    .font_medium()
                    .text_color(color)
                    .truncate()
                    .tooltip(tip);
            } else {
                ui.text(&text)
                    .text_sm()
                    .font_medium()
                    .text_color(color)
                    .truncate();
            }
        });
}

/// Interactive centerpiece **Power Shield Orb** (124×124 silky ambient breathing aura + radar
/// pulse rings + specular disc + emblem). Accessible via keyboard (`Space` / `Enter`).
pub fn power_shield_orb(
    ui: &mut Ui<'_>,
    state: ConnectionState,
    can_interact: bool,
    aria_label: &str,
    phase: f32,
) -> Response {
    let pal = theme::palette();
    let dark = theme::is_dark();
    let accent = state_color(state);
    let connected = state == ConnectionState::Connected;
    let busy = matches!(
        state,
        ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
    );
    let orb_size = 124.0;

    let mut canvas = ui
        .canvas(orb_size, orb_size)
        .rounded(999)
        .aria_role(accesskit::Role::Button)
        .aria_label(aria_label);
    if can_interact {
        canvas = canvas.focusable().keys(&[Key::Space, Key::Enter]);
    }

    let response = canvas.paint(move |p| {
        let (w, h) = p.size();
        let cx = w * 0.5;
        let cy = h * 0.5;
        let hovered = can_interact && p.response().hovered();
        let pressed = can_interact && p.response().pressed();
        let focused = can_interact && p.response().focused();
        let breathe = if connected || busy {
            (phase * TAU).sin() * 0.5 + 0.5
        } else {
            0.35
        };

        // 1. Soft breathing radial ambient glow
        let aura_alpha = if connected {
            let base = if hovered { 0.32 } else { 0.20 };
            base + breathe * 0.08
        } else if busy {
            0.20 + breathe * 0.12
        } else if hovered {
            0.26
        } else {
            0.16
        };
        p.fill_gradient(
            Rect::new(0.0, 0.0, w, h),
            w * 0.5,
            GradientShape::Radial,
            &[
                ColorStop::new(accent.alpha(aura_alpha), 0.0),
                ColorStop::new(accent.alpha(aura_alpha * 0.42), 0.56),
                ColorStop::new(accent.alpha(0.0), 1.0),
            ],
        );

        // 2. Expanding radar ripple ring while connecting / subtle breathing halo when connected
        if busy {
            let r_exp = w * (0.31 + phase.fract() * 0.17);
            let a_exp = (1.0 - phase.fract()) * 0.65;
            p.circle((cx, cy), r_exp, 1.8, accent.alpha(a_exp));
        }

        // Delicate orbital halo rings + crisp focus ring
        p.circle(
            (cx, cy),
            w * (0.43 + breathe * 0.015),
            if focused { 2.0 } else { 1.0 },
            accent.alpha(if focused {
                0.85
            } else if connected {
                0.24 + breathe * 0.16
            } else {
                0.18
            }),
        );
        p.circle(
            (cx, cy),
            w * 0.37,
            if hovered { 1.8 } else { 1.2 },
            accent.alpha(if hovered { 0.68 } else { 0.36 }),
        );

        // 3. Tactile core disc with smooth diagonal gradient
        let disc_r = if pressed {
            w * 0.29
        } else if hovered {
            w * 0.32
        } else {
            w * 0.305
        };
        let disc_rect = Rect::new(cx - disc_r, cy - disc_r, disc_r * 2.0, disc_r * 2.0);
        let (top_col, bot_col) = if connected {
            (Color::hex(0x10B981), Color::hex(0x047857))
        } else if busy {
            (Color::hex(0xFBBF24), Color::hex(0xD97706))
        } else if state == ConnectionState::Error {
            (Color::hex(0xF43F5E), Color::hex(0xBE123C))
        } else if !can_interact {
            (pal.surface_elevated, pal.surface)
        } else {
            (Color::hex(0xA45BFF), Color::hex(0x6E19D1))
        };
        p.fill_gradient(
            disc_rect,
            disc_r,
            GradientShape::Linear(145.0),
            &[ColorStop::new(top_col, 0.0), ColorStop::new(bot_col, 1.0)],
        );

        // Crisp specular highlight rim
        p.circle(
            (cx, cy),
            disc_r,
            1.4,
            if can_interact {
                Color::hex(0xFFFFFF).alpha(if dark { 0.26 } else { 0.48 })
            } else {
                pal.border_strong
            },
        );

        // 4. Center vector emblem
        let icon_sz = 30.0;
        let icon_rect = Rect::new(cx - icon_sz * 0.5, cy - icon_sz * 0.5, icon_sz, icon_sz);
        let icon_name = if connected {
            IconName::ShieldCheck
        } else {
            IconName::Power
        };
        let icon_col = if busy {
            Color::hex(0x16102B)
        } else if can_interact || connected || state == ConnectionState::Error {
            Color::hex(0xFFFFFF)
        } else {
            pal.text_faint
        };
        p.icon(icon_name, icon_rect, icon_col);
    });

    if can_interact && response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response
}

/// Real-time dual-series smooth Cubic Bezier throughput sparkline (Download Violet + Upload Emerald)
/// with glowing live endpoint dots and subtle peak scale readout.
pub fn speed_sparkline_canvas(ui: &mut Ui<'_>, down: &[u64], up: &[u64], height: f32) {
    let pal = theme::palette();
    let down_vec = down.to_vec();
    let up_vec = up.to_vec();

    ui.canvas(Sizing::FILL, height).paint(move |p| {
        let (w, h) = p.size();
        let pad_x = 12.0;
        let pad_top = 14.0;
        let pad_bot = 6.0;
        let usable_h = (h - pad_top - pad_bot).max(16.0);

        p.rounded(
            Rect::new(0.0, 0.0, w, h),
            10.0,
            pal.surface_elevated.alpha(0.65),
        );
        for i in 1..=3 {
            let gy = pad_top + usable_h * (i as f32 / 4.0);
            p.line((pad_x, gy), (w - pad_x, gy), 1.0, pal.border);
        }

        let peak_raw = down_vec
            .iter()
            .chain(up_vec.iter())
            .copied()
            .max()
            .unwrap_or(0);
        let max_val = peak_raw.max(1024);

        // Subtle peak scale marker at top-left
        if peak_raw > 0 {
            let peak_lbl = crate::ui::locale::format_speed(peak_raw);
            let font = Font::mono(10.0);
            p.text(font, (pad_x, 2.0), &peak_lbl, pal.text_faint.alpha(0.75));
        }

        let build_smooth_points = |series: &[u64]| -> Vec<(f32, f32)> {
            if series.is_empty() {
                return Vec::new();
            }
            let denom = series.len().saturating_sub(1).max(1) as f32;
            let step_x = (w - pad_x * 2.0) / denom;
            series
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let x = if series.len() == 1 {
                        w - pad_x
                    } else {
                        pad_x + i as f32 * step_x
                    };
                    let frac = (v as f32 / max_val as f32).clamp(0.0, 1.0);
                    let y = pad_top + usable_h * (1.0 - frac);
                    (x, y)
                })
                .collect()
        };

        let trace_smooth = |path: &mut Path, pts: &[(f32, f32)]| {
            for i in 1..pts.len() {
                let prev = pts[i - 1];
                let cur = pts[i];
                let mid_x = (prev.0 + cur.0) * 0.5;
                path.cubic_to(mid_x, prev.1, mid_x, cur.1, cur.0, cur.1);
            }
        };

        if !down_vec.is_empty() {
            let pts = build_smooth_points(&down_vec);
            if pts.len() >= 2 {
                let mut area = Path::default();
                let mut stroke = Path::default();
                area.move_to(pts[0].0, h - pad_bot);
                area.line_to(pts[0].0, pts[0].1);
                stroke.move_to(pts[0].0, pts[0].1);
                trace_smooth(&mut area, &pts);
                trace_smooth(&mut stroke, &pts);
                if let Some(last) = pts.last() {
                    area.line_to(last.0, h - pad_bot);
                }
                area.close();

                p.fill_path_gradient(
                    &area,
                    FillRule::NonZero,
                    GradientShape::Linear(180.0),
                    &[
                        ColorStop::new(pal.route_proxy.alpha(0.30), 0.0),
                        ColorStop::new(pal.route_proxy.alpha(0.0), 1.0),
                    ],
                    Rect::new(0.0, pad_top, w, usable_h),
                );
                p.stroke_path(
                    &stroke,
                    StrokeStyle::new(2.3).cap(LineCap::Round),
                    pal.route_proxy,
                );
            }
            if let Some(&(lx, ly)) = pts.last() {
                if peak_raw > 0 {
                    p.rounded(
                        Rect::new(lx - 5.0, ly - 5.0, 10.0, 10.0),
                        5.0,
                        pal.route_proxy.alpha(0.32),
                    );
                    p.rounded(
                        Rect::new(lx - 2.6, ly - 2.6, 5.2, 5.2),
                        2.6,
                        pal.route_proxy,
                    );
                }
            }
        }

        if !up_vec.is_empty() {
            let pts = build_smooth_points(&up_vec);
            if pts.len() >= 2 {
                let mut stroke = Path::default();
                stroke.move_to(pts[0].0, pts[0].1);
                trace_smooth(&mut stroke, &pts);
                p.stroke_path(
                    &stroke,
                    StrokeStyle::new(1.8).cap(LineCap::Round),
                    pal.success,
                );
            }
            if let Some(&(lx, ly)) = pts.last() {
                if peak_raw > 0 {
                    p.rounded(
                        Rect::new(lx - 4.0, ly - 4.0, 8.0, 8.0),
                        4.0,
                        pal.success.alpha(0.28),
                    );
                    p.rounded(
                        Rect::new(lx - 2.2, ly - 2.2, 4.4, 4.4),
                        2.2,
                        pal.success,
                    );
                }
            }
        }
    });
}

/// Crisp 4-bar cellular-style latency signal indicator.
pub fn signal_bars(ui: &mut Ui<'_>, latency: Option<Option<u64>>) {
    let pal = theme::palette();
    let (active_bars, color) = match latency {
        Some(Some(ms)) if ms < 200 => (4usize, pal.success),
        Some(Some(ms)) if ms < 350 => (3, pal.success),
        Some(Some(ms)) if ms < 800 => (2, pal.warning),
        Some(Some(_)) => (1, pal.danger),
        Some(None) => (0, pal.danger),
        None => (0, pal.text_faint),
    };
    let failed = matches!(latency, Some(None));

    ui.canvas(20, 15).paint(move |p| {
        let heights = [4.0f32, 7.0, 10.5, 14.0];
        let bar_w = 3.4f32;
        let gap = 2.0f32;
        for (i, &bh) in heights.iter().enumerate() {
            let x = i as f32 * (bar_w + gap);
            let y = 15.0 - bh;
            let col = if i < active_bars {
                color
            } else if failed {
                pal.danger.alpha(0.26)
            } else {
                pal.text_faint.alpha(0.28)
            };
            p.rounded(Rect::new(x, y, bar_w, bh), 1.4, col);
        }
    });
}

/// Circular Traffic Split Donut Ring (Direct Sky Cyan vs Proxy Violet).
pub fn split_donut_ring(ui: &mut Ui<'_>, direct_bytes: u64, proxy_bytes: u64, size: f32) {
    let pal = theme::palette();
    let total = direct_bytes.saturating_add(proxy_bytes);
    let proxy_frac = if total == 0 {
        0.0
    } else {
        (proxy_bytes as f32 / total as f32).clamp(0.0, 1.0)
    };
    let proxy_pct = (proxy_frac * 100.0).round() as u32;

    ui.canvas(size, size).paint(move |p| {
        let (w, h) = p.size();
        let center = (w * 0.5, h * 0.5);
        let radius = w * 0.38;
        let stroke_w = (w * 0.105).clamp(6.0, 8.5);
        let stroke = StrokeStyle::new(stroke_w).cap(LineCap::Round);

        p.circle(
            center,
            radius,
            stroke_w,
            if total > 0 {
                pal.route_direct
            } else {
                pal.surface_elevated
            },
        );

        if total > 0 && proxy_frac > 0.01 {
            let start = -FRAC_PI_2;
            let end = start + TAU * proxy_frac.min(0.999);
            let mut arc = Path::default();
            arc.arc(center, radius, start, end);
            p.stroke_path(&arc, stroke, pal.route_proxy);
        }

        let label = if total > 0 {
            format!("{proxy_pct}%")
        } else {
            "—".to_string()
        };
        let font = Font::ui(if size >= 72.0 { 13.5 } else { 12.0 });
        let tw = p.measure(font, &label);
        p.text(font, (center.0 - tw * 0.5, center.1 - 7.5), &label, pal.text);
    });
}

/// Stacked 7-day traffic bar chart (Direct Sky Cyan + Proxy Violet).
pub fn seven_day_chart(ui: &mut Ui<'_>, history: &[DayTraffic], height: f32) {
    let pal = theme::palette();
    let slice = if history.len() > 7 {
        &history[history.len() - 7..]
    } else {
        history
    };
    let max_total = slice
        .iter()
        .map(|d| d.direct_up + d.direct_down + d.proxy_up + d.proxy_down)
        .max()
        .unwrap_or(1)
        .max(1);

    let data: Vec<(String, u64, u64)> = slice
        .iter()
        .map(|d| {
            let label = d
                .day
                .split('-')
                .skip(1)
                .collect::<Vec<_>>()
                .join("/");
            (label, d.direct_up + d.direct_down, d.proxy_up + d.proxy_down)
        })
        .collect();

    if data.is_empty() {
        ui.text("—").text_sm().muted();
        return;
    }

    let bars = data.clone();
    ui.canvas(Sizing::FILL, height).paint(move |p| {
        let (w, h) = p.size();
        let count = bars.len().max(1);
        let slot = w / count as f32;
        let bar_w = (slot * 0.44).clamp(12.0, 28.0);
        let chart_h = (h - 4.0).max(20.0);

        for (i, (_lbl, direct, proxy)) in bars.iter().enumerate() {
            let x = i as f32 * slot + (slot - bar_w) / 2.0;
            p.rounded(
                Rect::new(x, 0.0, bar_w, chart_h),
                5.0,
                pal.surface_elevated,
            );
            let total = direct + proxy;
            if total > 0 {
                let total_h = (total as f32 / max_total as f32) * chart_h;
                let direct_h = (*direct as f32 / total as f32) * total_h;
                let proxy_h = total_h - direct_h;

                if proxy_h > 0.5 {
                    let y = chart_h - total_h;
                    p.rounded(Rect::new(x, y, bar_w, proxy_h), 5.0, pal.route_proxy);
                }
                if direct_h > 0.5 {
                    let y = chart_h - direct_h;
                    p.rounded(Rect::new(x, y, bar_w, direct_h), 5.0, pal.route_direct);
                }
            }
        }
    });

    ui.row().w_fill().justify_between().children(|ui| {
        for (lbl, direct, proxy) in &data {
            ui.text(lbl)
                .text_size(10.5)
                .muted()
                .tabular_nums(true)
                .tooltip(format!(
                    "{}: {} · {}: {}",
                    t!("dash-direct-label"),
                    format_bytes(*direct),
                    t!("dash-proxy-label"),
                    format_bytes(*proxy)
                ));
        }
    });
}

/// Renders a crisp scannable QR code on a white quiet-zone canvas using `qrcode`.
pub fn qr_code_canvas(ui: &mut Ui<'_>, payload: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::new(payload.as_bytes()) else {
        ui.text(t!("qr-payload-too-long")).text_sm().muted();
        return;
    };
    let width = code.width();
    let colors: Vec<bool> = code
        .to_colors()
        .into_iter()
        .map(|c| matches!(c, qrcode::Color::Dark))
        .collect();

    ui.canvas(size, size).paint(move |p| {
        let (w, h) = p.size();
        let side = w.min(h);
        p.rounded(Rect::new(0.0, 0.0, side, side), 12.0, Color::hex(0xFFFFFF));
        let quiet = 3usize;
        let total_mods = width + quiet * 2;
        let cell = side / total_mods as f32;
        let ink = Color::hex(0x0B0816);
        for y in 0..width {
            for x in 0..width {
                if colors[y * width + x] {
                    p.rounded(
                        Rect::new(
                            (x + quiet) as f32 * cell,
                            (y + quiet) as f32 * cell,
                            cell + 0.35,
                            cell + 0.35,
                        ),
                        0.0,
                        ink,
                    );
                }
            }
        }
    });
}
