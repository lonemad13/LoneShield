//! LoneShield design system on CPUI: colour roles, the theme and the few composed pieces every page
//! uses. Surfaces are flat (a border, no shadow) so that scrolling stays a cheap blit on CPUI's
//! CPU renderer; shadows are kept for floating layers only (menus, dialogs, toasts).

use cpui::{Color, IconName, Theme, Ui};

/// Window background and sidebar.
pub const BG: Color = Color::hex(0x0b0f14);
/// Cards.
pub const SURFACE: Color = Color::hex(0x131922);
/// Panels inside a card, inputs.
pub const INSET: Color = Color::hex(0x0e1319);
pub const MUTED: Color = Color::hex(0x1a212b);
pub const BORDER: Color = Color::hex(0x232b38);
pub const BORDER_SOFT: Color = Color::hex(0x1a202b);
pub const BORDER_STRONG: Color = Color::hex(0x34404f);
pub const TEXT: Color = Color::hex(0xe6eaf0);
pub const TEXT_MUTED: Color = Color::hex(0x8a94a6);
pub const TEXT_FAINT: Color = Color::hex(0x5a6575);

pub const GREEN: Color = Color::hex(0x10b981);
pub const GREEN_TEXT: Color = Color::hex(0x4feab0);
pub const AMBER: Color = Color::hex(0xf2b84b);
pub const RED: Color = Color::hex(0xf2495c);
/// Route: direct (blue) — never a green, so it cannot be confused with "connected".
pub const DIRECT: Color = Color::hex(0x4c8dff);
/// Route: through the proxy (the logo's orange).
pub const PROXY: Color = Color::hex(0xf2984a);
/// Route: a program that uses both.
pub const MIXED: Color = Color::hex(0xb9a3f5);

pub fn theme() -> Theme {
    Theme {
        background: BG,
        foreground: TEXT,
        surface: SURFACE,
        muted: MUTED,
        muted_foreground: TEXT_MUTED,
        border: BORDER,
        border_strong: BORDER_STRONG,
        accent: GREEN,
        accent_hover: Color::hex(0x15c78d),
        accent_active: Color::hex(0x0d9468),
        accent_foreground: Color::hex(0x06201a),
        secondary: Color::hex(0x232b36),
        secondary_foreground: TEXT,
        danger: RED,
        danger_hover: Color::hex(0xf4606f),
        danger_active: Color::hex(0xd83a4c),
        danger_foreground: Color::hex(0xffffff),
        success: GREEN,
        success_foreground: Color::hex(0x06201a),
        warning: AMBER,
        warning_foreground: Color::hex(0x2a1d05),
        ring: DIRECT,
        shadow: Color::hex(0x02060c).alpha(0.45),
        scrim: Color::hex(0x05080d).alpha(0.6),
        tooltip: Color::hex(0x20262f),
        tooltip_foreground: TEXT,
        selection: GREEN.alpha(0.16),
        radius_sm: 4.0,
        radius: 8.0,
        radius_lg: 12.0,
        motion: 0.12,
        ..Theme::dark()
    }
}

/// Width of the sidebar, including its border.
pub const SIDEBAR_W: f32 = 232.0;
/// Horizontal padding of a page.
pub const PAGE_PX: f32 = 32.0;
/// How far a scroll area reaches past its clip, which hides CPUI's overlay scrollbar while the
/// wheel, keyboard and touch still scroll the page.
const BAR_HIDE: f32 = 14.0;

/// A page: a vertical scroll area without a visible scrollbar.
pub fn page(ui: &mut Ui<'_>, gap: f32, f: impl FnOnce(&mut Ui<'_>)) {
    let width = (ui.window_size().0 - SIDEBAR_W).max(200.0);
    ui.row().fill().overflow_hidden().children(|ui| {
        ui.scroll()
            .w(width + BAR_HIDE)
            .h_fill()
            .pl(PAGE_PX)
            .pr(PAGE_PX + BAR_HIDE)
            .pt(30)
            .pb(32)
            .gap(gap)
            .children(f);
    });
}

/// Width available to content inside [`page`].
pub fn content_width(ui: &Ui<'_>) -> f32 {
    (ui.window_size().0 - SIDEBAR_W - 2.0 * PAGE_PX).max(200.0)
}

/// Same idea for a list or other scroll area of known width: wraps it so its bar is clipped.
pub fn hidden_bar(ui: &mut Ui<'_>, f: impl FnOnce(&mut Ui<'_>, f32)) {
    ui.row().fill().overflow_hidden().children(|ui| f(ui, BAR_HIDE));
}

