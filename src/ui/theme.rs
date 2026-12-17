//! LoneShield Obsidian-Violet Design System for CPUI 0.3.0.
//! Distinct surface hierarchy, high-contrast semantic/route colors, and embedded Vazirmatn font.

use cpui::{Color, FontSet, FontSpec, Gradient, Theme};

// Core surfaces (clear separation between window bg, sidebar, cards, and chips)
pub const BG: Color = Color::hex(0x07040F);
pub const SIDEBAR: Color = Color::hex(0x0D071E);
pub const SURFACE: Color = Color::hex(0x140C2B);
pub const SURFACE_ELEVATED: Color = Color::hex(0x1E1340);

// Borders
pub const BORDER: Color = Color::hex(0x2B1D57);
pub const BORDER_STRONG: Color = Color::hex(0x432D82);

// Brand accents (Electric Violet)
pub const PRIMARY: Color = Color::hex(0x8E01FB);
pub const PRIMARY_HOVER: Color = Color::hex(0xA43BFF);
pub const PRIMARY_ACTIVE: Color = Color::hex(0x6D00C7);

// Typography hierarchy
pub const TEXT: Color = Color::hex(0xF5F2FC);
pub const TEXT_SECONDARY: Color = Color::hex(0xB8B1CF);
pub const TEXT_FAINT: Color = Color::hex(0x7C7399);

// Semantic statuses (distinct hover/active shades)
pub const SUCCESS: Color = Color::hex(0x34D399);
pub const WARNING: Color = Color::hex(0xFBBF24);
pub const DANGER: Color = Color::hex(0xF43F5E);
pub const DANGER_HOVER: Color = Color::hex(0xFB7185);
pub const DANGER_ACTIVE: Color = Color::hex(0xE11D48);

// Color-blind-friendly route colors (Sky Blue for Direct, Electric Violet for Proxy, Rose for Block)
pub const ROUTE_DIRECT: Color = Color::hex(0x38BDF8);
pub const ROUTE_PROXY: Color = Color::hex(0xA855F7);
pub const ROUTE_BLOCK: Color = Color::hex(0xF43F5E);

pub const SIDEBAR_WIDTH: f32 = 212.0;

/// Embedded open-source Vazirmatn variable TTF (crisp Persian + Latin weights 100..900).
pub const VAZIRMATN_BYTES: &[u8] = include_bytes!("../../assets/fonts/Vazirmatn-Variable.ttf");

pub fn font_set() -> FontSet {
    let mut fonts = FontSet::default();
    fonts.ui.push(FontSpec::Bytes(VAZIRMATN_BYTES));
    fonts.ui.push(FontSpec::Name("Segoe UI".into()));
    fonts.mono.push(FontSpec::Name("Cascadia Mono".into()));
    fonts.mono.push(FontSpec::Name("Consolas".into()));
    fonts
}

pub fn build_theme() -> Theme {
    Theme {
        background: BG,
        foreground: TEXT,
        surface: SURFACE,
        muted: SURFACE_ELEVATED,
        muted_foreground: TEXT_SECONDARY,
        border: BORDER,
        border_strong: BORDER_STRONG,
        accent: PRIMARY,
        accent_hover: PRIMARY_HOVER,
        accent_active: PRIMARY_ACTIVE,
        accent_foreground: TEXT,
        secondary: SURFACE_ELEVATED,
        secondary_foreground: TEXT,
        danger: DANGER,
        danger_hover: DANGER_HOVER,
        danger_active: DANGER_ACTIVE,
        danger_foreground: TEXT,
        success: SUCCESS,
        success_foreground: BG,
        warning: WARNING,
        warning_foreground: BG,
        ring: PRIMARY_HOVER,
        shadow: Color::hex(0x000000).alpha(0.32),
        scrim: Color::hex(0x04020A).alpha(0.72),
        tooltip: SURFACE_ELEVATED,
        tooltip_foreground: TEXT,
        selection: PRIMARY.alpha(0.35),
        font_size: 14.0,
        font_size_sm: 12.0,
        font_size_heading: 18.0,
        font_size_title: 24.0,
        radius_sm: 6.0,
        radius: 8.0,
        radius_lg: 12.0,
        spacing: 8.0,
        motion: 0.12,
        ..Theme::dark()
    }
}

pub fn hero_gradient(connected: bool) -> Gradient {
    if connected {
        Gradient::linear(135.0, Color::hex(0x102826), SURFACE).via(Color::hex(0x130D2E))
    } else {
        Gradient::linear(135.0, Color::hex(0x211048), SURFACE).via(Color::hex(0x160C30))
    }
}

pub fn latency_color(ms: u64) -> Color {
    if ms < 160 {
        SUCCESS
    } else if ms < 400 {
        WARNING
    } else {
        DANGER
    }
}
