//! Country detection & crisp custom vector flag rendering for Windows.
//! Windows intentionally omits color flag emojis from Segoe UI Emoji (rendering raw
//! regional indicator letter pairs like `DEDE¹` / `GBUK`). This module decodes flag
//! emojis or country names/codes into ISO 3166-1 alpha-2 codes, strips broken raw
//! indicator glyphs from displayed names, and paints crisp 24×16 vector flags via CPUI.

use crate::ui::theme;
use cpui::{Color, FillRule, Font, Path, Rect, Ui};

fn regional_indicator_letter(ch: char) -> Option<char> {
    let code = ch as u32;
    if (0x1F1E6..=0x1F1FF).contains(&code) {
        Some((b'A' + (code - 0x1F1E6) as u8) as char)
    } else {
        None
    }
}

/// Extracts an ISO 3166-1 alpha-2 country code (e.g. `"DE"`, `"GB"`, `"NL"`, `"US"`)
/// and returns a cleaned display name with broken Windows regional indicator glyphs removed.
pub fn extract_country_and_clean_name(raw: &str) -> (Option<String>, String) {
    let chars: Vec<char> = raw.chars().collect();
    let mut emoji_code: Option<String> = None;
    let mut cleaned = String::with_capacity(raw.len());

    let mut i = 0;
    while i < chars.len() {
        if let Some(a) = regional_indicator_letter(chars[i]) {
            if i + 1 < chars.len() {
                if let Some(b) = regional_indicator_letter(chars[i + 1]) {
                    if emoji_code.is_none() {
                        let mut code = String::with_capacity(2);
                        code.push(a);
                        code.push(b);
                        emoji_code = Some(code);
                    }
                    i += 2;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        cleaned.push(chars[i]);
        i += 1;
    }

    // Collapse redundant whitespace left behind after stripping leading/inline flag glyphs.
    let trimmed = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let display_name = if trimmed.is_empty() {
        emoji_code
            .clone()
            .unwrap_or_else(|| raw.trim().to_string())
    } else {
        trimmed
    };

    let code = emoji_code.or_else(|| detect_country_from_text(&display_name));
    (code, display_name)
}

/// Returns a clean label for native controls (select dropdowns, Windows tray menu)
/// where custom Canvas widgets cannot be embedded directly.
pub fn clean_server_label(raw: &str) -> String {
    let (code, name) = extract_country_and_clean_name(raw);
    match code {
        Some(cc) => {
            let upper = name.to_ascii_uppercase();
            if upper.starts_with(&cc)
                || (cc == "GB" && upper.starts_with("UK"))
                || (cc == "US" && upper.starts_with("USA"))
                || (cc == "AE" && upper.starts_with("UAE"))
            {
                name
            } else {
                format!("[{cc}] {name}")
            }
        }
        None => name,
    }
}

fn detect_country_from_text(text: &str) -> Option<String> {
    let lower = text.to_lowercase();

    // 1. Full country names & major VPN cities (English + Persian)
    const KEYWORDS: &[(&str, &str)] = &[
        ("germany", "DE"),
        ("deutschland", "DE"),
        ("frankfurt", "DE"),
        ("munich", "DE"),
        ("berlin", "DE"),
        ("nuremberg", "DE"),
        ("falkenstein", "DE"),
        ("آلمان", "DE"),
        ("المان", "DE"),
        ("netherlands", "NL"),
        ("holland", "NL"),
        ("amsterdam", "NL"),
        ("هلند", "NL"),
        ("آمستردام", "NL"),
        ("united kingdom", "GB"),
        ("england", "GB"),
        ("britain", "GB"),
        ("london", "GB"),
        ("manchester", "GB"),
        ("انگلیس", "GB"),
        ("بریتانیا", "GB"),
        ("لندن", "GB"),
        ("united states", "US"),
        ("america", "US"),
        ("new york", "US"),
        ("los angeles", "US"),
        ("dallas", "US"),
        ("miami", "US"),
        ("seattle", "US"),
        ("chicago", "US"),
        ("ashburn", "US"),
        ("آمریکا", "US"),
        ("امریکا", "US"),
        ("sweden", "SE"),
        ("stockholm", "SE"),
        ("سوئد", "SE"),
        ("استکهلم", "SE"),
        ("austria", "AT"),
        ("vienna", "AT"),
        ("اتریش", "AT"),
        ("turkey", "TR"),
        ("turkiye", "TR"),
        ("türkiye", "TR"),
        ("istanbul", "TR"),
        ("ankara", "TR"),
        ("izmir", "TR"),
        ("ترکیه", "TR"),
        ("استانبول", "TR"),
        ("finland", "FI"),
        ("helsinki", "FI"),
        ("فنلاند", "FI"),
        ("هلسینکی", "FI"),
        ("france", "FR"),
        ("paris", "FR"),
        ("marseille", "FR"),
        ("فرانسه", "FR"),
        ("پاریس", "FR"),
        ("switzerland", "CH"),
        ("zurich", "CH"),
        ("geneva", "CH"),
        ("سوئیس", "CH"),
        ("سوئيس", "CH"),
        ("canada", "CA"),
        ("toronto", "CA"),
        ("montreal", "CA"),
        ("vancouver", "CA"),
        ("کانادا", "CA"),
        ("japan", "JP"),
        ("tokyo", "JP"),
        ("osaka", "JP"),
        ("ژاپن", "JP"),
        ("توکیو", "JP"),
        ("singapore", "SG"),
        ("سنگاپور", "SG"),
        ("emirates", "AE"),
        ("dubai", "AE"),
        ("abu dhabi", "AE"),
        ("امارات", "AE"),
        ("دبی", "AE"),
        ("دبي", "AE"),
        ("italy", "IT"),
        ("milan", "IT"),
        ("rome", "IT"),
        ("ایتالیا", "IT"),
        ("spain", "ES"),
        ("madrid", "ES"),
        ("barcelona", "ES"),
        ("اسپانیا", "ES"),
        ("poland", "PL"),
        ("warsaw", "PL"),
        ("لهستان", "PL"),
        ("russia", "RU"),
        ("moscow", "RU"),
        ("روسیه", "RU"),
        ("ukraine", "UA"),
        ("kyiv", "UA"),
        ("اوکراین", "UA"),
        ("norway", "NO"),
        ("oslo", "NO"),
        ("نروژ", "NO"),
        ("denmark", "DK"),
        ("copenhagen", "DK"),
        ("دانمارک", "DK"),
        ("belgium", "BE"),
        ("brussels", "BE"),
        ("بلژیک", "BE"),
        ("ireland", "IE"),
        ("dublin", "IE"),
        ("ایرلند", "IE"),
        ("czech", "CZ"),
        ("prague", "CZ"),
        ("چک", "CZ"),
        ("romania", "RO"),
        ("bucharest", "RO"),
        ("رومانی", "RO"),
        ("bulgaria", "BG"),
        ("sofia", "BG"),
        ("بلغارستان", "BG"),
        ("hungary", "HU"),
        ("budapest", "HU"),
        ("مجارستان", "HU"),
        ("luxembourg", "LU"),
        ("لوکزامبورگ", "LU"),
        ("estonia", "EE"),
        ("tallinn", "EE"),
        ("استونی", "EE"),
        ("latvia", "LV"),
        ("riga", "LV"),
        ("لتونی", "LV"),
        ("lithuania", "LT"),
        ("vilnius", "LT"),
        ("لیتوانی", "LT"),
        ("greece", "GR"),
        ("athens", "GR"),
        ("یونان", "GR"),
        ("portugal", "PT"),
        ("lisbon", "PT"),
        ("پرتغال", "PT"),
        ("hong kong", "HK"),
        ("هنگ کنگ", "HK"),
        ("هنگ‌کنگ", "HK"),
        ("korea", "KR"),
        ("seoul", "KR"),
        ("taiwan", "TW"),
        ("taipei", "TW"),
        ("تایوان", "TW"),
        ("australia", "AU"),
        ("sydney", "AU"),
        ("melbourne", "AU"),
        ("استرالیا", "AU"),
        ("brazil", "BR"),
        ("sao paulo", "BR"),
        ("برزیل", "BR"),
        ("india", "IN"),
        ("mumbai", "IN"),
        ("هند", "IN"),
        ("armenia", "AM"),
        ("yerevan", "AM"),
        ("ارمنستان", "AM"),
        ("azerbaijan", "AZ"),
        ("baku", "AZ"),
        ("آذربایجان", "AZ"),
        ("georgia", "GE"),
        ("tbilisi", "GE"),
        ("گرجستان", "GE"),
        ("kazakhstan", "KZ"),
        ("almaty", "KZ"),
        ("قزاقستان", "KZ"),
        ("moldova", "MD"),
        ("مولداوی", "MD"),
        ("south africa", "ZA"),
        ("آفریقای جنوبی", "ZA"),
        ("slovakia", "SK"),
        ("bratislava", "SK"),
        ("اسلواکی", "SK"),
        ("serbia", "RS"),
        ("belgrade", "RS"),
        ("صربستان", "RS"),
        ("croatia", "HR"),
        ("zagreb", "HR"),
        ("کرواسی", "HR"),
        ("slovenia", "SI"),
        ("اسلوونی", "SI"),
        ("cyprus", "CY"),
        ("قبرس", "CY"),
        ("iceland", "IS"),
        ("ایسلند", "IS"),
        ("qatar", "QA"),
        ("doha", "QA"),
        ("قطر", "QA"),
        ("oman", "OM"),
        ("muscat", "OM"),
        ("عمان", "OM"),
        ("saudi", "SA"),
        ("riyadh", "SA"),
        ("عربستان", "SA"),
        ("bahrain", "BH"),
        ("بحرین", "BH"),
        ("kuwait", "KW"),
        ("کویت", "KW"),
        ("belarus", "BY"),
        ("بلاروس", "BY"),
        ("uzbekistan", "UZ"),
        ("ازبکستان", "UZ"),
        ("china", "CN"),
        ("shanghai", "CN"),
        ("beijing", "CN"),
        ("چین", "CN"),
        ("malaysia", "MY"),
        ("مالزی", "MY"),
        ("thailand", "TH"),
        ("تایلند", "TH"),
        ("vietnam", "VN"),
        ("ویتنام", "VN"),
        ("indonesia", "ID"),
        ("اندونزی", "ID"),
        ("philippines", "PH"),
        ("فیلیپین", "PH"),
        ("new zealand", "NZ"),
        ("نیوزیلند", "NZ"),
        ("mexico", "MX"),
        ("مکزیک", "MX"),
        ("argentina", "AR"),
        ("آرژانتین", "AR"),
        ("chile", "CL"),
        ("شیلی", "CL"),
        ("egypt", "EG"),
        ("مصر", "EG"),
        ("iran", "IR"),
        ("tehran", "IR"),
        ("ایران", "IR"),
        ("تهران", "IR"),
    ];
    for &(kw, code) in KEYWORDS {
        if lower.contains(kw) {
            return Some(code.to_string());
        }
    }

    // 2. Bounded UPPERCASE ISO / alias tokens (e.g. `DE`, `DE¹`, `DE2`, `UK`, `USA`, `NL²`)
    // Splitting on non-ASCII-alphabetic characters cleanly isolates `DE` from `DE¹` or `US-1`.
    for token in text.split(|c: char| !c.is_ascii_alphabetic()) {
        if token.len() < 2 || token.len() > 3 {
            continue;
        }
        if !token.chars().all(|c| c.is_ascii_uppercase()) {
            continue;
        }
        let mapped = match token {
            "UK" | "GB" => Some("GB"),
            "USA" | "US" => Some("US"),
            "UAE" | "AE" => Some("AE"),
            "DE" | "NL" | "SE" | "AT" | "TR" | "FI" | "FR" | "CH" | "CA" | "JP" | "SG" | "IT"
            | "ES" | "PL" | "RU" | "UA" | "NO" | "DK" | "BE" | "IE" | "CZ" | "RO" | "BG" | "HU"
            | "LU" | "EE" | "LV" | "LT" | "GR" | "PT" | "HK" | "KR" | "TW" | "AU" | "BR" | "IN"
            | "AM" | "AZ" | "GE" | "KZ" | "MD" | "ZA" | "IR" | "SK" | "RS" | "HR" | "SI" | "CY"
            | "IS" | "QA" | "OM" | "SA" | "BH" | "KW" | "BY" | "UZ" | "CN" | "MY" | "TH" | "VN"
            | "ID" | "PH" | "NZ" | "MX" | "AR" | "CL" | "EG" => Some(token),
            _ => None,
        };
        if let Some(code) = mapped {
            return Some(code.to_string());
        }
    }

    None
}

/// Returns a crisp localized short country name for map route labels (`ایران ← آلمان` / `IR → DE`).
pub fn country_display_name(code: &str, persian: bool) -> &'static str {
    let cc = code.trim();
    if !persian {
        return match cc {
            "IR" => "Iran",
            "DE" => "Germany",
            "NL" => "Netherlands",
            "GB" | "UK" => "UK",
            "US" => "USA",
            "SE" => "Sweden",
            "FI" => "Finland",
            "AT" => "Austria",
            "TR" => "Turkey",
            "FR" => "France",
            "CH" => "Switzerland",
            "CA" => "Canada",
            "JP" => "Japan",
            "SG" => "Singapore",
            "AE" => "UAE",
            "IT" => "Italy",
            "ES" => "Spain",
            "PL" => "Poland",
            "RU" => "Russia",
            "UA" => "Ukraine",
            "NO" => "Norway",
            "DK" => "Denmark",
            "BE" => "Belgium",
            "IE" => "Ireland",
            "CZ" => "Czechia",
            "RO" => "Romania",
            "BG" => "Bulgaria",
            "HU" => "Hungary",
            "AU" => "Australia",
            "KR" => "Korea",
            "HK" => "Hong Kong",
            "TW" => "Taiwan",
            "IN" => "India",
            "BR" => "Brazil",
            "AM" => "Armenia",
            "AZ" => "Azerbaijan",
            "GE" => "Georgia",
            "KZ" => "Kazakhstan",
            _ => "Exit",
        };
    }
    match cc {
        "IR" => "ایران",
        "DE" => "آلمان",
        "NL" => "هلند",
        "GB" | "UK" => "انگلیس",
        "US" => "آمریکا",
        "SE" => "سوئد",
        "FI" => "فنلاند",
        "AT" => "اتریش",
        "TR" => "ترکیه",
        "FR" => "فرانسه",
        "CH" => "سوئیس",
        "CA" => "کانادا",
        "JP" => "ژاپن",
        "SG" => "سنگاپور",
        "AE" => "امارات",
        "IT" => "ایتالیا",
        "ES" => "اسپانیا",
        "PL" => "لهستان",
        "RU" => "روسیه",
        "UA" => "اوکراین",
        "NO" => "نروژ",
        "DK" => "دانمارک",
        "BE" => "بلژیک",
        "IE" => "ایرلند",
        "CZ" => "چک",
        "SK" => "اسلواکی",
        "RO" => "رومانی",
        "BG" => "بلغارستان",
        "HU" => "مجارستان",
        "LU" => "لوکزامبورگ",
        "EE" => "استونی",
        "LV" => "لتونی",
        "LT" => "لیتوانی",
        "GR" => "یونان",
        "PT" => "پرتغال",
        "RS" => "صربستان",
        "HR" => "کرواسی",
        "SI" => "اسلوونی",
        "CY" => "قبرس",
        "IS" => "ایسلند",
        "QA" => "قطر",
        "OM" => "عمان",
        "SA" => "عربستان",
        "BH" => "بحرین",
        "KW" => "کویت",
        "AU" => "استرالیا",
        "NZ" => "نیوزیلند",
        "KR" => "کره جنوبی",
        "HK" => "هنگ‌کنگ",
        "TW" => "تایوان",
        "CN" => "چین",
        "IN" => "هند",
        "MY" => "مالزی",
        "TH" => "تایلند",
        "BR" => "برزیل",
        "MX" => "مکزیک",
        "AR" => "آرژانتین",
        "ZA" => "آفریقای جنوبی",
        "AM" => "ارمنستان",
        "AZ" => "آذربایجان",
        "GE" => "گرجستان",
        "KZ" => "قزاقستان",
        "MD" => "مولداوی",
        "BY" => "بلاروس",
        "UZ" => "ازبکستان",
        _ => "مقصد",
    }
}

fn fill_circle(p: &mut cpui::Painter<'_>, cx: f32, cy: f32, r: f32, color: Color) {
    let mut path = Path::default();
    path.arc((cx, cy), r, 0.0, std::f32::consts::TAU);
    path.close();
    p.fill_path(&path, FillRule::NonZero, color);
}

fn fill_triangle(
    p: &mut cpui::Painter<'_>,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    color: Color,
) {
    let mut path = Path::default();
    path.move_to(a.0, a.1);
    path.line_to(b.0, b.1);
    path.line_to(c.0, c.1);
    path.close();
    p.fill_path(&path, FillRule::NonZero, color);
}

fn draw_h_tricolor(p: &mut cpui::Painter<'_>, w: f32, h: f32, top: Color, mid: Color, bot: Color) {
    let s = h / 3.0;
    p.rect(Rect::new(0.0, 0.0, w, s + 0.5), top);
    p.rect(Rect::new(0.0, s, w, s + 0.5), mid);
    p.rect(Rect::new(0.0, s * 2.0, w, h - s * 2.0), bot);
}

fn draw_v_tricolor(
    p: &mut cpui::Painter<'_>,
    w: f32,
    h: f32,
    left: Color,
    mid: Color,
    right: Color,
) {
    let s = w / 3.0;
    p.rect(Rect::new(0.0, 0.0, s + 0.5, h), left);
    p.rect(Rect::new(s, 0.0, s + 0.5, h), mid);
    p.rect(Rect::new(s * 2.0, 0.0, w - s * 2.0, h), right);
}

fn draw_nordic_cross(
    p: &mut cpui::Painter<'_>,
    w: f32,
    h: f32,
    bg: Color,
    cross: Color,
    inner: Option<Color>,
) {
    p.rect(Rect::new(0.0, 0.0, w, h), bg);
    let cx = w * 0.34;
    let cy = h * 0.5;
    let bw = h * 0.24;
    p.rect(Rect::new(cx - bw * 0.5, 0.0, bw, h), cross);
    p.rect(Rect::new(0.0, cy - bw * 0.5, w, bw), cross);
    if let Some(ic) = inner {
        let ibw = bw * 0.52;
        p.rect(Rect::new(cx - ibw * 0.5, 0.0, ibw, h), ic);
        p.rect(Rect::new(0.0, cy - ibw * 0.5, w, ibw), ic);
    }
}

/// Renders a crisp 24×16 rounded vector country flag (or a styled 2-letter ISO pill if unlisted).
pub fn country_flag_canvas(ui: &mut Ui<'_>, code: &str) {
    let pal = theme::palette();
    let cc = code.trim().to_ascii_uppercase();

    ui.canvas(24, 16).rounded(3).paint(move |p| {
        let (w, h) = p.size();
        let white = Color::hex(0xFFFFFF);
        let black = Color::hex(0x111827);
        let red = Color::hex(0xDC2626);
        let crimson = Color::hex(0xB91C1C);
        let blue = Color::hex(0x1D4ED8);
        let navy = Color::hex(0x1E3A8A);
        let sky = Color::hex(0x0EA5E9);
        let yellow = Color::hex(0xFACC15);
        let gold = Color::hex(0xF59E0B);
        let green = Color::hex(0x16A34A);
        let dark_green = Color::hex(0x15803D);

        match cc.as_str() {
            "DE" => draw_h_tricolor(p, w, h, black, Color::hex(0xDD0000), Color::hex(0xFFCE00)),
            "NL" => draw_h_tricolor(p, w, h, Color::hex(0xAE1C28), white, Color::hex(0x21468B)),
            "LU" => draw_h_tricolor(p, w, h, Color::hex(0xEA141D), white, Color::hex(0x51ADDA)),
            "AT" => draw_h_tricolor(p, w, h, Color::hex(0xED2939), white, Color::hex(0xED2939)),
            "RU" => draw_h_tricolor(p, w, h, white, Color::hex(0x0039A6), Color::hex(0xD52B1E)),
            "BG" => draw_h_tricolor(p, w, h, white, Color::hex(0x00966E), Color::hex(0xD62612)),
            "HU" => draw_h_tricolor(p, w, h, Color::hex(0xCD2A3E), white, Color::hex(0x436F4D)),
            "EE" => draw_h_tricolor(p, w, h, Color::hex(0x0072CE), black, white),
            "LT" => draw_h_tricolor(p, w, h, Color::hex(0xFDB913), Color::hex(0x006A44), Color::hex(0xC1272D)),
            "AM" => draw_h_tricolor(p, w, h, Color::hex(0xD90012), Color::hex(0x0033A0), Color::hex(0xF2A800)),
            "AZ" => {
                draw_h_tricolor(p, w, h, Color::hex(0x00B5E2), Color::hex(0xEF3340), Color::hex(0x509E2F));
                fill_circle(p, w * 0.5, h * 0.5, 2.0, white);
            }
            "IR" => {
                draw_h_tricolor(p, w, h, Color::hex(0x239F40), white, Color::hex(0xDA0000));
                fill_circle(p, w * 0.5, h * 0.5, 1.8, Color::hex(0xDA0000));
            }
            "IN" => {
                draw_h_tricolor(p, w, h, Color::hex(0xFF9933), white, Color::hex(0x138808));
                fill_circle(p, w * 0.5, h * 0.5, 1.8, navy);
            }
            "ES" => {
                p.rect(Rect::new(0.0, 0.0, w, h * 0.25), Color::hex(0xAA151B));
                p.rect(Rect::new(0.0, h * 0.25, w, h * 0.50), Color::hex(0xF1BF00));
                p.rect(Rect::new(0.0, h * 0.75, w, h * 0.25), Color::hex(0xAA151B));
                p.rect(Rect::new(w * 0.24, h * 0.36, 3.0, 4.5), Color::hex(0xAA151B));
            }
            "LV" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0x9E3039));
                p.rect(Rect::new(0.0, h * 0.4, w, h * 0.2), white);
            }
            "PL" => {
                p.rect(Rect::new(0.0, 0.0, w, h * 0.5), white);
                p.rect(Rect::new(0.0, h * 0.5, w, h * 0.5), Color::hex(0xDC143C));
            }
            "UA" => {
                p.rect(Rect::new(0.0, 0.0, w, h * 0.5), Color::hex(0x0057B7));
                p.rect(Rect::new(0.0, h * 0.5, w, h * 0.5), Color::hex(0xFFD700));
            }
            "SG" => {
                p.rect(Rect::new(0.0, 0.0, w, h * 0.5), Color::hex(0xEF3340));
                p.rect(Rect::new(0.0, h * 0.5, w, h * 0.5), white);
                fill_circle(p, 5.5, 4.0, 2.6, white);
                fill_circle(p, 6.7, 4.0, 2.2, Color::hex(0xEF3340));
            }
            "FR" => draw_v_tricolor(p, w, h, Color::hex(0x002395), white, Color::hex(0xED2939)),
            "IT" => draw_v_tricolor(p, w, h, Color::hex(0x009246), white, Color::hex(0xCE2B37)),
            "BE" => draw_v_tricolor(p, w, h, black, Color::hex(0xFDDA24), Color::hex(0xEF3340)),
            "IE" => draw_v_tricolor(p, w, h, Color::hex(0x169B62), white, Color::hex(0xFF883E)),
            "RO" => draw_v_tricolor(p, w, h, Color::hex(0x002B7F), Color::hex(0xFCD116), Color::hex(0xCE1126)),
            "MD" => {
                draw_v_tricolor(p, w, h, Color::hex(0x0046AE), Color::hex(0xFFD200), Color::hex(0xCC092F));
                p.rect(Rect::new(w * 0.44, h * 0.34, 2.8, 5.0), Color::hex(0x92400E));
            }
            "CA" => {
                p.rect(Rect::new(0.0, 0.0, w * 0.25, h), red);
                p.rect(Rect::new(w * 0.25, 0.0, w * 0.50, h), white);
                p.rect(Rect::new(w * 0.75, 0.0, w * 0.25, h), red);
                fill_circle(p, w * 0.5, h * 0.48, 3.0, red);
                p.rect(Rect::new(w * 0.5 - 0.6, h * 0.62, 1.2, 3.2), red);
            }
            "SE" => draw_nordic_cross(p, w, h, Color::hex(0x006AA7), Color::hex(0xFECC00), None),
            "FI" => draw_nordic_cross(p, w, h, white, Color::hex(0x003580), None),
            "DK" => draw_nordic_cross(p, w, h, Color::hex(0xC60C30), white, None),
            "NO" => draw_nordic_cross(p, w, h, Color::hex(0xBA0C2F), white, Some(Color::hex(0x00205B))),
            "CH" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0xD52B1E));
                p.rect(Rect::new(w * 0.5 - 1.6, h * 0.20, 3.2, h * 0.60), white);
                p.rect(Rect::new(w * 0.5 - 4.8, h * 0.5 - 1.6, 9.6, 3.2), white);
            }
            "GB" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0x012169));
                p.line((0.0, 0.0), (w, h), 3.4, white);
                p.line((w, 0.0), (0.0, h), 3.4, white);
                p.line((0.0, 0.0), (w, h), 1.4, Color::hex(0xC8102E));
                p.line((w, 0.0), (0.0, h), 1.4, Color::hex(0xC8102E));
                p.rect(Rect::new(w * 0.5 - 2.4, 0.0, 4.8, h), white);
                p.rect(Rect::new(0.0, h * 0.5 - 2.4, w, 4.8), white);
                p.rect(Rect::new(w * 0.5 - 1.4, 0.0, 2.8, h), Color::hex(0xC8102E));
                p.rect(Rect::new(0.0, h * 0.5 - 1.4, w, 2.8), Color::hex(0xC8102E));
            }
            "US" => {
                p.rect(Rect::new(0.0, 0.0, w, h), white);
                let stripe_h = h / 7.0;
                for i in 0..7 {
                    if i % 2 == 0 {
                        p.rect(
                            Rect::new(0.0, i as f32 * stripe_h, w, stripe_h + 0.3),
                            Color::hex(0xB22234),
                        );
                    }
                }
                p.rect(Rect::new(0.0, 0.0, w * 0.45, stripe_h * 4.0), Color::hex(0x3C3B6E));
                for r in 0..3 {
                    for c in 0..3 {
                        p.rect(
                            Rect::new(1.8 + c as f32 * 3.0, 1.6 + r as f32 * 2.6, 1.1, 1.1),
                            white,
                        );
                    }
                }
            }
            "TR" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0xE30A17));
                fill_circle(p, w * 0.40, h * 0.5, 4.2, white);
                fill_circle(p, w * 0.47, h * 0.5, 3.4, Color::hex(0xE30A17));
                fill_circle(p, w * 0.63, h * 0.5, 1.5, white);
            }
            "JP" => {
                p.rect(Rect::new(0.0, 0.0, w, h), white);
                fill_circle(p, w * 0.5, h * 0.5, 4.5, Color::hex(0xBC002D));
            }
            "KR" => {
                p.rect(Rect::new(0.0, 0.0, w, h), white);
                fill_circle(p, w * 0.5, h * 0.5, 4.2, Color::hex(0xCD2E3A));
                p.rect(Rect::new(w * 0.5 - 4.2, h * 0.5, 8.4, 4.2), Color::hex(0x0047A0));
                fill_circle(p, w * 0.5 - 2.0, h * 0.5, 2.0, Color::hex(0xCD2E3A));
                fill_circle(p, w * 0.5 + 2.0, h * 0.5, 2.0, Color::hex(0x0047A0));
            }
            "HK" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0xDE2910));
                fill_circle(p, w * 0.5, h * 0.5, 3.4, white);
                fill_circle(p, w * 0.5, h * 0.5, 1.2, Color::hex(0xDE2910));
            }
            "TW" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0xFE0000));
                p.rect(Rect::new(0.0, 0.0, w * 0.5, h * 0.52), Color::hex(0x000095));
                fill_circle(p, w * 0.25, h * 0.26, 2.4, white);
            }
            "AE" => {
                draw_h_tricolor(p, w, h, Color::hex(0x00732F), white, black);
                p.rect(Rect::new(0.0, 0.0, w * 0.26, h), Color::hex(0xFF0000));
            }
            "CZ" => {
                p.rect(Rect::new(0.0, 0.0, w, h * 0.5), white);
                p.rect(Rect::new(0.0, h * 0.5, w, h * 0.5), Color::hex(0xD7141A));
                fill_triangle(p, (0.0, 0.0), (w * 0.5, h * 0.5), (0.0, h), Color::hex(0x11457E));
            }
            "GR" => {
                let sh = h / 7.0;
                p.rect(Rect::new(0.0, 0.0, w, h), white);
                for i in 0..7 {
                    if i % 2 == 0 {
                        p.rect(Rect::new(0.0, i as f32 * sh, w, sh + 0.3), Color::hex(0x0D5EAF));
                    }
                }
                p.rect(Rect::new(0.0, 0.0, w * 0.42, sh * 4.0), Color::hex(0x0D5EAF));
                p.rect(Rect::new(w * 0.17, 0.0, 2.0, sh * 4.0), white);
                p.rect(Rect::new(0.0, sh * 1.6, w * 0.42, 2.0), white);
            }
            "PT" => {
                p.rect(Rect::new(0.0, 0.0, w * 0.4, h), Color::hex(0x006600));
                p.rect(Rect::new(w * 0.4, 0.0, w * 0.6, h), Color::hex(0xFF0000));
                fill_circle(p, w * 0.4, h * 0.5, 3.0, gold);
            }
            "GE" => {
                p.rect(Rect::new(0.0, 0.0, w, h), white);
                p.rect(Rect::new(w * 0.5 - 1.5, 0.0, 3.0, h), red);
                p.rect(Rect::new(0.0, h * 0.5 - 1.5, w, 3.0), red);
                for (qx, qy) in [(5.0, 3.5), (19.0, 3.5), (5.0, 12.5), (19.0, 12.5)] {
                    p.rect(Rect::new(qx - 1.0, qy - 1.0, 2.0, 2.0), red);
                }
            }
            "KZ" => {
                p.rect(Rect::new(0.0, 0.0, w, h), sky);
                fill_circle(p, w * 0.52, h * 0.48, 3.2, yellow);
                p.rect(Rect::new(2.0, 2.0, 1.5, h - 4.0), yellow);
            }
            "BR" => {
                p.rect(Rect::new(0.0, 0.0, w, h), dark_green);
                let mut diamond = Path::default();
                diamond.move_to(w * 0.5, 2.0);
                diamond.line_to(w - 3.0, h * 0.5);
                diamond.line_to(w * 0.5, h - 2.0);
                diamond.line_to(3.0, h * 0.5);
                diamond.close();
                p.fill_path(&diamond, FillRule::NonZero, yellow);
                fill_circle(p, w * 0.5, h * 0.5, 3.0, blue);
            }
            "AU" => {
                p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0x00008B));
                p.rect(Rect::new(0.0, 0.0, w * 0.48, h * 0.52), Color::hex(0x012169));
                p.rect(Rect::new(w * 0.21, 0.0, 1.8, h * 0.52), white);
                p.rect(Rect::new(0.0, h * 0.21, w * 0.48, 1.8), white);
                p.rect(Rect::new(w * 0.23, 0.0, 1.0, h * 0.52), crimson);
                p.rect(Rect::new(0.0, h * 0.23, w * 0.48, 1.0), crimson);
                for (sx, sy) in [(17.5, 4.5), (19.5, 8.5), (15.5, 11.5), (6.0, 11.5)] {
                    p.rect(Rect::new(sx, sy, 1.5, 1.5), white);
                }
            }
            "ZA" => {
                p.rect(Rect::new(0.0, 0.0, w, h * 0.5), Color::hex(0xDE3831));
                p.rect(Rect::new(0.0, h * 0.5, w, h * 0.5), Color::hex(0x002395));
                p.rect(Rect::new(0.0, h * 0.36, w, h * 0.28), green);
                fill_triangle(p, (0.0, 0.0), (w * 0.45, h * 0.5), (0.0, h), green);
                fill_triangle(p, (0.0, 2.5), (w * 0.28, h * 0.5), (0.0, h - 2.5), black);
            }
            _ => {
                // Sleek ISO code badge fallback for any less common country code
                p.rounded(Rect::new(0.0, 0.0, w, h), 3.0, pal.surface_elevated);
                let font = Font::ui(9.0);
                let label: String = cc.chars().take(2).collect();
                let tw = p.measure(font, &label);
                p.text(font, ((w - tw) * 0.5, 3.0), &label, pal.text);
            }
        }

        // Crisp subtle hairline border so dark-top/white-top flags stay sharply framed in both themes
        let frame = pal.border_strong.alpha(0.55);
        p.line((0.0, 0.5), (w, 0.5), 1.0, frame);
        p.line((0.0, h - 0.5), (w, h - 0.5), 1.0, frame);
        p.line((0.5, 0.0), (0.5, h), 1.0, frame);
        p.line((w - 0.5, 0.0), (w - 0.5, h), 1.0, frame);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_regional_indicator_flags_and_cleans_names() {
        assert_eq!(
            extract_country_and_clean_name("🇩🇪DE¹"),
            (Some("DE".into()), "DE¹".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇬🇧UK"),
            (Some("GB".into()), "UK".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇳🇱NL²"),
            (Some("NL".into()), "NL²".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇩🇪DE³ ایرانسل"),
            (Some("DE".into()), "DE³ ایرانسل".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇺🇸USA"),
            (Some("US".into()), "USA".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇦🇹AT"),
            (Some("AT".into()), "AT".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇸🇪SE"),
            (Some("SE".into()), "SE".into())
        );
        assert_eq!(
            extract_country_and_clean_name("🇹🇷TR"),
            (Some("TR".into()), "TR".into())
        );
    }

    #[test]
    fn detects_country_keywords_without_false_positives() {
        assert_eq!(
            extract_country_and_clean_name("Germany REALITY"),
            (Some("DE".into()), "Germany REALITY".into())
        );
        assert_eq!(
            extract_country_and_clean_name("Netherlands Hysteria2"),
            (Some("NL".into()), "Netherlands Hysteria2".into())
        );
        assert_eq!(
            extract_country_and_clean_name("سرور فنلاند ۱"),
            (Some("FI".into()), "سرور فنلاند ۱".into())
        );
        assert_eq!(
            extract_country_and_clean_name("نام سرویس: LoneShield_Emad2"),
            (None, "نام سرویس: LoneShield_Emad2".into())
        );
        // Lowercase English words like "at" or "in" must NOT trigger Austria/India!
        assert_eq!(
            extract_country_and_clean_name("fast server in europe at night"),
            (None, "fast server in europe at night".into())
        );
    }
}
