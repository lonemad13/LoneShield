//! Bilingual English / Persian localization powered by CPUI's built-in Fluent (`cpui::i18n`).
//! Includes a compile-checked completeness test verifying 100% EN/FA key & variable parity.

use crate::state::Language;
use cpui::i18n::Translations;
use cpui::{Align, Locale};
use std::sync::atomic::{AtomicBool, Ordering};

static CURRENT_RTL: AtomicBool = AtomicBool::new(false);

pub fn persian_locale() -> Locale {
    let mut fa = Locale::en();
    fa.ok = "تایید";
    fa.cancel = "لغو";
    fa.close = "بستن";
    fa.copy = "کپی";
    fa.cut = "برش";
    fa.paste = "چسباندن";
    fa.select_all = "انتخاب همه";
    fa.decrease = "کاهش";
    fa.increase = "افزایش";
    fa.clear = "پاک کردن";
    fa.show_password = "نمایش رمز عبور";
    fa.hide_password = "پنهان کردن رمز عبور";
    fa.search = "جستجو…";
    fa.no_results = "موردی یافت نشد";
    fa.steps = "مراحل";
    fa.step_done = "{step} (انجام شد)";
    fa.step_failed = "{step} (خطا)";
    fa.open_file = "باز کردن فایل";
    fa.week_starts_on_sunday = false;
    fa.twelve_hour_clock = false;
    fa
}

pub fn build_translations() -> Translations {
    Translations::new()
        .add("en-US", include_str!("../../locales/en-US/app.ftl"))
        .add("fa-IR", include_str!("../../locales/fa-IR/app.ftl"))
        .locale("fa-IR", persian_locale())
}

pub fn install_translations(initial: Language) {
    build_translations().install();
    // Explicitly activate the user's saved language instead of letting `install()` default to OS locale!
    cpui::i18n::set_language(initial.tag());
    set_rtl_flag(initial.is_rtl());
}

pub fn set_rtl_flag(rtl: bool) {
    CURRENT_RTL.store(rtl, Ordering::Relaxed);
}

pub fn is_rtl() -> bool {
    CURRENT_RTL.load(Ordering::Relaxed)
}

/// Returns true if the first strong Unicode Bidi character in `text` is Right-to-Left
/// (Persian/Arabic/Hebrew or explicit RLM `\u{200F}`).
pub fn starts_rtl(text: &str) -> bool {
    for ch in text.chars() {
        if ch == '\u{200F}'
            || matches!(
                ch,
                '\u{0590}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'
            )
        {
            return true;
        }
        if ch.is_alphabetic() {
            return false;
        }
    }
    false
}

/// Returns the CPUI `Align` that places `text` on the physical RIGHT edge in RTL mode.
/// Because CPUI 0.3.0 treats `Align::Start`/`End` logically per paragraph Bidi direction,
/// RTL-leading strings align physically right with `Align::Start` while LTR-leading strings
/// align physically right with `Align::End`.
pub fn rtl_right_align(text: &str) -> Align {
    if starts_rtl(text) {
        Align::Start
    } else {
        Align::End
    }
}

/// Normalizes text for bilingual EN/FA search: Unicode lowercase, Arabic→Persian letter folding
/// (`ي/ى`→`ی`, `ك`→`ک`, `ة`→`ه`, `آ/أ/إ`→`ا`), and strips ZWNJ (`\u{200C}`) and diacritics.
pub fn normalize_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.trim().to_lowercase().chars() {
        match ch {
            '\u{200C}' | '\u{200F}' | '\u{200E}' | '\u{064B}'..='\u{065F}' | '\u{0670}' => {}
            'ي' | 'ى' => out.push('ی'),
            'ك' => out.push('ک'),
            'ة' => out.push('ه'),
            'آ' | 'أ' | 'إ' => out.push('ا'),
            c => out.push(c),
        }
    }
    out
}

