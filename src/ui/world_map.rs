//! Geographically accurate WGS-84 dotted vector World Map + glowing encrypted tunnel arc canvas.
//! Uses ONE shared equirectangular projection (`lon: -135°..175°`, `lat: 72°N..52°S`) for both
//! the 62×24 continent dot-matrix and every country pin so Iran (origin, Tehran `35.69°N, 51.39°E`)
//! and every destination country sit on their exact true-Earth coordinates.

use crate::core::ConnectionState;
use crate::ui::flags::country_display_name;
use crate::ui::locale::is_rtl;
use crate::ui::theme;
use cpui::{Color, ColorStop, Font, GradientShape, LineCap, Path, Rect, Sizing, StrokeStyle, Ui};

const LON_MIN: f32 = -135.0;
const LON_MAX: f32 = 175.0;
const LAT_MAX: f32 = 72.0;
const LAT_MIN: f32 = -52.0;

/// Geographically projected 62×24 land mask (`lon: -135°..175°`, `lat: 72°N..52°S`) preserving
/// North/South America, Greenland, Iceland, UK, Scandinavia, Europe, Black/Caspian Seas, Iran,
/// Persian Gulf, Arabia, Africa, Madagascar, India, SE Asia, Japan, Taiwan, Indonesia, Australia & NZ.
const WORLD_ROWS: [&str; 24] = [
    "..######........######.........###....####################....",
    ".#########......####..##.....################################.",
    "##############..............################################..",
    ".###############.........##.###########################.......",
    "..#############...........#############################.......",
    "..############.............#.####..##.################.#......",
    "...#########.............##....######.#############.#.##......",
    "...########...............###.....#################..##.......",
    "....#####................############.#############...........",
    ".....###................###############..#########.#..........",
    ".......###..............##############....##..###.............",
    ".........#..............############......#....##..#..........",
    "...........####..........############..........#..............",
    "...........######............#######...........#.#............",
    "...........########..........######............####...........",
    "...........#########.........######...........................",
    "............########..........#####..................###......",
    ".............######...........####..#..............######.....",
    ".............#####............####..#.............#######.....",
    ".............####.............###.................########....",
    ".............###..................................########....",
    "............###..............................................#",
    "............##..............................................#.",
    "............##................................................",
];

/// Projects real WGS-84 `(latitude_deg, longitude_deg)` into normalized `[0.0..1.0]` map coordinates
/// matching `WORLD_ROWS` identically.
pub fn lat_lon_to_norm(lat: f32, lon: f32) -> (f32, f32) {
    let x = ((lon - LON_MIN) / (LON_MAX - LON_MIN)).clamp(0.02, 0.98);
    let y = ((LAT_MAX - lat) / (LAT_MAX - LAT_MIN)).clamp(0.04, 0.96);
    (x, y)
}

