package com.loneshield.android.core

import com.loneshield.android.model.Language

data class CountryInfo(
    val code: String,
    val emoji: String,
    val nameEn: String,
    val nameFa: String,
)

object CountryFlags {
    private val COUNTRIES = listOf(
        CountryInfo("DE", "\uD83C\uDDE9\uD83C\uDDEA", "Germany", "آلمان"),
        CountryInfo("NL", "\uD83C\uDDF3\uD83C\uDDF1", "Netherlands", "هلند"),
        CountryInfo("US", "\uD83C\uDDFA\uD83C\uDDF8", "United States", "آمریکا"),
        CountryInfo("GB", "\uD83C\uDDEC\uD83C\uDDE7", "United Kingdom", "انگلستان"),
        CountryInfo("FR", "\uD83C\uDDEB\uD83C\uDDF7", "France", "فرانسه"),
        CountryInfo("FI", "\uD83C\uDDEB\uD83C\uDDEE", "Finland", "فنلاند"),
        CountryInfo("SE", "\uD83C\uDDF8\uD83C\uDDEA", "Sweden", "سوئد"),
        CountryInfo("TR", "\uD83C\uDDF9\uD83C\uDDF7", "Turkey", "ترکیه"),
        CountryInfo("AE", "\uD83C\uDDE6\uD83C\uDDEA", "UAE", "امارات"),
        CountryInfo("AT", "\uD83C\uDDE6\uD83C\uDDF9", "Austria", "اتریش"),
        CountryInfo("CH", "\uD83C\uDDE8\uD83C\uDDED", "Switzerland", "سوئیس"),
        CountryInfo("CA", "\uD83C\uDDE8\uD83C\uDDE6", "Canada", "کانادا"),
        CountryInfo("SG", "\uD83C\uDDF8\uD83C\uDDEC", "Singapore", "سنگاپور"),
        CountryInfo("JP", "\uD83C\uDDEF\uD83C\uDDF5", "Japan", "ژاپن"),
        CountryInfo("IT", "\uD83C\uDDEE\uD83C\uDDF9", "Italy", "ایتالیا"),
        CountryInfo("ES", "\uD83C\uDDEA\uD83C\uDDF8", "Spain", "اسپانیا"),
        CountryInfo("PL", "\uD83C\uDDF5\uD83C\uDDF1", "Poland", "لهستان"),
        CountryInfo("RU", "\uD83C\uDDF7\uD83C\uDDFA", "Russia", "روسیه"),
        CountryInfo("IR", "\uD83C\uDDEE\uD83C\uDDF7", "Iran", "ایران"),
        CountryInfo("AU", "\uD83C\uDDE6\uD83C\uDDFA", "Australia", "استرالیا"),
        CountryInfo("HK", "\uD83C\uDDED\uD83C\uDDF0", "Hong Kong", "هنگ‌کنگ"),
        CountryInfo("KR", "\uD83C\uDDF0\uD83C\uDDF7", "South Korea", "کره جنوبی"),
        CountryInfo("IN", "\uD83C\uDDEE\uD83C\uDDF3", "India", "هند"),
        CountryInfo("NO", "\uD83C\uDDF3\uD83C\uDDF4", "Norway", "نروژ"),
        CountryInfo("RO", "\uD83C\uDDF7\uD83C\uDDF4", "Romania", "رومانی"),
        CountryInfo("CZ", "\uD83C\uDDE8\uD83C\uDDFF", "Czechia", "چک"),
        CountryInfo("BE", "\uD83C\uDDE7\uD83C\uDDEA", "Belgium", "بلژیک"),
        CountryInfo("IE", "\uD83C\uDDEE\uD83C\uDDEA", "Ireland", "ایرلند"),
        CountryInfo("UA", "\uD83C\uDDFA\uD83C\uDDE6", "Ukraine", "اوکراین"),
        CountryInfo("AM", "\uD83C\uDDE6\uD83C\uDDF2", "Armenia", "ارمنستان"),
        CountryInfo("GE", "\uD83C\uDDEC\uD83C\uDDEA", "Georgia", "گرجستان"),
        CountryInfo("BG", "\uD83C\uDDE7\uD83C\uDDEC", "Bulgaria", "بلغارستان"),
        CountryInfo("HU", "\uD83C\uDDED\uD83C\uDDFA", "Hungary", "مجارستان"),
        CountryInfo("DK", "\uD83C\uDDE9\uD83C\uDDF0", "Denmark", "دانمارک"),
        CountryInfo("PT", "\uD83C\uDDF5\uD83C\uDDF9", "Portugal", "پرتغال"),
        CountryInfo("GR", "\uD83C\uDDEC\uD83C\uDDF7", "Greece", "یونان"),
        CountryInfo("BR", "\uD83C\uDDE7\uD83C\uDDF7", "Brazil", "برزیل"),
        CountryInfo("IQ", "\uD83C\uDDEE\uD83C\uDDF6", "Iraq", "عراق"),
        CountryInfo("QA", "\uD83C\uDDF6\uD83C\uDDE6", "Qatar", "قطر"),
        CountryInfo("SA", "\uD83C\uDDF8\uD83C\uDDE6", "Saudi Arabia", "عربستان"),
    )

