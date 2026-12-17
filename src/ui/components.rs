//! Reusable RTL-aware LoneShield UI components built on CPUI 0.3.0.

use crate::core::ConnectionState;
use crate::state::{DayTraffic, Language, RuleAction};
use crate::ui::locale::{format_bytes, is_rtl};
use crate::ui::theme;
use cpui::{t, Color, IconName, Rect, Sizing, Ui};

/// Scrollable padded page wrapper with consistent vertical rhythm.
pub fn page_container(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.scroll().fill().children(|ui| {
        ui.column()
            .w_fill()
            .p(24)
            .gap(18)
            .items_stretch()
            .children(body);
    });
}

/// Top page header with title, subtitle, optional action buttons, and EN/FA language switcher.
/// Automatically mirrors alignment and action placement in Persian RTL mode.
pub fn page_header(
    ui: &mut Ui<'_>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    lang: Language,
    on_toggle_lang: &mut bool,
    actions: impl FnOnce(&mut Ui<'_>),
) {
    let title = title.into();
    let subtitle = subtitle.into();
    let rtl = is_rtl();
    let lang_label = match lang {
        Language::En => "فارسی",
        Language::Fa => "EN",
    };

    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(16)
        .children(|ui| {
            let draw_titles = |ui: &mut Ui<'_>| {
                let col = ui.column().w_fill().gap(4);
                let col = if rtl { col.items_end() } else { col.items_start() };
                col.children(|ui| {
                    ui.title(&title).font_bold();
                    if !subtitle.is_empty() {
                        ui.text(&subtitle).text_sm().muted();
                    }
                });
            };

            let draw_controls = |ui: &mut Ui<'_>| {
                ui.row().items_center().gap(8).children(|ui| {
                    actions(ui);
                    if ui
                        .button(lang_label)
                        .icon(IconName::Globe)
                        .outline()
                        .small()
                        .tooltip(t!("lang-switch-tooltip"))
                        .clicked()
                    {
                        *on_toggle_lang = true;
                    }
                });
            };

            if rtl {
                draw_controls(ui);
                draw_titles(ui);
            } else {
                draw_titles(ui);
                draw_controls(ui);
            }
        });
}

/// Standard styled LoneShield surface card.
pub fn card(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.column()
        .w_fill()
        .p(18)
        .gap(12)
        .bg(theme::SURFACE)
        .border(1, theme::BORDER)
        .rounded_lg()
        .items_stretch()
        .children(body);
}

/// Elevated inset container for inner grouped panels.
pub fn inset(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.column()
        .w_fill()
        .p(12)
        .gap(8)
        .bg(theme::SURFACE_ELEVATED)
        .border(1, theme::BORDER)
        .rounded_md()
        .items_stretch()
        .children(body);
}

/// RTL-aware card title row with optional trailing/leading widget.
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

/// RTL-aware key/control setting row.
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

/// Compact metric card with icon accent and tabular numerals.
pub fn stat_card(
    ui: &mut Ui<'_>,
    icon: IconName,
    accent: Color,
    label: impl Into<String>,
    value: impl Into<String>,
) {
    let label = label.into();
    let value = value.into();
    let rtl = is_rtl();
    let col = ui
        .column()
        .p(14)
        .gap(8)
        .bg(theme::SURFACE)
        .border(1, theme::BORDER)
        .rounded_lg();
    let col = if rtl { col.items_end() } else { col.items_start() };
    col.children(|ui| {
            ui.row().items_center().gap(8).children(|ui| {
                if !rtl {
                    ui.icon(icon).text_color(accent);
                    ui.text(&label).text_sm().muted();
                } else {
                    ui.text(&label).text_sm().muted();
                    ui.icon(icon).text_color(accent);
                }
            });
            ui.heading(&value).font_bold().tabular_nums(true);
        });
}