/// Real WGS-84 `(latitude, longitude)` coordinates (capital / primary VPN hub) for 75+ countries.
/// Origin is ALWAYS Iran (`IR`: Tehran `35.69°N, 51.39°E`).
pub fn country_lat_lon(code: &str) -> Option<(f32, f32)> {
    Some(match code.trim().to_ascii_uppercase().as_str() {
        // Fixed Origin
        "IR" => (35.69, 51.39), // Iran (Tehran)

        // Western & Central Europe
        "DE" => (50.11, 8.68),  // Germany (Frankfurt)
        "NL" => (52.37, 4.90),  // Netherlands (Amsterdam)
        "BE" => (50.85, 4.35),  // Belgium (Brussels)
        "LU" => (49.61, 6.13),  // Luxembourg
        "GB" | "UK" => (51.51, -0.13), // United Kingdom (London)
        "IE" => (53.35, -6.26), // Ireland (Dublin)
        "FR" => (48.86, 2.35),  // France (Paris)
        "CH" => (47.37, 8.54),  // Switzerland (Zurich)
        "AT" => (48.21, 16.37), // Austria (Vienna)
        "IT" => (41.90, 12.50), // Italy (Rome)
        "ES" => (40.42, -3.70), // Spain (Madrid)
        "PT" => (38.72, -9.14), // Portugal (Lisbon)
        "PL" => (52.23, 21.01), // Poland (Warsaw)
        "CZ" => (50.08, 14.44), // Czechia (Prague)
        "SK" => (48.15, 17.11), // Slovakia (Bratislava)
        "HU" => (47.50, 19.04), // Hungary (Budapest)
        "SI" => (46.06, 14.51), // Slovenia (Ljubljana)
        "HR" => (45.81, 15.98), // Croatia (Zagreb)
        "RS" => (44.79, 20.45), // Serbia (Belgrade)
        "BA" => (43.86, 18.41), // Bosnia & Herzegovina
        "AL" => (41.33, 19.82), // Albania (Tirana)
        "MK" => (41.99, 21.43), // North Macedonia

        // Northern & Eastern Europe
        "IS" => (64.15, -21.94), // Iceland (Reykjavik)
        "NO" => (59.91, 10.75),  // Norway (Oslo)
        "SE" => (59.33, 18.07),  // Sweden (Stockholm)
        "FI" => (60.17, 24.94),  // Finland (Helsinki)
        "DK" => (55.68, 12.57),  // Denmark (Copenhagen)
        "EE" => (59.44, 24.75),  // Estonia (Tallinn)
        "LV" => (56.95, 24.11),  // Latvia (Riga)
        "LT" => (54.69, 25.28),  // Lithuania (Vilnius)
        "RO" => (44.43, 26.10),  // Romania (Bucharest)
        "BG" => (42.70, 23.32),  // Bulgaria (Sofia)
        "GR" => (37.98, 23.73),  // Greece (Athens)
        "CY" => (35.19, 33.38),  // Cyprus (Nicosia)
        "MD" => (47.01, 28.86),  // Moldova (Chisinau)
        "UA" => (50.45, 30.52),  // Ukraine (Kyiv)
        "BY" => (53.90, 27.57),  // Belarus (Minsk)
        "RU" => (55.76, 37.62),  // Russia (Moscow)

        // Middle East & Caucasus & Central Asia
        "TR" => (41.01, 28.98), // Turkey (Istanbul)
        "AM" => (40.18, 44.51), // Armenia (Yerevan)
        "GE" => (41.72, 44.79), // Georgia (Tbilisi)
        "AZ" => (40.41, 49.87), // Azerbaijan (Baku)
        "AE" => (25.20, 55.27), // UAE (Dubai)
        "QA" => (25.29, 51.53), // Qatar (Doha)
        "BH" => (26.23, 50.59), // Bahrain (Manama)
        "KW" => (29.38, 47.98), // Kuwait
        "OM" => (23.59, 58.38), // Oman (Muscat)
        "SA" => (24.71, 46.68), // Saudi Arabia (Riyadh)
        "IQ" => (33.31, 44.37), // Iraq (Baghdad)
        "IL" => (32.09, 34.78), // Israel (Tel Aviv)
        "JO" => (31.95, 35.93), // Jordan (Amman)
        "KZ" => (43.24, 76.89), // Kazakhstan (Almaty)
        "UZ" => (41.30, 69.24), // Uzbekistan (Tashkent)

        // Asia & Oceania
        "PK" => (33.69, 73.05),   // Pakistan (Islamabad)
        "IN" => (20.59, 78.96),   // India (Central/Mumbai)
        "BD" => (23.81, 90.41),   // Bangladesh (Dhaka)
        "TH" => (13.76, 100.50),  // Thailand (Bangkok)
        "MY" => (3.139, 101.69),  // Malaysia (Kuala Lumpur)
        "SG" => (1.35, 103.82),   // Singapore
        "VN" => (21.03, 105.85),  // Vietnam (Hanoi)
        "ID" => (-6.21, 106.85),  // Indonesia (Jakarta)
        "PH" => (14.60, 120.98),  // Philippines (Manila)
        "HK" => (22.32, 114.17),  // Hong Kong
        "MO" => (22.20, 113.54),  // Macau
        "TW" => (25.03, 121.57),  // Taiwan (Taipei)
        "CN" => (31.23, 121.47),  // China (Shanghai)
        "KR" => (37.57, 126.98),  // South Korea (Seoul)
        "JP" => (35.68, 139.65),  // Japan (Tokyo)
        "AU" => (-33.87, 151.21), // Australia (Sydney)
        "NZ" => (-36.85, 174.76), // New Zealand (Auckland)

        // Americas & Africa
        "US" => (39.83, -98.58),  // United States
        "CA" => (50.00, -96.00),  // Canada
        "MX" => (19.43, -99.13),  // Mexico (Mexico City)
        "CO" => (4.71, -74.07),   // Colombia (Bogota)
        "BR" => (-23.55, -46.63), // Brazil (Sao Paulo)
        "CL" => (-33.45, -70.67), // Chile (Santiago)
        "AR" => (-34.60, -58.38), // Argentina (Buenos Aires)
        "EG" => (30.04, 31.24),   // Egypt (Cairo)
        "MA" => (33.57, -7.59),   // Morocco (Casablanca)
        "NG" => (6.52, 3.38),     // Nigeria (Lagos)
        "KE" => (-1.29, 36.82),   // Kenya (Nairobi)
        "ZA" => (-26.20, 28.05),  // South Africa (Johannesburg)
        _ => return None,
    })
}

