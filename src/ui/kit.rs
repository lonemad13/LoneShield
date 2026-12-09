//! LoneShield design system on CPUI: colour roles, the theme and the few composed pieces every page
//! uses. Surfaces are flat (a border, no shadow) so that scrolling stays a cheap blit on CPUI's
//! CPU renderer; shadows are kept for floating layers only (menus, dialogs, toasts).

use cpui::{Color, IconName, Theme, Ui};
use super::i18n::{self, tr_dynamic};

/// Brand colors sampled from the LoneShield shield mark.
pub const BRAND: Color = Color::hex(0x922dff);
pub const BRAND_LIGHT: Color = Color::hex(0xc15cff);
pub const BRAND_DEEP: Color = Color::hex(0x4c168c);
pub const SILVER: Color = Color::hex(0xd9d4e2);

/// Window background and sidebar: near-black with a slight violet cast.
pub const BG: Color = Color::hex(0x09070f);
/// Main cards.
pub const SURFACE: Color = Color::hex(0x13101b);
/// Panels inside a card, inputs.
pub const INSET: Color = Color::hex(0x0d0a13);
pub const MUTED: Color = Color::hex(0x201a2a);
pub const BORDER: Color = Color::hex(0x2a2237);
pub const BORDER_SOFT: Color = Color::hex(0x1d1727);
pub const BORDER_STRONG: Color = Color::hex(0x49365f);
pub const TEXT: Color = Color::hex(0xf4f1f8);
pub const TEXT_MUTED: Color = Color::hex(0xa79eb5);
pub const TEXT_FAINT: Color = Color::hex(0x756b83);

pub const GREEN: Color = Color::hex(0x39d6a0);
pub const GREEN_TEXT: Color = Color::hex(0x69edbb);
pub const AMBER: Color = Color::hex(0xffc15c);
pub const RED: Color = Color::hex(0xff5d78);
/// Route: direct traffic, kept cool-toned so it remains distinct from connected status.
pub const DIRECT: Color = Color::hex(0x79aaff);
/// Route: through the proxy, aligned with the brand's purple shield.
pub const PROXY: Color = BRAND_LIGHT;
/// Route: a program that uses both.
pub const MIXED: Color = Color::hex(0xe1b4ff);

pub fn theme() -> Theme {
    Theme {
        background: BG,
        foreground: TEXT,
        surface: SURFACE,
        muted: MUTED,
        muted_foreground: TEXT_MUTED,
        border: BORDER,
        border_strong: BORDER_STRONG,
        accent: BRAND,
        accent_hover: Color::hex(0xa94cff),
        accent_active: BRAND_DEEP,
        accent_foreground: Color::hex(0xffffff),
        secondary: Color::hex(0x261d34),
        secondary_foreground: TEXT,
        danger: RED,
        danger_hover: Color::hex(0xf4606f),
        danger_active: Color::hex(0xd83a4c),
        danger_foreground: Color::hex(0xffffff),
        success: GREEN,
        success_foreground: Color::hex(0x06201a),
        warning: AMBER,
        warning_foreground: Color::hex(0x2a1d05),
        ring: BRAND_LIGHT,
        shadow: Color::hex(0x02060c).alpha(0.45),
        scrim: Color::hex(0x05080d).alpha(0.6),
        tooltip: Color::hex(0x241b31),
        tooltip_foreground: TEXT,
        selection: BRAND.alpha(0.2),
        radius_sm: 7.0,
        radius: 11.0,
        radius_lg: 17.0,
        motion: 0.12,
        ..Theme::dark()
    }
}

/// Width of the sidebar, including its border.
pub const SIDEBAR_W: f32 = 248.0;
/// Horizontal padding of a page.
pub const PAGE_PX: f32 = 36.0;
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
            .pt(34)
            .pb(40)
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
    let persian = i18n::is_persian();
    let align = if persian { cpui::Align::End } else { cpui::Align::Start };
    ui.row().w_fill().gap(16).items_center().children(|ui| {
        if persian {
            header_actions(ui, actions);
            header_title(ui, title, description, align);
        } else {
            header_title(ui, title, description, align);
            header_actions(ui, actions);
        }
    });
}

fn header_title(ui: &mut Ui<'_>, title: &str, description: &str, align: cpui::Align) {
    ui.column().w_fill().gap(4).children(|ui| {
        if let Some(c) = super::nav::crumb() {
            ui.text(tr_dynamic(&c)).w_fill().text_align(align).text_sm().text_color(TEXT_FAINT);
        }
        ui.text(tr_dynamic(title)).w_fill().text_align(align).text_size(29).font_extrabold();
        ui.text(tr_dynamic(description)).w_fill().text_align(align).text_color(TEXT_MUTED).text_size(14);
    });
}

fn header_actions(ui: &mut Ui<'_>, actions: impl FnOnce(&mut Ui<'_>)) {
    ui.row().gap(8).items_center().children(|ui| {
        actions(ui);
        let persian = i18n::is_persian();
        let (label, tooltip) = if persian { ("EN", "Switch to English") } else { ("FA", "Switch to Persian") };
        let button = ui.button(label).outline().small();
        let button = if persian { button.icon_end(IconName::Globe) } else { button.icon(IconName::Globe) };
        if button.aria_label(tr_dynamic(tooltip)).tooltip(tr_dynamic(tooltip)).clicked() {
            i18n::request_language_toggle();
        }
    });
}

/// A spacious card on the charcoal-violet surface.
pub fn panel<'u, 'a>(ui: &'u mut Ui<'a>) -> cpui::Container<'u, 'a> {
    ui.column().w_fill().p(22).gap(15).bg(SURFACE).border(1, BORDER).rounded(18)
}

/// A recessed panel inside a card.
pub fn inset<'u, 'a>(ui: &'u mut Ui<'a>) -> cpui::Container<'u, 'a> {
    ui.column().w_fill().px(18).py(16).gap(11).bg(INSET).border(1, BORDER_SOFT).rounded(13)
}

/// Card heading with an optional note on the right.
pub fn card_title(ui: &mut Ui<'_>, title: &str, note: Option<&str>) {
    ui.row().w_fill().items_center().justify_between().children(|ui| {
        ui.text(tr_dynamic(title)).text_size(17).font_bold();
        if let Some(n) = note {
            ui.text(tr_dynamic(n)).text_sm().text_color(TEXT_MUTED);
        }
    });
}

/// A tinted pill in `color`.
pub fn tag(ui: &mut Ui<'_>, text: &str, color: Color) {
    ui.row().px(10).h(24).items_center().bg(color.alpha(0.14)).border(1, color.alpha(0.16)).rounded(8).children(|ui| {
        ui.text(tr_dynamic(text)).text_sm().font_semibold().text_color(color);
    });
}

/// A neutral pill.
pub fn tag_neutral(ui: &mut Ui<'_>, text: &str) {
    ui.row().px(10).h(24).items_center().bg(MUTED).rounded(8).children(|ui| {
        ui.text(tr_dynamic(text)).text_sm().font_semibold().text_color(TEXT_MUTED);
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
    ui.column().w_fill().p(19).gap(11).bg(SURFACE).border(1, BORDER).rounded(17).children(|ui| {
        icon_tile(ui, icon, color, 38.0);
        ui.text(tr_dynamic(label)).text_sm().text_color(TEXT_MUTED);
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
    ui.text(tr_dynamic(&text.to_string())).text_sm().text_color(TEXT_MUTED);
}