/// Page title and description, with actions on the right.
pub fn header(ui: &mut Ui<'_>, title: &str, description: &str, actions: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().gap(16).items_center().children(|ui| {
        ui.column().w_fill().gap(4).children(|ui| {
            if let Some(c) = super::nav::crumb() {
                ui.text(c).text_sm().text_color(TEXT_FAINT);
            }
            ui.text(title).text_size(26).font_extrabold();
            ui.text(description).text_color(TEXT_MUTED);
        });
        ui.row().gap(8).items_center().children(|ui| actions(ui));
    });
}

/// A card: flat surface, border, large radius, no shadow.
pub fn panel<'u, 'a>(ui: &'u mut Ui<'a>) -> cpui::Container<'u, 'a> {
    ui.column().w_fill().p(20).gap(12).bg(SURFACE).border(1, BORDER).rounded(14)
}

/// A recessed panel inside a card.
pub fn inset<'u, 'a>(ui: &'u mut Ui<'a>) -> cpui::Container<'u, 'a> {
    ui.column().w_fill().px(16).py(14).gap(10).bg(INSET).border(1, BORDER).rounded(10)
}

/// Card heading with an optional note on the right.
pub fn card_title(ui: &mut Ui<'_>, title: &str, note: Option<&str>) {
    ui.row().w_fill().items_center().justify_between().children(|ui| {
        ui.text(title).text_size(16).font_bold();
        if let Some(n) = note {
            ui.text(n).text_sm().text_color(TEXT_MUTED);
        }
    });
}

/// A tinted pill in `color`.
pub fn tag(ui: &mut Ui<'_>, text: &str, color: Color) {
    ui.row().px(8).h(20).items_center().bg(color.alpha(0.15)).rounded(5).children(|ui| {
        ui.text(text).text_sm().font_semibold().text_color(color);
    });
}

/// A neutral pill.
pub fn tag_neutral(ui: &mut Ui<'_>, text: &str) {
    ui.row().px(8).h(20).items_center().bg(MUTED).rounded(5).children(|ui| {
        ui.text(text).text_sm().font_semibold().text_color(TEXT_MUTED);
    });
}

pub fn route_color(route: &str) -> Color {
    match route {
        "DIRECT" => DIRECT,
        "PROXY" => PROXY,
        "LOCAL" => super::map::LOCAL,
        _ => MIXED,
    }
}

/// "Direct", "Proxy" or "Mixed" in the route's colour.
pub fn route_tag(ui: &mut Ui<'_>, route: &str) {
    let label = match route {
        "DIRECT" => "Direct",
        "PROXY" => "Proxy",
        "MIXED" => "Mixed",
        "LOCAL" => "Local",
        other => other,
    };
    tag(ui, label, route_color(route));
}

/// A small filled circle.
pub fn dot(ui: &mut Ui<'_>, color: Color, size: f32) {
    ui.row().w(size).h(size).rounded(size).bg(color).children(|_| {});
}

/// A rounded square holding an icon tinted with `color`.
pub fn icon_tile(ui: &mut Ui<'_>, icon: IconName, color: Color, size: f32) {
    ui.row().w(size).h(size).rounded(size * 0.3).bg(color.alpha(0.14)).center().children(|ui| {
        ui.icon(icon).size(size * 0.5).text_color(color);
    });
}

/// A stat card: tinted icon, label and a large value with its unit.
pub fn stat(ui: &mut Ui<'_>, icon: IconName, color: Color, label: &str, value: &str, unit: &str, mono: bool) {
    ui.column().w_fill().p(18).gap(10).bg(SURFACE).border(1, BORDER).rounded(14).children(|ui| {
        icon_tile(ui, icon, color, 34.0);
        ui.text(label).text_sm().text_color(TEXT_MUTED);
        ui.row().h(34).gap(4).items_baseline().children(|ui| {
            if mono {
                ui.text(value).mono().text_size(18).font_bold();
            } else {
                ui.text(value).text_size(28).font_extrabold();
            }
            if !unit.is_empty() {
                ui.text(unit).text_color(TEXT_MUTED);
            }
        });
    });
}

/// The height of a table that shows all `rows` without scrolling.
pub fn table_height(ui: &Ui<'_>, rows: usize) -> f32 {
    (rows + 1) as f32 * ui.theme().row_height + 3.0
}

/// A muted line of help text.
pub fn hint(ui: &mut Ui<'_>, text: impl std::fmt::Display) {
    ui.text(text).text_sm().text_color(TEXT_MUTED);
}
