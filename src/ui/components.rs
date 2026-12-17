//! Reusable LoneShield v2.0 Bento components & custom vector Canvas widgets
//! (Interactive Power Shield Orb, Dual-Series Speed Sparkline, Signal Strength Bars,
//! Traffic Split Donut Ring, QR Canvas, and RTL-aware Bento cards).

use crate::core::ConnectionState;
use crate::state::{DayTraffic, RuleAction};
use crate::ui::locale::{format_bytes, is_rtl};
use crate::ui::theme;
use cpui::{
    t, Color, ColorStop, CursorIcon, FillRule, Font, GradientShape, IconName, LineCap, Path, Rect,
    Response, Sizing, StrokeStyle, Ui,
};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Scrollable padded main canvas with clean horizontal breathing room.
pub fn page_container(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.scroll().fill().children(|ui| {
        ui.column()
            .w_fill()
            .px(26)
            .py(20)
            .gap(16)
            .items_stretch()
            .children(body);
    });
}

/// Compact section intro strip (used on inner tabs like Servers, Rules, Tools, Settings).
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
        .gap(16)
        .children(|ui| {
            let draw_titles = |ui: &mut Ui<'_>| {
                let col = ui.column().w_fill().gap(3);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    ui.title(&title).font_bold();
                    if !subtitle.is_empty() {
                        ui.text(&subtitle).text_sm().muted();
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

/// Primary Bento surface card with subtle elevated hairline border.
pub fn card(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    let p = theme::palette();
    ui.column()
        .w_fill()
        .p(18)
        .gap(12)
        .bg(p.surface)
        .border(1, p.border)
        .rounded_lg()
        .items_stretch()
        .children(body);
}

/// Inset tile container inside a Bento card.
pub fn inset(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    let p = theme::palette();
    ui.column()
        .w_fill()
        .p(12)
        .gap(8)
        .bg(p.surface_elevated)
        .border(1, p.border)
        .rounded_md()
        .items_stretch()
        .children(body);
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
                    ui.heading(&title).font_semibold();
                    if let Some(sub) = &subtitle {
                        ui.text(sub).text_sm().muted();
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

/// RTL-aware label + control row.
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
        .gap(16)
        .children(|ui| {
            let draw_text = |ui: &mut Ui<'_>| {
                let col = ui.column().w_fill().gap(2);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    ui.text(&label).font_medium();
                    if let Some(d) = &description {
                        ui.text(d).text_sm().muted();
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

/// Compact KPI badge used inside the Home Telemetry card.
pub fn mini_kpi(
    ui: &mut Ui<'_>,
    icon: IconName,
    accent: Color,
    label: impl Into<String>,
    value: impl Into<String>,
) {
    let label = label.into();
    let value = value.into();
    let p = theme::palette();
    let rtl = is_rtl();
    let col = ui
        .column()
        .w_fill()
        .px(12)
        .py(10)
        .gap(4)
        .bg(p.surface_elevated)
        .border(1, p.border)
        .rounded_md();
    let col = if rtl { col.items_end() } else { col.items_start() };
    col.children(|ui| {
        ui.row().items_center().gap(6).children(|ui| {
            if rtl {
                ui.text(&label).text_sm().muted();
                ui.icon(icon).text_color(accent);
            } else {
                ui.icon(icon).text_color(accent);
                ui.text(&label).text_sm().muted();
            }
        });
        ui.text(&value)
            .text_size(16)
            .font_bold()
            .tabular_nums(true);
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

/// Color-coded pill badge.
pub fn pill(ui: &mut Ui<'_>, text: impl Into<String>, color: Color) {
    let text = text.into();
    ui.row()
        .px(9)
        .py(3)
        .bg(color.alpha(0.14))
        .border(1, color.alpha(0.40))
        .rounded(999)
        .items_center()
        .children(|ui| {
            ui.text(&text).text_sm().font_medium().text_color(color);
        });
}

/// Interactive centerpiece **Power Shield Orb** (176×176 tactile radial glow + orbital rings + shield/power emblem).
/// Clicking directly connects or disconnects the tunnel!
pub fn power_shield_orb(
    ui: &mut Ui<'_>,
    state: ConnectionState,
    can_interact: bool,
    aria_label: &str,
) -> Response {
    let pal = theme::palette();
    let dark = theme::is_dark();
    let accent = state_color(state);
    let connected = state == ConnectionState::Connected;
    let busy = matches!(
        state,
        ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
    );
    let orb_size = 176.0;

    let response = ui
        .canvas(orb_size, orb_size)
        .focusable()
        .rounded(999)
        .aria_label(aria_label)
        .paint(move |p| {
            let (w, h) = p.size();
            let cx = w * 0.5;
            let cy = h * 0.5;
            let hovered = can_interact && p.response().hovered();
            let pressed = can_interact && p.response().pressed();

            // 1. Soft radial aura glow
            let aura_alpha = if connected {
                if hovered { 0.34 } else { 0.25 }
            } else if hovered {
                0.28
            } else {
                0.18
            };
            p.fill_gradient(
                Rect::new(0.0, 0.0, w, h),
                w * 0.5,
                GradientShape::Radial,
                &[
                    ColorStop::new(accent.alpha(aura_alpha), 0.0),
                    ColorStop::new(accent.alpha(aura_alpha * 0.45), 0.55),
                    ColorStop::new(accent.alpha(0.0), 1.0),
                ],
            );

            // 2. Subtle outer orbital rings
            p.circle((cx, cy), w * 0.44, 1.2, accent.alpha(if connected { 0.38 } else { 0.22 }));
            p.circle(
                (cx, cy),
                w * 0.37,
                if hovered { 2.0 } else { 1.4 },
                accent.alpha(if hovered { 0.72 } else { 0.42 }),
            );

            // 3. Tactile core disc with smooth diagonal gradient
            let disc_r = if pressed { w * 0.295 } else if hovered { w * 0.315 } else { w * 0.305 };
            let disc_rect = Rect::new(cx - disc_r, cy - disc_r, disc_r * 2.0, disc_r * 2.0);
            let (top_col, bot_col) = if connected {
                (Color::hex(0x34D399), Color::hex(0x059669))
            } else if busy {
                (Color::hex(0xFBBF24), Color::hex(0xD97706))
            } else if state == ConnectionState::Error {
                (Color::hex(0xFB7185), Color::hex(0xE11D48))
            } else if !can_interact {
                (pal.surface_elevated, pal.surface)
            } else {
                (Color::hex(0xA855F7), Color::hex(0x6D00C7))
            };
            p.fill_gradient(
                disc_rect,
                disc_r,
                GradientShape::Linear(145.0),
                &[ColorStop::new(top_col, 0.0), ColorStop::new(bot_col, 1.0)],
            );

            // Crisp specular rim on core disc
            p.circle(
                (cx, cy),
                disc_r,
                1.5,
                if can_interact {
                    Color::hex(0xFFFFFF).alpha(if dark { 0.26 } else { 0.48 })
                } else {
                    pal.border_strong
                },
            );

            // 4. Center vector icon
            let icon_sz = 40.0;
            let icon_rect = Rect::new(cx - icon_sz * 0.5, cy - icon_sz * 0.5, icon_sz, icon_sz);
            let icon_name = if connected {
                IconName::ShieldCheck
            } else {
                IconName::Power
            };
            let icon_col = if can_interact || connected || busy || state == ConnectionState::Error {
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

/// Real-time dual-series area & line throughput sparkline (Download Violet + Upload Emerald).
pub fn speed_sparkline_canvas(ui: &mut Ui<'_>, down: &[u64], up: &[u64]) {
    let pal = theme::palette();
    let down_vec = down.to_vec();
    let up_vec = up.to_vec();

    ui.canvas(Sizing::FILL, 108).paint(move |p| {
        let (w, h) = p.size();
        let pad_top = 8.0;
        let pad_bot = 6.0;
        let usable_h = (h - pad_top - pad_bot).max(12.0);

        // Subtle chart container + 3 horizontal guide lines
        p.rounded(Rect::new(0.0, 0.0, w, h), 10.0, pal.surface_elevated);
        for i in 1..=3 {
            let gy = pad_top + usable_h * (i as f32 / 4.0);
            p.line((8.0, gy), (w - 8.0, gy), 1.0, pal.border.alpha(0.55));
        }

        let max_val = down_vec
            .iter()
            .chain(up_vec.iter())
            .copied()
            .max()
            .unwrap_or(0)
            .max(1024); // at least 1 KB/s scale so idle stays flat at bottom

        let n = down_vec.len().max(2);
        let step_x = (w - 16.0) / (n - 1) as f32;

        // Draw Download filled gradient area + crisp violet stroke
        if down_vec.len() >= 2 {
            let mut area = Path::default();
            let mut stroke = Path::default();
            for (i, &v) in down_vec.iter().enumerate() {
                let x = 8.0 + i as f32 * step_x;
                let frac = (v as f32 / max_val as f32).clamp(0.0, 1.0);
                let y = pad_top + usable_h * (1.0 - frac);
                if i == 0 {
                    area.move_to(x, h - pad_bot);
                    area.line_to(x, y);
                    stroke.move_to(x, y);
                } else {
                    area.line_to(x, y);
                    stroke.line_to(x, y);
                }
                if i + 1 == down_vec.len() {
                    area.line_to(x, h - pad_bot);
                }
            }
            area.close();
            p.fill_path_gradient(
                &area,
                FillRule::NonZero,
                GradientShape::Linear(180.0),
                &[
                    ColorStop::new(pal.route_proxy.alpha(0.32), 0.0),
                    ColorStop::new(pal.route_proxy.alpha(0.02), 1.0),
                ],
                Rect::new(0.0, pad_top, w, usable_h),
            );
            p.stroke_path(
                &stroke,
                StrokeStyle::new(2.2).cap(LineCap::Round),
                pal.route_proxy,
            );
        }

        // Draw Upload crisp emerald line
        if up_vec.len() >= 2 {
            let mut stroke = Path::default();
            for (i, &v) in up_vec.iter().enumerate() {
                let x = 8.0 + i as f32 * step_x;
                let frac = (v as f32 / max_val as f32).clamp(0.0, 1.0);
                let y = pad_top + usable_h * (1.0 - frac);
                if i == 0 {
                    stroke.move_to(x, y);
                } else {
                    stroke.line_to(x, y);
                }
            }
            p.stroke_path(
                &stroke,
                StrokeStyle::new(1.8).cap(LineCap::Round),
                pal.success,
            );
        }
    });
}

/// Crisp 4-bar cellular-style latency signal indicator for visual Server Cards.
pub fn signal_bars(ui: &mut Ui<'_>, latency: Option<Option<u64>>) {
    let pal = theme::palette();
    let (active_bars, color) = match latency {
        Some(Some(ms)) if ms < 130 => (4usize, pal.success),
        Some(Some(ms)) if ms < 240 => (3, pal.success),
        Some(Some(ms)) if ms < 420 => (2, pal.warning),
        Some(Some(_)) => (1, pal.danger),
        Some(None) => (0, pal.danger),
        None => (0, pal.text_faint),
    };
    let failed = matches!(latency, Some(None));

    ui.canvas(22, 16).paint(move |p| {
        let heights = [4.0f32, 7.5, 11.0, 15.0];
        let bar_w = 3.6f32;
        let gap = 2.2f32;
        for (i, &bh) in heights.iter().enumerate() {
            let x = i as f32 * (bar_w + gap);
            let y = 16.0 - bh;
            let col = if i < active_bars {
                color
            } else if failed {
                pal.danger.alpha(0.28)
            } else {
                pal.border_strong.alpha(0.55)
            };
            p.rounded(Rect::new(x, y, bar_w, bh), 1.5, col);
        }
    });
}

/// Circular Traffic Split Donut Ring (Direct Sky Cyan vs Proxy Violet).
pub fn split_donut_ring(ui: &mut Ui<'_>, direct_bytes: u64, proxy_bytes: u64) {
    let pal = theme::palette();
    let total = direct_bytes.saturating_add(proxy_bytes);
    let proxy_frac = if total == 0 {
        0.0
    } else {
        (proxy_bytes as f32 / total as f32).clamp(0.0, 1.0)
    };
    let proxy_pct = (proxy_frac * 100.0).round() as u32;

    ui.canvas(84, 84).paint(move |p| {
        let (w, h) = p.size();
        let center = (w * 0.5, h * 0.5);
        let radius = w * 0.38;
        let stroke = StrokeStyle::new(8.5).cap(LineCap::Round);

        // Background track (Direct color when active, muted when 0)
        p.circle(
            center,
            radius,
            8.5,
            if total > 0 {
                pal.route_direct
            } else {
                pal.surface_elevated
            },
        );

        // Proxy arc overlay
        if total > 0 && proxy_frac > 0.01 {
            let start = -FRAC_PI_2;
            let end = start + TAU * proxy_frac.min(0.999);
            let mut arc = Path::default();
            arc.arc(center, radius, start, end);
            p.stroke_path(&arc, stroke, pal.route_proxy);
        }

        // Center percentage text
        let label = if total > 0 {
            format!("{proxy_pct}%")
        } else {
            "—".to_string()
        };
        let font = Font::ui(14.0);
        let tw = p.measure(font, &label);
        p.text(font, (center.0 - tw * 0.5, center.1 - 8.5), &label, pal.text);
    });
}

/// Stacked 7-day traffic bar chart (Direct in Sky Blue + Proxy in Violet).
pub fn seven_day_chart(ui: &mut Ui<'_>, history: &[DayTraffic]) {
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
    ui.canvas(Sizing::FILL, 96).paint(move |p| {
        let (w, h) = p.size();
        let count = bars.len().max(1);
        let slot = w / count as f32;
        let bar_w = (slot * 0.48).clamp(12.0, 34.0);
        let chart_h = (h - 6.0).max(20.0);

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
                .text_sm()
                .muted()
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
        ui.text("QR payload too long").text_sm().muted();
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
        if total_mods == 0 {
            return;
        }
        let cell = side / total_mods as f32;
        let dark = Color::hex(0x0F172A);
        for y in 0..width {
            for x in 0..width {
                if colors[y * width + x] {
                    let rx = (x + quiet) as f32 * cell;
                    let ry = (y + quiet) as f32 * cell;
                    p.rect(Rect::new(rx, ry, cell + 0.35, cell + 0.35), dark);
                }
            }
        }
    });
}