/// Normalized `(x, y)` coordinates in `[0.0..1.0]` computed directly from real WGS-84 `(lat, lon)`.
pub fn country_coords(code: &str) -> Option<(f32, f32)> {
    let (lat, lon) = country_lat_lon(code)?;
    Some(lat_lon_to_norm(lat, lon))
}

/// Evaluates a point on a quadratic Bezier curve at parameter `t ∈ [0, 1]`.
fn quad_point(p0: (f32, f32), c: (f32, f32), p1: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let x = u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0;
    let y = u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1;
    (x, y)
}

/// Renders the geographically accurate dotted World Map + glowing live encrypted tunnel arc
/// ALWAYS originating in Iran (`IR`) and terminating at the exact destination country (`target_cc`).
pub fn world_tunnel_map(
    ui: &mut Ui<'_>,
    target_cc: Option<&str>,
    state: ConnectionState,
    phase: f32,
    height: f32,
) {
    let pal = theme::palette();
    let dark = theme::is_dark();
    let rtl = is_rtl();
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

    // Origin is ALWAYS Iran (Tehran 35.69°N, 51.39°E).
    let origin_norm = country_coords("IR").unwrap_or((0.601, 0.293));

    // Normalize destination code; never draw an IR->IR zero-length route as destination.
    let dest_code: Option<String> = target_cc
        .map(|c| {
            let up = c.trim().to_ascii_uppercase();
            if up == "UK" {
                "GB".to_string()
            } else {
                up
            }
        })
        .filter(|c| !c.is_empty() && c != "IR" && country_coords(c).is_some());
    let dest_norm = dest_code.as_deref().and_then(country_coords);

    let route_pill_text: String = match &dest_code {
        Some(cc) => {
            if rtl {
                // Canvas `p.text` shapes with LTR base paragraph direction: placing Destination
                // before `←` and Origin (`ایران`) after visually renders `آلمان ← ایران` (Iran → Germany)!
                format!(
                    "{} ← {}",
                    country_display_name(cc, true),
                    country_display_name("IR", true)
                )
            } else {
                format!("IR → {cc}")
            }
        }
        None => {
            if rtl {
                country_display_name("IR", true).to_string()
            } else {
                "IR".to_string()
            }
        }
    };

    ui.canvas(Sizing::FILL, height).paint(move |p| {
        let (w, h) = p.size();
        let pad_x = 8.0;
        let pad_y = 5.0;
        let inner_w = (w - pad_x * 2.0).max(40.0);
        let inner_h = (h - pad_y * 2.0).max(28.0);

        // 1. Subtle radial backdrop wash centered on the active route midpoint
        let glow_center = match dest_norm {
            Some(dn) => ((origin_norm.0 + dn.0) * 0.5, (origin_norm.1 + dn.1) * 0.5),
            None => origin_norm,
        };
        let gx = pad_x + glow_center.0 * inner_w;
        let gy = (pad_y + glow_center.1 * inner_h).clamp(h * 0.34, h * 0.66);
        let max_r = gy.min(h - gy).max(16.0);
        let glow_r = (inner_w * 0.28).min(max_r * 0.96);
        p.fill_gradient(
            Rect::new(gx - glow_r, gy - glow_r, glow_r * 2.0, glow_r * 2.0),
            glow_r,
            GradientShape::Radial,
            &[
                ColorStop::new(accent.alpha(if dark { 0.14 } else { 0.11 }), 0.0),
                ColorStop::new(accent.alpha(if dark { 0.04 } else { 0.03 }), 0.58),
                ColorStop::new(accent.alpha(0.0), 1.0),
            ],
        );

        // 2. High-precision 62×24 geographic dot-matrix continents
        let cols = WORLD_ROWS[0].len() as f32;
        let rows = WORLD_ROWS.len() as f32;
        let dot_col = pal.text_faint.alpha(if dark { 0.30 } else { 0.25 });
        let dot_r = 0.98f32;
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

        // 3. Fixed Origin Beacon: Iran (Tehran)
        let p0 = (
            pad_x + origin_norm.0 * inner_w,
            pad_y + origin_norm.1 * inner_h,
        );
        let orig_col = pal.route_direct;
        p.circle(p0, 5.2, 1.0, orig_col.alpha(0.36));
        p.rounded(
            Rect::new(p0.0 - 4.0, p0.1 - 4.0, 8.0, 8.0),
            4.0,
            orig_col.alpha(0.22),
        );
        p.rounded(
            Rect::new(p0.0 - 2.2, p0.1 - 2.2, 4.4, 4.4),
            2.2,
            orig_col,
        );

        // 4. Live Bezier Encrypted Tunnel Arc: Iran -> Exact Destination Country
        if let Some(dn) = dest_norm {
            let p1 = (pad_x + dn.0 * inner_w, pad_y + dn.1 * inner_h);
            let dist = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
            let lift = (dist * 0.30).clamp(11.0, 34.0);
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
                StrokeStyle::new(if connected { 4.8 } else { 3.4 }).cap(LineCap::Round),
                accent.alpha(if connected { 0.22 } else { 0.13 }),
            );
            // Core crisp trajectory beam
            p.stroke_path(
                &arc,
                StrokeStyle::new(if connected { 1.65 } else { 1.25 }).cap(LineCap::Round),
                accent.alpha(if connected { 0.92 } else { 0.58 }),
            );

            // Animated traveling encrypted packet spark along the arc when connected or connecting
            if connected || busy {
                let t = phase.fract();
                let spark = quad_point(p0, ctrl, p1, t);
                p.rounded(
                    Rect::new(spark.0 - 4.8, spark.1 - 4.8, 9.6, 9.6),
                    4.8,
                    accent.alpha(if dark { 0.34 } else { 0.28 }),
                );
                p.rounded(
                    Rect::new(spark.0 - 2.2, spark.1 - 2.2, 4.4, 4.4),
                    2.2,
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
            let halo_r = 4.8 + pulse * 4.2;
            p.circle(p1, halo_r, 1.2, accent.alpha(0.55 - pulse * 0.35));
            p.rounded(
                Rect::new(p1.0 - 4.6, p1.1 - 4.6, 9.2, 9.2),
                4.6,
                accent.alpha(0.26),
            );
            p.rounded(
                Rect::new(p1.0 - 2.5, p1.1 - 2.5, 5.0, 5.0),
                2.5,
                accent,
            );
        }

        // 5. Crisp compact route pill anchored cleanly in the empty bottom-left South Pacific ocean
        // corner in both LTR & RTL (never covers Australia / New Zealand on the bottom-right).
        let font = Font::ui(9.5);
        let tw = p.measure(font, &route_pill_text);
        let pill_w = tw + 12.0;
        let pill_h = 16.0;
        let px = 4.0;
        let py = (h - pill_h - 2.0).max(2.0);
        p.rounded(
            Rect::new(px, py, pill_w, pill_h),
            8.0,
            pal.surface.alpha(if dark { 0.82 } else { 0.88 }),
        );
        p.text(
            font,
            (px + 6.0, py + 2.5),
            &route_pill_text,
            if dest_norm.is_some() {
                accent
            } else {
                orig_col
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_coords_cover_key_nodes_in_exact_geographic_order() {
        for cc in [
            "IR", "DE", "NL", "GB", "UK", "FR", "SE", "US", "CA", "TR", "AT", "FI", "AE", "JP",
            "SG", "AU", "NZ", "BR", "ZA",
        ] {
            let (x, y) = country_coords(cc).expect("expected coordinates for country");
            assert!((0.0..=1.0).contains(&x), "x out of bounds for {cc}: {x}");
            assert!((0.0..=1.0).contains(&y), "y out of bounds for {cc}: {y}");
        }
        // Verify true relative Earth geography:
        // US is west of UK < DE < TR < IR < SG < JP
        let us = country_coords("US").unwrap();
        let gb = country_coords("GB").unwrap();
        let de = country_coords("DE").unwrap();
        let tr = country_coords("TR").unwrap();
        let ir = country_coords("IR").unwrap();
        let sg = country_coords("SG").unwrap();
        let jp = country_coords("JP").unwrap();
        let au = country_coords("AU").unwrap();
        assert!(us.0 < gb.0 && gb.0 < de.0 && de.0 < tr.0 && tr.0 < ir.0 && ir.0 < sg.0 && sg.0 < jp.0);
        // Europe (DE/FI) is north (smaller y) of Iran, which is north of SG and AU
        let fi = country_coords("FI").unwrap();
        assert!(fi.1 < de.1 && de.1 < ir.1 && ir.1 < sg.1 && sg.1 < au.1);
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
