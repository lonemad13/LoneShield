//! LoneShield v2.0 Dual-Mode Cosmic Violet Design System for CPUI 0.3.0.
//! Preserves LoneShield's signature Electric Violet + Sky Cyan + Emerald identity
//! across both "Cosmic Obsidian" (Dark) and "Pearl Violet" (Light) themes with WCAG AA contrast.

use cpui::{Color, FontSet, FontSpec, Gradient, Theme};
use std::sync::atomic::{AtomicBool, Ordering};

static IS_DARK: AtomicBool = AtomicBool::new(true);

pub fn set_dark_flag(dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color,
    pub topbar: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub border: Color,
    pub border_strong: Color,
    pub primary: Color,
    pub primary_hover: Color,
    pub primary_active: Color,
    pub primary_fg: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_faint: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub danger_hover: Color,
    pub danger_active: Color,
    pub route_direct: Color,
    pub route_proxy: Color,
    pub route_block: Color,
}

pub const DARK: Palette = Palette {
    bg: Color::hex(0x080512),
    topbar: Color::hex(0x0E0820),
    surface: Color::hex(0x130C29),
    surface_elevated: Color::hex(0x1D143D),
    border: Color::hex(0x2B1E57),
    border_strong: Color::hex(0x4C3499),
    primary: Color::hex(0x8E01FB),
    primary_hover: Color::hex(0xA855F7),
    primary_active: Color::hex(0x6D00C7),
    primary_fg: Color::hex(0xFAF8FF),
    text: Color::hex(0xF6F3FF),
    text_secondary: Color::hex(0xB9B0D6),
    text_faint: Color::hex(0x958CB8),
    success: Color::hex(0x34D399),
    warning: Color::hex(0xFBBF24),
    danger: Color::hex(0xE11D48),
    danger_hover: Color::hex(0xF43F5E),
    danger_active: Color::hex(0xBE123C),
    route_direct: Color::hex(0x38BDF8),
    route_proxy: Color::hex(0xB975FA),
    route_block: Color::hex(0xFB7185),
};

pub const LIGHT: Palette = Palette {
    bg: Color::hex(0xF5F3FA),
    topbar: Color::hex(0xFFFFFF),
    surface: Color::hex(0xFFFFFF),
    surface_elevated: Color::hex(0xEFEAF9),
    border: Color::hex(0xDDD3F4),
    border_strong: Color::hex(0xBEACEB),
    primary: Color::hex(0x7318EA),
    primary_hover: Color::hex(0x8A2DF5),
    primary_active: Color::hex(0x5B10C2),
    primary_fg: Color::hex(0xFFFFFF),
    text: Color::hex(0x18102E),
    text_secondary: Color::hex(0x4C436B),
    text_faint: Color::hex(0x625882),
    success: Color::hex(0x047857),
    warning: Color::hex(0xB45309),
    danger: Color::hex(0xBE123C),
    danger_hover: Color::hex(0xE11D48),
    danger_active: Color::hex(0x9F1239),
    route_direct: Color::hex(0x0369A1),
    route_proxy: Color::hex(0x6D28D9),
    route_block: Color::hex(0xBE123C),
};

pub fn palette() -> Palette {
    if is_dark() {
        DARK
    } else {
        LIGHT
    }
}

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

pub fn build_theme(dark: bool) -> Theme {
    let p = if dark { DARK } else { LIGHT };
    let base = if dark { Theme::dark() } else { Theme::light() };
    Theme {
        background: p.bg,
        foreground: p.text,
        surface: p.surface,
        muted: p.surface_elevated,
        muted_foreground: p.text_secondary,
        border: p.border,
        border_strong: p.border_strong,
        accent: p.primary,
        accent_hover: p.primary_hover,
        accent_active: p.primary_active,
        accent_foreground: p.primary_fg,
        secondary: p.surface_elevated,
        secondary_foreground: p.text,
        danger: p.danger,
        danger_hover: p.danger_hover,
        danger_active: p.danger_active,
        danger_foreground: Color::hex(0xFFFFFF),
        success: p.success,
        success_foreground: if dark { p.bg } else { Color::hex(0xFFFFFF) },
        warning: p.warning,
        warning_foreground: if dark { p.bg } else { Color::hex(0xFFFFFF) },
        ring: p.primary_hover,
        shadow: if dark {
            Color::hex(0x000000).alpha(0.36)
        } else {
            Color::hex(0x2E1065).alpha(0.10)
        },
        scrim: if dark {
            Color::hex(0x04020A).alpha(0.74)
        } else {
            Color::hex(0x160C30).alpha(0.42)
        },
        tooltip: p.surface_elevated,
        tooltip_foreground: p.text,
        selection: p.primary.alpha(0.30),
        font_size: 14.0,
        font_size_sm: 12.0,
        font_size_heading: 18.0,
        font_size_title: 24.0,
        radius_sm: 8.0,
        radius: 10.0,
        radius_lg: 16.0,
        spacing: 8.0,
        motion: 0.14,
        ..base
    }
}

pub fn hero_gradient(connected: bool) -> Gradient {
    if is_dark() {
        if connected {
            Gradient::linear(145.0, Color::hex(0x0C2A27), DARK.surface).via(Color::hex(0x130E2F))
        } else {
            Gradient::linear(145.0, Color::hex(0x261156), DARK.surface).via(Color::hex(0x170D36))
        }
    } else if connected {
        Gradient::linear(145.0, Color::hex(0xE6FBF3), LIGHT.surface).via(Color::hex(0xF5F3FF))
    } else {
        Gradient::linear(145.0, Color::hex(0xF0E6FF), LIGHT.surface).via(Color::hex(0xF8F5FF))
    }
}

pub fn latency_color(ms: u64) -> Color {
    let p = palette();
    if ms < 160 {
        p.success
    } else if ms < 400 {
        p.warning
    } else {
        p.danger
    }
}
