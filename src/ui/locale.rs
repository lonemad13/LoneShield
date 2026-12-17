//! Bilingual English / Persian localization powered by CPUI's built-in Fluent (`cpui::i18n`).
//! Includes a compile-checked completeness test verifying 100% EN/FA key & variable parity.

use crate::state::Language;
use cpui::i18n::Translations;
use cpui::Locale;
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
}