pub fn state_color(state: ConnectionState) -> Color {
    match state {
        ConnectionState::Connected => theme::SUCCESS,
        ConnectionState::Starting
        | ConnectionState::Reconnecting
        | ConnectionState::Stopping => theme::WARNING,
        ConnectionState::Error => theme::DANGER,
        ConnectionState::Disconnected => theme::TEXT_FAINT,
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
    match action {
        RuleAction::Direct => theme::ROUTE_DIRECT,
        RuleAction::Proxy => theme::ROUTE_PROXY,
        RuleAction::Block => theme::ROUTE_BLOCK,
    }
}

pub fn action_label(action: RuleAction) -> String {
    match action {
        RuleAction::Direct => t!("rules-action-direct").to_string(),
        RuleAction::Proxy => t!("rules-action-proxy").to_string(),
        RuleAction::Block => t!("rules-action-block").to_string(),
    }
}

/// Color-coded pill tag.
pub fn pill(ui: &mut Ui<'_>, text: impl Into<String>, color: Color) {
    let text = text.into();
    ui.row()
        .px(8)
        .py(3)
        .bg(color.alpha(0.16))
        .border(1, color.alpha(0.45))
        .rounded(999)
        .items_center()
        .children(|ui| {
            ui.text(&text).text_sm().font_medium().text_color(color);
        });
}

/// Visual horizontal split bar comparing Direct vs Proxy traffic.
pub fn routing_split_bar(ui: &mut Ui<'_>, direct_bytes: u64, proxy_bytes: u64) {
    let total = direct_bytes.saturating_add(proxy_bytes);
    let direct_frac = if total == 0 {
        0.5
    } else {
        (direct_bytes as f32 / total as f32).clamp(0.0, 1.0)
    };
    let direct_pct = if total == 0 {
        0
    } else {
        (direct_frac * 100.0).round() as u32
    };
    let proxy_pct = if total == 0 {
        0
    } else {
        100u32.saturating_sub(direct_pct)
    };

    ui.canvas(Sizing::FILL, 12).paint(|p| {
        let (w, h) = p.size();
        p.rounded(Rect::new(0.0, 0.0, w, h), h / 2.0, theme::SURFACE_ELEVATED);
        if total > 0 {
            let dw = (w * direct_frac).max(if direct_bytes > 0 { 6.0 } else { 0.0 });
            if dw > 0.0 {
                p.rounded(Rect::new(0.0, 0.0, dw, h), h / 2.0, theme::ROUTE_DIRECT);
            }
            let px = dw;
            let pw = (w - px).max(0.0);
            if pw > 0.0 {
                p.rounded(Rect::new(px, 0.0, pw, h), h / 2.0, theme::ROUTE_PROXY);
            }
        }
    });

    ui.row()
        .w_fill()
        .justify_between()
        .items_center()
        .children(|ui| {
            pill(
                ui,
                format!(
                    "{}: {} ({direct_pct}%)",
                    t!("dash-direct-label"),
                    format_bytes(direct_bytes)
                ),
                theme::ROUTE_DIRECT,
            );
            pill(
                ui,
                format!(
                    "{}: {} ({proxy_pct}%)",
                    t!("dash-proxy-label"),
                    format_bytes(proxy_bytes)
                ),
                theme::ROUTE_PROXY,
            );
        });
}

/// Stacked 7-day traffic bar chart (Direct in Sky Blue + Proxy in Violet).
pub fn seven_day_chart(ui: &mut Ui<'_>, history: &[DayTraffic]) {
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
    ui.canvas(Sizing::FILL, 110).paint(move |p| {
        let (w, h) = p.size();
        let count = bars.len().max(1);
        let slot = w / count as f32;
        let bar_w = (slot * 0.52).clamp(14.0, 44.0);
        let chart_h = (h - 22.0).max(20.0);

        for (i, (_lbl, direct, proxy)) in bars.iter().enumerate() {
            let x = i as f32 * slot + (slot - bar_w) / 2.0;
            p.rounded(
                Rect::new(x, 0.0, bar_w, chart_h),
                4.0,
                theme::SURFACE_ELEVATED,
            );
            let total = direct + proxy;
            if total > 0 {
                let total_h = (total as f32 / max_total as f32) * chart_h;
                let direct_h = (*direct as f32 / total as f32) * total_h;
                let proxy_h = total_h - direct_h;

                if proxy_h > 0.5 {
                    let y = chart_h - total_h;
                    p.rounded(Rect::new(x, y, bar_w, proxy_h), 4.0, theme::ROUTE_PROXY);
                }
                if direct_h > 0.5 {
                    let y = chart_h - direct_h;
                    p.rounded(Rect::new(x, y, bar_w, direct_h), 4.0, theme::ROUTE_DIRECT);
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
        p.rounded(Rect::new(0.0, 0.0, side, side), 10.0, Color::hex(0xFFFFFF));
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
                    // Slight 0.35px overlap avoids hairline anti-aliasing seams on fractional scales
                    p.rect(Rect::new(rx, ry, cell + 0.35, cell + 0.35), dark);
                }
            }
        }
    });
}