/// Returns bilingual (English + Persian) search keywords for an ISO 3166-1 country code.
pub fn country_search_keywords(code: &str) -> &'static str {
    match code.to_ascii_uppercase().as_str() {
        "DE" => "de germany frankfurt المان فرانکفورت",
        "NL" => "nl netherlands amsterdam هلند امستردام",
        "GB" | "UK" => "gb uk united kingdom britain london انگلیس بریتانیا لندن",
        "US" => "us usa united states america امریکا آمریکا",
        "SE" => "se sweden stockholm سوئد استکهلم",
        "FI" => "fi finland helsinki فنلاند هلسینکی",
        "TR" => "tr turkey turkiye istanbul ترکیه استانبول",
        "AT" => "at austria vienna اتریش وین",
        "FR" => "fr france paris فرانسه پاریس",
        "CH" => "ch switzerland zurich سوئیس سوییس زوریخ",
        "IT" => "it italy milan rome ایتالیا میلان",
        "ES" => "es spain madrid اسپانیا مادرید",
        "PL" => "pl poland warsaw لهستان ورشو",
        "CZ" => "cz czech prague چک پراگ",
        "RO" => "ro romania bucharest رومانی",
        "BG" => "bg bulgaria sofia بلغارستان",
        "UA" => "ua ukraine kyiv اوکراین",
        "RU" => "ru russia moscow روسیه مسکو",
        "AE" => "ae uae dubai emirates امارات دبی",
        "SG" => "sg singapore سنگاپور",
        "JP" => "jp japan tokyo ژاپن توکیو",
        "KR" => "kr korea seoul کره سئول",
        "HK" => "hk hong kong هنگ کنگ",
        "CA" => "ca canada toronto کانادا",
        "AU" => "au australia sydney استرالیا",
        "IR" => "ir iran tehran ایران تهران",
        "NO" => "no norway oslo نروژ",
        "DK" => "dk denmark copenhagen دانمارک",
        "IE" => "ie ireland dublin ایرلند",
        "BE" => "be belgium brussels بلژیک",
        "HU" => "hu hungary budapest مجارستان",
        "LU" => "lu luxembourg لوکزامبورگ",
        "EE" => "ee estonia tallinn استونی",
        "LV" => "lv latvia riga لتونی",
        "LT" => "lt lithuania vilnius لیتوانی",
        "AZ" => "az azerbaijan baku اذربایجان باکو",
        "AM" => "am armenia yerevan ارمنستان",
        "GE" => "ge georgia tbilisi گرجستان",
        "MD" => "md moldova مولداوی",
        "IN" => "in india هند",
        "BR" => "br brazil برزیل",
        _ => "",
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_speed(bps: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bps as f64;
    if b >= MB {
        format!("{:.2} MB/s", b / MB)
    } else if b >= KB {
        format!("{:.1} KB/s", b / KB)
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        let secs = ms / 1000;
        if secs < 60 {
            format!("{secs}s")
        } else {
            let mins = secs / 60;
            let rem = secs % 60;
            format!("{mins}m {rem:02}s")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_have_zero_missing_or_mismatched_keys() {
        let issues = build_translations().check();
        assert_eq!(
            issues,
            Vec::<String>::new(),
            "EN/FA Fluent files must stay 100% synchronized"
        );
    }

    #[test]
    fn install_translations_respects_persian_startup_language() {
        let _guard = crate::ui::UI_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        install_translations(Language::Fa);
        assert!(is_rtl());
        assert_eq!(cpui::t!("nav-home").to_string(), "خانه");
        // Restore EN for subsequent tests
        install_translations(Language::En);
        assert!(!is_rtl());
        assert_eq!(cpui::t!("nav-home").to_string(), "Home");
    }

    #[test]
    fn rtl_right_align_handles_persian_and_latin_leading_strings() {
        assert!(starts_rtl("سرور DNS مستقیم"));
        assert_eq!(rtl_right_align("سرور DNS مستقیم"), Align::Start);
        assert!(!starts_rtl("DNS مستقیم"));
        assert_eq!(rtl_right_align("DNS مستقیم"), Align::End);
        assert!(!starts_rtl("192.168.1.42:10809"));
        assert_eq!(rtl_right_align("192.168.1.42:10809"), Align::End);
    }

    #[test]
    fn bilingual_search_normalization_folds_arabic_zwnj_and_countries() {
        assert_eq!(normalize_search("  كابُل‌ي  "), "کابلی");
        assert_eq!(normalize_search("آلمان"), "المان");
        assert!(normalize_search(country_search_keywords("DE")).contains(&normalize_search("آلمان")));
        assert!(normalize_search(country_search_keywords("DE")).contains("germany"));
        assert!(normalize_search(country_search_keywords("NL")).contains(&normalize_search("هلند")));
    }
}
