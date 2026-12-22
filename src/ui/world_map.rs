//! Minimalist dotted vector World Map + animated glowing encrypted tunnel arc canvas.
//! Renders a subtle, high-craft dot-matrix silhouette of continents with a live Bezier route
//! arc from origin (IR) to the active VPN exit node (DE, NL, SE, GB, US, TR, AT, FI, etc.).

use crate::core::ConnectionState;
use crate::ui::theme;
use cpui::{Color, ColorStop, GradientShape, LineCap, Path, Rect, Sizing, StrokeStyle, Ui};

/// Coarse 36×16 geographic land mask (equirectangular projection, clipped to 70°N..55°S)
/// rendering ~170 crisp dots across Americas, Europe, Africa, Middle East, Asia & Oceania.
const WORLD_ROWS: [&str; 14] = [
    "...####..........####...########....",
    "..#######.......#####..############.",
    "..########.....####################.",
    "...######......####################.",
    "....#####.......###################.",
    ".....###.........#################..",
    "......##........####.#####.######...",
    ".......####....######..###..###.....",
    ".......#####...#######..#....##.....",
    "........#####..######..........#....",
    "........####....####..........###...",
    ".........###.....###.........#####..",
    ".........##.......#..........#####..",
    ".........#......................#...",
];

/// Normalized `(x, y)` coordinates in `[0.0..1.0]` matching `WORLD_ROWS`.
fn country_coords(code: &str) -> Option<(f32, f32)> {
    Some(match code.to_ascii_uppercase().as_str() {
        "IR" => (0.625, 0.44),
        "DE" => (0.505, 0.25),
        "NL" => (0.488, 0.235),
        "BE" => (0.485, 0.252),
        "LU" => (0.492, 0.262),
        "GB" | "UK" => (0.465, 0.23),
        "IE" => (0.445, 0.235),
        "FR" => (0.482, 0.29),
        "ES" => (0.462, 0.34),
        "PT" => (0.446, 0.35),
        "IT" => (0.515, 0.33),
        "CH" => (0.498, 0.29),
        "AT" => (0.522, 0.285),
        "HU" => (0.538, 0.292),
        "CZ" => (0.520, 0.26),
        "PL" => (0.535, 0.24),
        "SE" => (0.525, 0.155),
        "NO" => (0.502, 0.15),
        "FI" => (0.555, 0.145),
        "EE" => (0.556, 0.185),
        "LV" => (0.554, 0.205),
        "LT" => (0.550, 0.222),
        "DK" => (0.505, 0.205),
        "MD" => (0.562, 0.298),
        "RO" | "BG" => (0.555, 0.315),
        "UA" => (0.570, 0.27),
        "RU" => (0.650, 0.18),
        "TR" => (0.575, 0.365),
        "GR" => (0.545, 0.37),
        "AE" => (0.635, 0.505),
        "SA" => (0.605, 0.51),
        "IL" => (0.578, 0.445),
        "AM" | "GE" => (0.605, 0.355),
        "AZ" => (0.618, 0.362),
        "KZ" => (0.680, 0.29),
        "IN" => (0.710, 0.52),
        "SG" => (0.785, 0.67),
        "HK" | "TW" => (0.825, 0.49),
        "JP" => (0.885, 0.39),
        "KR" => (0.855, 0.385),
        "AU" => (0.865, 0.80),
        "US" => (0.195, 0.35),
        "CA" => (0.205, 0.20),
        "MX" => (0.180, 0.50),
        "BR" => (0.310, 0.72),
        "AR" => (0.275, 0.86),
        "ZA" => (0.540, 0.82),
        _ => return None,
    })
}

/// Evaluates a point on a quadratic Bezier curve at parameter `t ∈ [0, 1]`.
fn quad_point(p0: (f32, f32), c: (f32, f32), p1: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let x = u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0;
    let y = u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1;
    (x, y)
}

