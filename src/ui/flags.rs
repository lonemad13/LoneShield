//! Country detection & authentic high-DPI (3× Retina 72×48) official country flag rendering.
//! Windows intentionally omits color flag emojis from Segoe UI Emoji (rendering raw regional
//! indicator letter pairs like `DEDE¹` / `GBUK`). This module decodes flag emojis or country
//! names/codes into ISO 3166-1 alpha-2 codes, strips broken raw indicator glyphs from displayed
//! names, and renders authentic antialiased official PNG flags lazily decoded once per country.

use crate::ui::theme;
use cpui::{Bitmap, Font, Rect, Ui};
use std::sync::OnceLock;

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
            | "ID" | "PH" | "NZ" | "MX" | "AR" | "CL" | "EG" | "BA" | "AL" | "MK" | "IQ" | "IL"
            | "JO" | "PK" | "BD" | "MO" | "CO" | "MA" | "NG" | "KE" => Some(token),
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
    let cc = code.trim().to_ascii_uppercase();
    if !persian {
        return match cc.as_str() {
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
            "SK" => "Slovakia",
            "RO" => "Romania",
            "BG" => "Bulgaria",
            "HU" => "Hungary",
            "LU" => "Luxembourg",
            "EE" => "Estonia",
            "LV" => "Latvia",
            "LT" => "Lithuania",
            "GR" => "Greece",
            "PT" => "Portugal",
            "RS" => "Serbia",
            "HR" => "Croatia",
            "SI" => "Slovenia",
            "BA" => "Bosnia",
            "AL" => "Albania",
            "MK" => "N. Macedonia",
            "CY" => "Cyprus",
            "IS" => "Iceland",
            "MD" => "Moldova",
            "BY" => "Belarus",
            "QA" => "Qatar",
            "OM" => "Oman",
            "SA" => "Saudi Arabia",
            "BH" => "Bahrain",
            "KW" => "Kuwait",
            "IQ" => "Iraq",
            "IL" => "Israel",
            "JO" => "Jordan",
            "AU" => "Australia",
            "NZ" => "New Zealand",
            "KR" => "Korea",
            "HK" => "Hong Kong",
            "MO" => "Macau",
            "TW" => "Taiwan",
            "CN" => "China",
            "IN" => "India",
            "PK" => "Pakistan",
            "BD" => "Bangladesh",
            "MY" => "Malaysia",
            "TH" => "Thailand",
            "VN" => "Vietnam",
            "ID" => "Indonesia",
            "PH" => "Philippines",
            "BR" => "Brazil",
            "MX" => "Mexico",
            "CO" => "Colombia",
            "CL" => "Chile",
            "AR" => "Argentina",
            "EG" => "Egypt",
            "MA" => "Morocco",
            "NG" => "Nigeria",
            "KE" => "Kenya",
            "ZA" => "South Africa",
            "AM" => "Armenia",
            "AZ" => "Azerbaijan",
            "GE" => "Georgia",
            "KZ" => "Kazakhstan",
            "UZ" => "Uzbekistan",
            _ => "Exit",
        };
    }
    match cc.as_str() {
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
        "BA" => "بوسنی",
        "AL" => "آلبانی",
        "MK" => "مقدونیه",
        "CY" => "قبرس",
        "IS" => "ایسلند",
        "QA" => "قطر",
        "OM" => "عمان",
        "SA" => "عربستان",
        "BH" => "بحرین",
        "KW" => "کویت",
        "IQ" => "عراق",
        "IL" => "اسرائیل",
        "JO" => "اردن",
        "AU" => "استرالیا",
        "NZ" => "نیوزیلند",
        "KR" => "کره جنوبی",
        "HK" => "هنگ‌کنگ",
        "MO" => "ماکائو",
        "TW" => "تایوان",
        "CN" => "چین",
        "IN" => "هند",
        "PK" => "پاکستان",
        "BD" => "بنگلادش",
        "MY" => "مالزی",
        "TH" => "تایلند",
        "VN" => "ویتنام",
        "ID" => "اندونزی",
        "PH" => "فیلیپین",
        "BR" => "برزیل",
        "MX" => "مکزیک",
        "CO" => "کلمبیا",
        "CL" => "شیلی",
        "AR" => "آرژانتین",
        "EG" => "مصر",
        "MA" => "مراکش",
        "NG" => "نیجریه",
        "KE" => "کنیا",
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

macro_rules! embedded_flags {
    ($($code:literal => $file:literal),* $(,)?) => {
        #[cfg(test)]
        const ALL_EMBEDDED_FLAG_CODES: &[&str] = &[$($code),*];

        fn get_flag_bitmap(cc: &str) -> Option<&'static Bitmap> {
            let norm = if cc == "UK" { "GB" } else { cc };
            match norm {
                $(
                    $code => {
                        static CELL: OnceLock<Option<Bitmap>> = OnceLock::new();
                        CELL.get_or_init(|| {
                            Bitmap::from_png(include_bytes!(concat!(
                                "../../assets/flags/",
                                $file
                            )))
                            .ok()
                        })
                        .as_ref()
                    }
                )*
                _ => None,
            }
        }
    };
}

