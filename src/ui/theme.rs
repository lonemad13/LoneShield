//! LoneShield v3.0 Dual-Mode Cosmic Violet Design System for CPUI 0.3.0.
//! Preserves LoneShield's signature Electric Violet + Sky Cyan + Emerald brand identity
//! while applying modern tonal surface elevation and whisper-subtle translucent hairlines
//! (inspired by Proton VPN, Linear, and macOS) across both Dark and Light themes.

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
    bg: Color::hex(0x090712),
    topbar: Color::hex(0x0D0A19),
    surface: Color::hex(0x130F23),
    surface_elevated: Color::hex(0x1B1632),
    border: Color::hex(0x231D3B),
    border_strong: Color::hex(0x372D5C),
    primary: Color::hex(0x8B2CF5),
    primary_hover: Color::hex(0xA45BFF),
    primary_active: Color::hex(0x6E19D1),
    primary_fg: Color::hex(0xFAF8FF),
    text: Color::hex(0xF6F4FF),
    text_secondary: Color::hex(0xA9A2C4),
    text_faint: Color::hex(0x766E96),
    success: Color::hex(0x10B981),
    warning: Color::hex(0xF59E0B),
    danger: Color::hex(0xF43F5E),
    danger_hover: Color::hex(0xFB7185),
    danger_active: Color::hex(0xE11D48),
    route_direct: Color::hex(0x38BDF8),
    route_proxy: Color::hex(0xA78BFA),
    route_block: Color::hex(0xFB7185),
};

pub const LIGHT: Palette = Palette {
    bg: Color::hex(0xF6F5FB),
    topbar: Color::hex(0xEFECF8),
    surface: Color::hex(0xFFFFFF),
    surface_elevated: Color::hex(0xF3F0FA),
    border: Color::hex(0xE4DEF2),
    border_strong: Color::hex(0xC9BEE4),
    primary: Color::hex(0x7C2AE8),
    primary_hover: Color::hex(0x9044F5),
    primary_active: Color::hex(0x6019C2),
    primary_fg: Color::hex(0xFFFFFF),
    text: Color::hex(0x16102B),
    text_secondary: Color::hex(0x4F466E),
    text_faint: Color::hex(0x736A91),
    success: Color::hex(0x059669),
    warning: Color::hex(0xD97706),
    danger: Color::hex(0xE11D48),
    danger_hover: Color::hex(0xF43F5E),
    danger_active: Color::hex(0xBE123C),
    route_direct: Color::hex(0x0284C7),
    route_proxy: Color::hex(0x7C3AED),
    route_block: Color::hex(0xE11D48),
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
        // Keep `surface` slightly lighter than `muted` in Dark mode (and crisp white over lilac
        // `muted` in Light mode) so active segments in `Segmented` controls remain clearly legible
        // even when `.disabled(running)` applies dimming!
        surface: if dark { Color::hex(0x231D3D) } else { p.surface },
        muted: if dark { Color::hex(0x100C1E) } else { Color::hex(0xE8E2F5) },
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
            Color::hex(0x000000).alpha(0.32)
        } else {
            Color::hex(0x2E1065).alpha(0.08)
        },
        scrim: if dark {
            Color::hex(0x04020A).alpha(0.72)
        } else {
            Color::hex(0x160C30).alpha(0.38)
        },
        tooltip: p.surface_elevated,
        tooltip_foreground: p.text,
        selection: p.primary.alpha(0.28),
        font_size: 13.5,
        font_size_sm: 12.0,
        font_size_heading: 17.0,
        font_size_title: 22.0,
        radius_sm: 8.0,
        radius: 10.0,
        radius_lg: 14.0,
        spacing: 8.0,
        motion: 0.14,
        ..base
    }
}

/// Subtle, refined top-wash hero gradient for the Home Connection Stage card.
pub fn hero_gradient(connected: bool) -> Gradient {
    if is_dark() {
        if connected {
            Gradient::linear(165.0, Color::hex(0x0E2324), DARK.surface).via(Color::hex(0x121426))
        } else {
            Gradient::linear(165.0, Color::hex(0x1F123E), DARK.surface).via(Color::hex(0x160F2B))
        }
    } else if connected {
        Gradient::linear(165.0, Color::hex(0xEAFBF4), LIGHT.surface).via(Color::hex(0xF8FAFF))
    } else {
        Gradient::linear(165.0, Color::hex(0xF3EBFF), LIGHT.surface).via(Color::hex(0xFAF8FF))
    }
}

pub fn latency_color(ms: u64) -> Color {
    let p = palette();
    if ms < 350 {
        p.success
    } else if ms < 800 {
        p.warning
    } else {
        p.danger
    }
}