/// Renders the atmospheric dotted World Map + glowing live encrypted tunnel arc inside the
/// Home Connection Stage (`w_fill × height`).
pub fn world_tunnel_map(
    ui: &mut Ui<'_>,
    target_cc: Option<&str>,
    state: ConnectionState,
    phase: f32,
    height: f32,
) {
    let pal = theme::palette();
    let dark = theme::is_dark();
    let connected = state == ConnectionState::Connected;
    let busy = matches!(
        state,
        ConnectionState::Starting | ConnectionState::Reconnecting
    );
    let accent = if connected {
        pal.success
    } else if busy {
        pal.warning
    } else if state == ConnectionState::Error {
        pal.danger
    } else {
        pal.primary_hover
    };
    let origin_norm = country_coords("IR").unwrap_or((0.625, 0.44));
    let dest_norm = target_cc.and_then(country_coords);

    ui.canvas(Sizing::FILL, height).paint(move |p| {
        let (w, h) = p.size();
        let pad_x = 12.0;
        let pad_y = 6.0;
        let inner_w = (w - pad_x * 2.0).max(40.0);
        let inner_h = (h - pad_y * 2.0).max(24.0);

        // 1. Subtle radial backdrop wash centered near active route (bounded inside canvas so zero seam)
        let glow_center = dest_norm.unwrap_or((0.52, 0.36));
        let gx = pad_x + glow_center.0 * inner_w;
        let gy = (pad_y + glow_center.1 * inner_h).clamp(h * 0.36, h * 0.64);
        let max_r = gy.min(h - gy).max(16.0);
        let glow_r = (inner_w * 0.24).min(max_r * 0.96);
        p.fill_gradient(
            Rect::new(gx - glow_r, gy - glow_r, glow_r * 2.0, glow_r * 2.0),
            glow_r,
            GradientShape::Radial,
            &[
                ColorStop::new(accent.alpha(if dark { 0.16 } else { 0.12 }), 0.0),
                ColorStop::new(accent.alpha(if dark { 0.05 } else { 0.04 }), 0.55),
                ColorStop::new(accent.alpha(0.0), 1.0),
            ],
        );

        // 2. Dotted continent matrix
        let cols = WORLD_ROWS[0].len() as f32;
        let rows = WORLD_ROWS.len() as f32;
        let dot_col = pal.text_faint.alpha(if dark { 0.28 } else { 0.24 });
        let dot_r = 1.35f32;
        for (ry, line) in WORLD_ROWS.iter().enumerate() {
            let y = pad_y + ((ry as f32 + 0.5) / rows) * inner_h;
            for (cx, ch) in line.bytes().enumerate() {
                if ch == b'#' {
                    let x = pad_x + ((cx as f32 + 0.5) / cols) * inner_w;
                    p.rounded(
                        Rect::new(x - dot_r, y - dot_r, dot_r * 2.0, dot_r * 2.0),
                        dot_r,
                        dot_col,
                    );
                }
            }
        }

        // 3. Origin beacon (IR) + Live Bezier Encrypted Tunnel Arc to Active Server Country
        let p0 = (
            pad_x + origin_norm.0 * inner_w,
            pad_y + origin_norm.1 * inner_h,
        );
        let orig_col = pal.route_direct;
        p.rounded(
            Rect::new(p0.0 - 4.5, p0.1 - 4.5, 9.0, 9.0),
            4.5,
            orig_col.alpha(0.22),
        );
        p.rounded(
            Rect::new(p0.0 - 2.3, p0.1 - 2.3, 4.6, 4.6),
            2.3,
            orig_col,
        );

        if let Some(dn) = dest_norm {
            let p1 = (pad_x + dn.0 * inner_w, pad_y + dn.1 * inner_h);
            let dist = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
            let lift = (dist * 0.34).clamp(14.0, 42.0);
            let ctrl = (
                (p0.0 + p1.0) * 0.5,
                ((p0.1 + p1.1) * 0.5 - lift).max(4.0),
            );

            let mut arc = Path::default();
            arc.move_to(p0.0, p0.1);
            arc.quad_to(ctrl.0, ctrl.1, p1.0, p1.1);

            // Outer soft aura beam
            p.stroke_path(
                &arc,
                StrokeStyle::new(if connected { 5.2 } else { 3.8 }).cap(LineCap::Round),
                accent.alpha(if connected { 0.20 } else { 0.12 }),
            );
            // Core crisp trajectory beam
            p.stroke_path(
                &arc,
                StrokeStyle::new(if connected { 1.7 } else { 1.3 }).cap(LineCap::Round),
                accent.alpha(if connected { 0.90 } else { 0.52 }),
            );

            // Animated traveling encrypted packet spark along the arc when connected or connecting
            if connected || busy {
                let t = phase.fract();
                let spark = quad_point(p0, ctrl, p1, t);
                p.rounded(
                    Rect::new(spark.0 - 5.2, spark.1 - 5.2, 10.4, 10.4),
                    5.2,
                    accent.alpha(if dark { 0.34 } else { 0.28 }),
                );
                p.rounded(
                    Rect::new(spark.0 - 2.4, spark.1 - 2.4, 4.8, 4.8),
                    2.4,
                    if dark {
                        Color::hex(0xFFFFFF)
                    } else {
                        accent
                    },
                );
            }

            // Destination pulsing halo ring + beacon
            let pulse = if connected || busy {
                (phase * std::f32::consts::TAU).sin() * 0.5 + 0.5
            } else {
                0.35
            };
            let halo_r = 5.5 + pulse * 5.0;
            p.circle(p1, halo_r, 1.3, accent.alpha(0.55 - pulse * 0.38));
            p.rounded(
                Rect::new(p1.0 - 5.0, p1.1 - 5.0, 10.0, 10.0),
                5.0,
                accent.alpha(0.26),
            );
            p.rounded(
                Rect::new(p1.0 - 2.8, p1.1 - 2.8, 5.6, 5.6),
                2.8,
                accent,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_coords_cover_key_nodes_in_unit_bounds() {
        for cc in ["IR", "DE", "NL", "GB", "UK", "SE", "US", "TR", "AT", "FI", "JP", "AU"] {
            let (x, y) = country_coords(cc).expect("expected coordinates for country");
            assert!((0.0..=1.0).contains(&x), "x out of bounds for {cc}: {x}");
            assert!((0.0..=1.0).contains(&y), "y out of bounds for {cc}: {y}");
        }
        assert!(country_coords("ZZ").is_none());
    }

    #[test]
    fn quad_point_interpolates_endpoints_and_midpoint() {
        let p0 = (0.0, 10.0);
        let c = (5.0, 0.0);
        let p1 = (10.0, 10.0);
        assert_eq!(quad_point(p0, c, p1, 0.0), p0);
        assert_eq!(quad_point(p0, c, p1, 1.0), p1);
        let mid = quad_point(p0, c, p1, 0.5);
        assert!((mid.0 - 5.0).abs() < 1e-4);
        assert!((mid.1 - 5.0).abs() < 1e-4);
    }
}