    private val BY_CODE = COUNTRIES.associateBy { it.code }

    private val KEYWORDS = listOf(
        "germany" to "DE", "frankfurt" to "DE", "hetzner" to "DE", "آلمان" to "DE", "المان" to "DE",
        "netherlands" to "NL", "amsterdam" to "NL", "هلند" to "NL",
        "united states" to "US", "usa" to "US", "new york" to "US", "dallas" to "US", "آمریکا" to "US", "امریکا" to "US",
        "united kingdom" to "GB", "london" to "GB", "england" to "GB", "انگلستان" to "GB", "انگلیس" to "GB",
        "france" to "FR", "paris" to "FR", "فرانسه" to "FR",
        "finland" to "FI", "helsinki" to "FI", "فنلاند" to "FI",
        "sweden" to "SE", "stockholm" to "SE", "سوئد" to "SE",
        "turkey" to "TR", "istanbul" to "TR", "ترکیه" to "TR",
        "emirates" to "AE", "dubai" to "AE", "uae" to "AE", "امارات" to "AE", "دبی" to "AE",
        "austria" to "AT", "vienna" to "AT", "اتریش" to "AT",
        "switzerland" to "CH", "zurich" to "CH", "سوئیس" to "CH",
        "canada" to "CA", "toronto" to "CA", "کانادا" to "CA",
        "singapore" to "SG", "سنگاپور" to "SG",
        "japan" to "JP", "tokyo" to "JP", "ژاپن" to "JP",
        "italy" to "IT", "milan" to "IT", "ایتالیا" to "IT",
        "spain" to "ES", "madrid" to "ES", "اسپانیا" to "ES",
        "poland" to "PL", "warsaw" to "PL", "لهستان" to "PL",
        "russia" to "RU", "moscow" to "RU", "روسیه" to "RU",
        "iran" to "IR", "tehran" to "IR", "ایران" to "IR",
    )

    fun emojiForCode(code: String?): String {
        val c = code?.trim()?.uppercase() ?: return "\uD83C\uDF10"
        if (c.length != 2 || !c[0].isLetter() || !c[1].isLetter()) return "\uD83C\uDF10"
        val first = 0x1F1E6 + (c[0] - 'A')
        val second = 0x1F1E6 + (c[1] - 'A')
        return String(Character.toChars(first)) + String(Character.toChars(second))
    }

    fun detectCode(name: String): String? {
        // 1. Check Regional Indicator flag emojis inside the name
        var i = 0
        while (i < name.length) {
            val cp1 = name.codePointAt(i)
            val len1 = Character.charCount(cp1)
            if (cp1 in 0x1F1E6..0x1F1FF && i + len1 < name.length) {
                val cp2 = name.codePointAt(i + len1)
                if (cp2 in 0x1F1E6..0x1F1FF) {
                    val code = "${('A' + (cp1 - 0x1F1E6))}${('A' + (cp2 - 0x1F1E6))}"
                    if (BY_CODE.containsKey(code)) return code
                    return code
                }
            }
            i += len1
        }
        val lower = name.lowercase()
        for ((kw, code) in KEYWORDS) {
            if (lower.contains(kw)) return code
        }
        // 2. Check standalone 2-letter code tokens (e.g. "DE1", "UK", "NL-2")
        val upper = name.uppercase()
        val match = Regex("(?:^|[^A-Z])(UK|DE|NL|US|GB|FR|FI|SE|TR|AE|AT|CH|CA|SG|JP|IT|ES|PL|RU|IR|AU|HK|KR|IN|NO|RO|CZ|BE|IE|UA|AM|GE|BG|HU|DK|PT|GR|BR|IQ|QA|SA)(?:[^A-Z]|$)").find(upper)
        val tok = match?.groupValues?.getOrNull(1)
        return when (tok) {
            "UK" -> "GB"
            else -> tok
        }
    }

    fun cleanName(name: String): String {
        // Strip leading regional indicator emoji to avoid double flag rendering in cards
        val sb = StringBuilder(name.length)
        var i = 0
        while (i < name.length) {
            val cp = name.codePointAt(i)
            val len = Character.charCount(cp)
            if (cp !in 0x1F1E6..0x1F1FF) {
                sb.appendCodePoint(cp)
            }
            i += len
        }
        return sb.toString().trim().ifEmpty { name.trim() }
    }

    fun displayCountry(code: String?, lang: Language): String {
        val info = code?.uppercase()?.let { BY_CODE[it] } ?: return code?.uppercase() ?: ""
        return if (lang == Language.FA) info.nameFa else info.nameEn
    }
}
