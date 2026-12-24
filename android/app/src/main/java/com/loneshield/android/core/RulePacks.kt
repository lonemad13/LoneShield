package com.loneshield.android.core

import com.loneshield.android.model.RuleAction

data class BuiltinPack(
    val id: String,
    val titleEn: String,
    val titleFa: String,
    val descEn: String,
    val descFa: String,
    val action: RuleAction,
    val suffixes: List<String>,
)

object RulePacks {
    /**
     * Curated Iranian Android apps (messengers, banks, ride-hailing, stores, VOD, crypto).
     * When `iran_apps` pack is active in ALL_APPS mode, any installed package in this set
     * is automatically bypassed at Android VpnService level (`addDisallowedApplication`) for
     * zero latency and zero sing-box memory overhead!
     */
    val IRAN_ANDROID_PACKAGES: Set<String> = setOf(
        // Messengers
        "ir.eitaa.messenger",
        "ir.nasim",                  // Bale
        "app.rbmain.a",              // Rubika
        "ir.resaneh1.iptv",          // Rubika X
        "ir.shad.app",               // Shad
        "mobi.mmdt.ottplus",         // Soroush+
        "net.igap.android",          // iGap
        "com.gapafzar.messenger",    // Gap
        // Ride-hailing, Maps & Delivery
        "cab.snapp.passenger",
        "cab.snapp.driver",
        "com.zoodfood.android",      // SnappFood
        "ir.tapsi.passenger",
        "ir.tapsi.driver",
        "org.rajman.neshan.traffic.tehran.navigator", // Neshan
        "ir.balad",                  // Balad
        // E-commerce, Classifieds & Media
        "com.digikala",
        "ir.divar",
        "com.sheypoor.mobile",
        "ir.torob.android",
        "com.aparat",
        "com.aparat.filimo",
        "com.shatelland.namava.mobile",
        "com.telewebion",
        "ir.fidibo.android",
        "ir.mservices.market",       // Taaghche
        "com.farsitel.bazaar",       // Cafe Bazaar
        "ir.mika.myket",             // Myket
        // Iranian Banks & Payment Apps
        "com.samanpr.blu",           // BluBank
        "ir.asanpardakht.android",   // AP
        "com.sibche.top",
        "ir.top.android",
        "com.bm.hamrahbank",         // Bank Melli (Bam)
        "com.bmi.bam",
        "com.pmb.mobile",            // Bank Mellat
        "ir.tejaratbank.tata.mobile.android.tejarat",
        "com.saderat.mobilebank",
        "com.sepah.mobilebank",
        "ir.bankpasargad.mobilebank",
        "com.keshavarzi.mobilebank",
        "com.refah.mobilebank",
        "ir.ayandehbank.mobilebank",
        "ir.shahrbank.mobilebank",
        "com.parsian.mobilebank",
        "ir.samanbank.mobilebank",
        "com.tosan.mobilebank.ansar",
        "com.tosan.mobilebank.karafarin",
        "com.tosan.mobilebank.sina",
        "com.tosan.mobilebank.dey",
        "ir.nobitex.android",
        "ir.wallex.app",
        "com.ramzinex.app",
        "com.mofid.easytrader",
    )

    val ALL: List<BuiltinPack> = listOf(
        BuiltinPack(
            id = "iran_apps",
            titleEn = "Iranian Apps & Sites",
            titleFa = "اپلیکیشن‌ها و سایت‌های ایرانی",
            descEn = "Direct bypass for Iranian banks, messengers, stores & non-.ir Iranian domains",
            descFa = "عبور مستقیم همراه بانک‌ها، پیام‌رسان‌ها، اسنپ، دیجی‌کالا و دامنه‌های ایرانی غیر .ir",
            action = RuleAction.DIRECT,
            suffixes = listOf(
                "eitaa.com", "bale.ai", "igap.net", "skyroom.online",
                "digikala.com", "aparat.com", "filimo.com", "telewebion.com",
                "torob.com", "varzesh3.com", "sheypoor.com", "arvancloud.com",
                "fidibo.com", "taaghche.com", "neshan.org", "digiato.com",
                "yasdl.com", "downloadha.com", "softgozar.com", "p30world.com",
                "sarzamindownload.com",
            ),
        ),
        BuiltinPack(
            id = "adblock",
            titleEn = "Ads & Trackers",
            titleFa = "مسدودساز تبلیغات و ردیاب‌ها",
            descEn = "Blocks global & Iranian ad networks and analytics trackers",
            descFa = "مسدودسازی شبکه‌های تبلیغاتی و ردیاب‌های بین‌المللی و ایرانی",
            action = RuleAction.BLOCK,
            suffixes = listOf(
                "doubleclick.net", "googlesyndication.com", "googleadservices.com",
                "adservice.google.com", "pagead2.googlesyndication.com",
                "taboola.com", "outbrain.com", "adnxs.com", "adsrvr.org",
                "criteo.com", "yektanet.com", "sabavision.com", "tapsell.ir",
                "najva.com", "hotjar.com", "mixpanel.com",
            ),
        ),
        BuiltinPack(
            id = "ai",
            titleEn = "AI Services",
            titleFa = "سرویس‌های هوش مصنوعی",
            descEn = "Forces ChatGPT, Claude, Gemini, Perplexity, Grok & Cursor via proxy",
            descFa = "عبور قطعی ChatGPT، Claude، Gemini، Perplexity و Grok از پروکسی",
            action = RuleAction.PROXY,
            suffixes = listOf(
                "openai.com", "chatgpt.com", "oaistatic.com", "oaiusercontent.com",
                "anthropic.com", "claude.ai", "gemini.google.com", "aistudio.google.com",
                "generativelanguage.googleapis.com", "perplexity.ai", "x.ai", "grok.com",
                "cursor.sh", "cursor.com", "huggingface.co", "poe.com", "midjourney.com",
            ),
        ),
        BuiltinPack(
            id = "dev",
            titleEn = "Developer Tools",
            titleFa = "ابزارهای برنامه‌نویسی",
            descEn = "Routes GitHub, Docker, npm, crates.io, PyPI & JetBrains via proxy",
            descFa = "عبور GitHub، Docker، npm، crates.io و PyPI از پروکسی",
            action = RuleAction.PROXY,
            suffixes = listOf(
                "github.com", "githubusercontent.com", "githubassets.com", "gitlab.com",
                "docker.io", "docker.com", "npmjs.org", "npmjs.com", "crates.io",
                "rust-lang.org", "pypi.org", "pythonhosted.org", "golang.org",
                "pkg.go.dev", "jetbrains.com", "android.com", "gradle.org",
            ),
        ),
        BuiltinPack(
            id = "gaming_stores",
            titleEn = "Gaming Stores",
            titleFa = "فروشگاه‌های بازی",
            descEn = "Routes Steam, Epic Games, PlayStation, Xbox & Riot via proxy",
            descFa = "عبور Steam، Epic، PlayStation، Xbox و Riot از پروکسی",
            action = RuleAction.PROXY,
            suffixes = listOf(
                "steampowered.com", "steamcommunity.com", "steamstatic.com",
                "epicgames.com", "unrealengine.com", "battle.net", "blizzard.com",
                "riotgames.com", "ea.com", "playstation.com", "xbox.com",
            ),
        ),
    )

    fun byId(id: String): BuiltinPack? = ALL.find { it.id == id }
}