embedded_flags! {
    "IR" => "ir.png", "DE" => "de.png", "NL" => "nl.png", "BE" => "be.png", "LU" => "lu.png",
    "GB" => "gb.png", "IE" => "ie.png", "FR" => "fr.png", "CH" => "ch.png", "AT" => "at.png",
    "IT" => "it.png", "ES" => "es.png", "PT" => "pt.png", "PL" => "pl.png", "CZ" => "cz.png",
    "SK" => "sk.png", "HU" => "hu.png", "SI" => "si.png", "HR" => "hr.png", "RS" => "rs.png",
    "BA" => "ba.png", "AL" => "al.png", "MK" => "mk.png", "IS" => "is.png", "NO" => "no.png",
    "SE" => "se.png", "FI" => "fi.png", "DK" => "dk.png", "EE" => "ee.png", "LV" => "lv.png",
    "LT" => "lt.png", "RO" => "ro.png", "BG" => "bg.png", "GR" => "gr.png", "CY" => "cy.png",
    "MD" => "md.png", "UA" => "ua.png", "BY" => "by.png", "RU" => "ru.png", "TR" => "tr.png",
    "AM" => "am.png", "GE" => "ge.png", "AZ" => "az.png", "AE" => "ae.png", "QA" => "qa.png",
    "BH" => "bh.png", "KW" => "kw.png", "OM" => "om.png", "SA" => "sa.png", "IQ" => "iq.png",
    "IL" => "il.png", "JO" => "jo.png", "KZ" => "kz.png", "UZ" => "uz.png", "PK" => "pk.png",
    "IN" => "in.png", "BD" => "bd.png", "TH" => "th.png", "MY" => "my.png", "SG" => "sg.png",
    "VN" => "vn.png", "ID" => "id.png", "PH" => "ph.png", "HK" => "hk.png", "MO" => "mo.png",
    "TW" => "tw.png", "CN" => "cn.png", "KR" => "kr.png", "JP" => "jp.png", "AU" => "au.png",
    "NZ" => "nz.png", "US" => "us.png", "CA" => "ca.png", "MX" => "mx.png", "CO" => "co.png",
    "BR" => "br.png", "CL" => "cl.png", "AR" => "ar.png", "EG" => "eg.png", "MA" => "ma.png",
    "NG" => "ng.png", "KE" => "ke.png", "ZA" => "za.png",
}

/// Renders an authentic 24×16 rounded HiDPI (3× 72×48) official country flag image (lazily decoded
/// once per country with CPUI mipmap caching), or a crisp 2-letter ISO pill for unlisted codes.
pub fn country_flag_canvas(ui: &mut Ui<'_>, code: &str) {
    let cc = code.trim().to_ascii_uppercase();
    if let Some(bmp) = get_flag_bitmap(&cc) {
        ui.image(bmp).size(24, 16);
        return;
    }

    let pal = theme::palette();
    ui.canvas(24, 16).rounded(3).paint(move |p| {
        let (w, h) = p.size();
        p.rounded(Rect::new(0.0, 0.0, w, h), 3.0, pal.surface_elevated);
        let font = Font::ui(9.0);
        let label: String = cc.chars().take(2).collect();
        let tw = p.measure(font, &label);
        p.text(font, ((w - tw) * 0.5, 3.0), &label, pal.text);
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

    #[test]
    fn all_embedded_official_flags_decode_at_72x48() {
        assert_eq!(ALL_EMBEDDED_FLAG_CODES.len(), 83);
        for &cc in ALL_EMBEDDED_FLAG_CODES {
            let bmp = get_flag_bitmap(cc).unwrap_or_else(|| panic!("missing flag bitmap for {cc}"));
            assert_eq!(bmp.size(), (72, 48), "unexpected size for {cc}");
        }
        assert!(get_flag_bitmap("UK").is_some(), "UK alias must resolve to GB");
        assert!(get_flag_bitmap("ZZ").is_none());
    }

    #[test]
    fn all_embedded_flags_have_en_and_fa_display_names() {
        for &cc in ALL_EMBEDDED_FLAG_CODES {
            assert_ne!(
                country_display_name(cc, false),
                "Exit",
                "missing English display name for {cc}"
            );
            assert_ne!(
                country_display_name(cc, true),
                "مقصد",
                "missing Persian display name for {cc}"
            );
        }
    }
}
