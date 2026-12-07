//! Small, exhaustive-at-the-UI-boundary English/Persian message table.
//! Technical values (addresses, protocol names, server names and log data) remain untouched.
use std::sync::atomic::{AtomicBool, Ordering};

static PERSIAN: AtomicBool = AtomicBool::new(false);

pub fn set_language(language: &str) {
    PERSIAN.store(language == "fa", Ordering::Relaxed);
}

pub fn is_persian() -> bool {
    PERSIAN.load(Ordering::Relaxed)
}

pub fn framework_locale(language: &str) -> cpui::Locale {
    let mut locale = cpui::Locale::en();
    if language == "fa" {
        locale.ok = "تأیید";
        locale.cancel = "لغو";
        locale.cut = "برش";
        locale.copy = "کپی";
        locale.paste = "جای‌گذاری";
        locale.select_all = "انتخاب همه";
        locale.decrease = "کاهش";
        locale.increase = "افزایش";
        locale.clear = "پاک‌کردن";
        locale.close = "بستن";
        locale.show_password = "نمایش گذرواژه";
        locale.hide_password = "پنهان‌کردن گذرواژه";
        locale.search = "جست‌وجو";
        locale.no_results = "نتیجه‌ای پیدا نشد";
        locale.months = ["ژانویه", "فوریه", "مارس", "آوریل", "مه", "ژوئن", "ژوئیه", "اوت", "سپتامبر", "اکتبر", "نوامبر", "دسامبر"];
        locale.weekdays = ["د", "س", "چ", "پ", "ج", "ش", "ی"];
        locale.month_heading = "{month} {year}";
        locale.week_starts_on_sunday = false;
        locale.previous_month = "ماه قبل";
        locale.next_month = "ماه بعد";
        locale.pick_date = "انتخاب تاریخ";
        locale.pick_date_range = "انتخاب بازهٔ زمانی";
        locale.saturation_brightness = "اشباع و روشنایی";
        locale.hue = "فام رنگ";
        locale.opacity = "شفافیت";
    }
    locale
}

pub fn tr(text: &'static str) -> &'static str {
    if !PERSIAN.load(Ordering::Relaxed) { return text; }
    match text {
        "Overview" => "نمای کلی", "Dashboard" => "داشبورد", "Servers" => "سرورها",
        "Routing" => "مسیریابی", "Rules" => "قوانین", "Connection logs" => "گزارش اتصال‌ها",
        "App" => "برنامه", "Settings" => "تنظیمات", "Connected" => "متصل",
        "Show LoneShield" => "نمایش LoneShield", "Quit LoneShield" => "خروج از LoneShield",
        "Server (disconnect to change)" => "سرور (برای تغییر، اتصال را قطع کنید)", "Switch server" => "تغییر سرور",
        "Connecting" => "در حال اتصال", "Stopping" => "در حال قطع اتصال", "Error" => "خطا",
        "Disconnected" => "قطع‌شده", "No server selected" => "سروری انتخاب نشده",
        "VPN mode" => "حالت VPN", "Gaming mode" => "حالت بازی", "Proxy mode" => "حالت پروکسی",
        "Iranian destinations go direct. Everything else goes through your proxy." => "ترافیک مقصدهای ایرانی مستقیم و سایر ترافیک از پروکسی شما عبور می‌کند.",
        "Connection problem" => "مشکل اتصال", "Run LoneShield as administrator; TUN mode needs it." => "برای استفاده از حالت TUN، LoneShield را با دسترسی مدیر اجرا کنید.",
        "Mode" => "حالت", "Server" => "سرور", "Disconnect to change the server or the mode." => "برای تغییر سرور یا حالت، ابتدا اتصال را قطع کنید.",
        "Connect" => "اتصال", "Disconnect" => "قطع اتصال", "Copy" => "کپی", "Copied" => "کپی شد",
        "Routing split" => "تفکیک مسیر ترافیک", "this session" => "در این نشست", "Direct" => "مستقیم",
        "Proxy" => "پروکسی", "Applications" => "برنامه‌ها", "active" => "فعال",
        "No application traffic yet." => "هنوز ترافیکی از برنامه‌ها ثبت نشده است.",
        "Always direct" => "همیشه مستقیم", "Always proxy" => "همیشه از پروکسی", "Reset" => "بازنشانی",
        "Sites used by {}" => "وب‌سایت‌های استفاده‌شده توسط {}", "A route set here applies only to this site inside this program. Everything else keeps its normal route." => "مسیری که اینجا تعیین می‌کنید فقط برای این وب‌سایت در همین برنامه اعمال می‌شود؛ بقیهٔ ترافیک طبق مسیر عادی می‌ماند.",
        "Close" => "بستن", "Last 7 days" => "۷ روز گذشته", "No traffic recorded yet." => "هنوز ترافیکی ثبت نشده است.",
        "Light: direct  ·  Green: through the proxy" => "روشن: مستقیم · سبز: از پروکسی",
        "Games that bypass LoneShield" => "بازی‌هایی که از LoneShield عبور نمی‌کنند", "Add game" => "افزودن بازی",
        "No games yet. Add the game you play, or pick it while it runs." => "هنوز بازی‌ای اضافه نشده؛ بازی را انتخاب کنید یا هنگام اجرا اضافه کنید.",
        "Changes to the list apply on the next connect." => "تغییرات فهرست از اتصال بعدی اعمال می‌شوند.",
        "Choose the game" => "انتخاب بازی", "Running now" => "در حال اجرا", "Refresh" => "تازه‌سازی",
        "No other programs with a window are running." => "برنامهٔ دیگری با پنجرهٔ باز در حال اجرا نیست.",
        "Add" => "افزودن", "Choose file…" => "انتخاب فایل…",
        "Your proxy configurations. Relay delay measures a real request through each one." => "پیکربندی‌های پروکسی شما. تأخیر هر سرور با یک درخواست واقعی سنجیده می‌شود.",
        "Import" => "درون‌ریزی", "Test all" => "آزمایش همه", "Use fastest" => "استفاده از سریع‌ترین",
        "No servers yet" => "هنوز سروری وجود ندارد", "No custom rules yet." => "هنوز قانون سفارشی‌ای وجود ندارد.",
        "Your rules" => "قوانین شما", "Save rules" => "ذخیرهٔ قوانین", "Save" => "ذخیره",
        "Clear" => "پاک‌کردن", "Time" => "زمان", "Route" => "مسیر", "Destination" => "مقصد",
        "Protocol" => "پروتکل", "Duration" => "مدت", "Status" => "وضعیت", "Active" => "فعال",
        "Closed" => "بسته", "Info" => "اطلاعات",
        "Protection, DNS, the sing-box core and updates." => "محافظت، DNS، هستهٔ sing-box و به‌روزرسانی‌ها.",
        "Language" => "زبان", "Choose the language used throughout LoneShield." => "زبان رابط LoneShield را انتخاب کنید.",
        "English" => "English", "فارسی" => "فارسی", "Protection" => "محافظت",
        "Automatically switch to a working server" => "تعویض خودکار به سرور سالم",
        "After repeated connection checks fail, LoneShield tests saved servers and reconnects through the fastest working one." => "پس از چند بررسی ناموفق، سرورهای ذخیره‌شده آزمایش می‌شوند و اتصال از سریع‌ترین سرور سالم برقرار می‌شود.",
        "Kill switch" => "قطع اضطراری اینترنت", "While connected, block all traffic that does not go through the tunnel. Firewall defaults are restored when you disconnect." => "هنگام اتصال، ترافیکی که از تونل عبور نمی‌کند مسدود می‌شود. با قطع اتصال، تنظیمات پیش‌فرض دیوارهٔ آتش بازمی‌گردد.",
        "Kill switch could not be enabled" => "فعال‌سازی قطع اضطراری ناموفق بود", "Traffic outside the tunnel is blocked." => "ترافیک خارج از تونل مسدود است.",
        "Kill switch is active" => "قطع اضطراری فعال است", "It activates when you connect." => "با اتصال شما فعال می‌شود.",
        "Kill switch is on" => "قطع اضطراری روشن است", "Unlock network" => "بازکردن دسترسی شبکه", "Network unlocked" => "دسترسی شبکه باز شد",
        "Start with Windows" => "اجرا با ویندوز", "Starts at sign-in with administrator rights, minimised to the tray." => "هنگام ورود به ویندوز با دسترسی مدیر و به‌صورت کمینه در نوار اعلان اجرا می‌شود.",
        "DNS" => "DNS", "Direct resolver" => "DNS مستقیم", "Proxy resolver" => "DNS پروکسی", "Proxy transport" => "انتقال DNS پروکسی",
        "DNS over TLS" => "DNS روی TLS", "IPv6 through the tunnel" => "عبور IPv6 از تونل", "sing-box core" => "هستهٔ sing-box",
        "Path to sing-box.exe" => "مسیر sing-box.exe", "Empty: use the copy installed with LoneShield" => "خالی: استفاده از نسخهٔ همراه LoneShield", "Check" => "بررسی",
        "sing-box.exe was not found." => "sing-box.exe پیدا نشد.", "Log level" => "سطح گزارش", "Warning" => "هشدار", "TUN MTU" => "MTU تونل",
        "In Proxy mode LoneShield opens a SOCKS5 and HTTP proxy on this computer instead of a system-wide tunnel." => "در حالت پروکسی، LoneShield به‌جای تونل سراسری، پروکسی‌های SOCKS5 و HTTP را روی این رایانه فعال می‌کند.",
        "Port" => "درگاه", "Rule-set sources" => "منابع مجموعهٔ قوانین", "GeoIP (Iran)" => "GeoIP (ایران)",
        "Geosite (Iranian domains)" => "Geosite (دامنه‌های ایرانی)", "Update daily" => "به‌روزرسانی روزانه",
        "Discard" => "لغو تغییرات", "Save settings" => "ذخیرهٔ تنظیمات", "Updates" => "به‌روزرسانی‌ها",
        "Check for updates" => "بررسی به‌روزرسانی", "Update available" => "به‌روزرسانی موجود است", "Update now" => "اکنون به‌روزرسانی کن",
        "Release notes" => "یادداشت‌های انتشار", "You have the latest version." => "از آخرین نسخه استفاده می‌کنید.",
        "Install updates automatically" => "نصب خودکار به‌روزرسانی‌ها", "Running as administrator." => "برنامه با دسترسی مدیر اجرا شده است.",
        "Not running as administrator: TUN mode is unavailable." => "برنامه دسترسی مدیر ندارد؛ حالت TUN در دسترس نیست.",
        "Settings saved" => "تنظیمات ذخیره شد",
        "Domain" => "دامنه", "Domain suffix" => "پسوند دامنه", "IP address" => "نشانی IP", "CIDR range" => "محدودهٔ CIDR",
        "Program (.exe)" => "برنامه (.exe)", "Name" => "نام", "Password" => "گذرواژه", "UUID" => "UUID", "SNI" => "SNI",
        "Value" => "مقدار", "Type" => "نوع", "Rule" => "قانون", "Site" => "وب‌سایت",
        "Import servers" => "درون‌ریزی سرورها", "Import rules" => "درون‌ریزی قوانین", "Copy as JSON" => "کپی به‌شکل JSON",
        "Server deleted" => "سرور حذف شد", "Proxy address copied" => "نشانی پروکسی کپی شد", "Rules copied to the clipboard" => "قوانین در کلیپ‌بورد کپی شدند",
        "Test" => "آزمایش", "Relay delay" => "تأخیر سرور", "Use" => "استفاده",
        "Fallback" => "جایگزین", "Updated" => "به‌روزرسانی‌شده", "In use" => "در حال استفاده", "none" => "هیچ‌کدام",
        "Later" => "بعداً", "You have the latest version" => "از آخرین نسخه استفاده می‌کنید", "Checking for updates…" => "در حال بررسی به‌روزرسانی…",
        "You can update later from Settings" => "بعداً از تنظیمات می‌توانید به‌روزرسانی کنید",
        "Connected; routes restored" => "متصل شد؛ مسیرها بازیابی شدند",
        "Disconnected; routes restored" => "اتصال قطع شد؛ مسیرها بازیابی شدند", "Fastest server selected" => "سریع‌ترین سرور انتخاب شد",
        "Disconnect before changing the mode" => "برای تغییر حالت ابتدا اتصال را قطع کنید",
        "never" => "هرگز", "Open" => "باز",
        "Stop" => "توقف", "Edit" => "ویرایش", "Delete" => "حذف",
        "Transport" => "انتقال", "Service name" => "نام سرویس", "Path" => "مسیر",
        "Address" => "نشانی", "Enabled" => "فعال", "Disabled" => "غیرفعال", "No entries" => "موردی وجود ندارد",
        "No connections yet" => "هنوز اتصالی ثبت نشده است", "Connections appear here while the tunnel runs." => "هنگام فعال‌بودن تونل، اتصال‌ها اینجا نمایش داده می‌شوند.",
        "No core output" => "خروجی هسته‌ای وجود ندارد", "Messages from sing-box appear here while the tunnel runs." => "هنگام فعال‌بودن تونل، پیام‌های sing-box اینجا نمایش داده می‌شوند.",
        "Events appear here as LoneShield works." => "رویدادهای LoneShield اینجا نمایش داده می‌شوند.", "Any route" => "همهٔ مسیرها", "TCP" => "TCP", "UDP" => "UDP", "HTTP upgrade" => "ارتقای HTTP",
        "WebSocket" => "WebSocket", "gRPC" => "gRPC",
        "Application" => "برنامه", "Process name" => "نام فرایند", "Rule priority" => "اولویت قانون",
        "Before Iranian rules" => "پیش از قوانین ایران", "After Iranian rules" => "پس از قوانین ایران", "Cancel" => "لغو", "OK" => "تأیید", "Apply" => "اعمال",
        "Imported {} servers" => "{} سرور درون‌ریزی شد", "{} entries  ·  {} open" => "{} مورد · {} باز",
        "{} entries" => "{} مورد", "{} of {}" => "{} از {}", "Version {}" => "نسخهٔ {}",
        "SOCKS5 and HTTP proxy at {address}" => "پروکسی‌های SOCKS5 و HTTP در نشانی {address}",
        "Running. Set this address in an app's proxy settings to send it through LoneShield." => "فعال است. برای عبور ترافیک یک برنامه از LoneShield، این نشانی را در تنظیمات پروکسی آن وارد کنید.",
        "Opens when you connect. Change the port in Settings." => "با اتصال شما فعال می‌شود. درگاه را از تنظیمات تغییر دهید.",
        "Every app goes through LoneShield. Iranian sites go direct, the rest through the proxy." => "همهٔ برنامه‌ها از LoneShield عبور می‌کنند؛ سایت‌های ایرانی مستقیم و بقیه از پروکسی.",
        "Like VPN, but the games below bypass LoneShield completely." => "مانند VPN است، اما بازی‌های زیر به‌طور کامل از LoneShield عبور نمی‌کنند.",
        "No system-wide tunnel. Apps that you point at the local proxy use LoneShield." => "تونل سراسری ایجاد نمی‌شود؛ برنامه‌هایی که به پروکسی محلی تنظیم کنید از LoneShield استفاده می‌کنند.", "close" => "بسته",
        "Disconnection required" => "ابتدا اتصال را قطع کنید", "No profile selected" => "پروفایلی انتخاب نشده است",
        "Select a server" => "انتخاب سرور", "Choose a configuration" => "انتخاب پیکربندی",
        "Before you connect" => "پیش از اتصال", "Connecting is blocked until a rule-set is available." => "تا زمان آماده‌شدن مجموعهٔ قوانین، اتصال ممکن نیست.",
        "Decide what goes direct and what goes through the proxy." => "مشخص کنید کدام ترافیک مستقیم و کدام از پروکسی عبور کند.",
        "Every connection, the route it took and how long it lasted. Credentials never appear here." => "مسیر و مدت هر اتصال را ببینید. اطلاعات ورود در این بخش نمایش داده نمی‌شود.",
        "Evaluation order" => "ترتیب ارزیابی", "failed" => "ناموفق", "No subscriptions yet." => "هنوز اشتراکی اضافه نشده است.",
        "One link per line" => "در هر خط یک پیوند", "Paste a rules file exported from LoneShield." => "فایل قوانین خروجی‌گرفته از LoneShield را جای‌گذاری کنید.",
        "Paste vless://, vmess://, trojan:// or ss:// links, a V2Ray JSON document, or a base64 subscription body." => "پیوندهای vless://، vmess://، trojan:// یا ss://، فایل JSON یا متن base64 اشتراک را جای‌گذاری کنید.",
        "Subscriptions" => "اشتراک‌ها", "Refreshed every 6 hours" => "هر ۶ ساعت تازه‌سازی می‌شود", "Unsaved changes" => "تغییرات ذخیره‌نشده",
        "Choose a server below." => "یک سرور از فهرست زیر انتخاب کنید.", "Choose a server" => "انتخاب سرور", "Added {} servers" => "{} سرور اضافه شد", "Edit {}" => "ویرایش {}",
        "Custom rules ({})" => "قوانین سفارشی ({})", "Rule for this program" => "قانون این برنامه",
        "All" => "همه", "More" => "بیشتر",
        "Added" => "اضافه شد", "Remove" => "حذف", "TLS" => "TLS",
        "Direct  {}  ·  {:.0}%" => "مستقیم  {}  ·  {:.0}%", "Proxy  {}  ·  {:.0}%" => "پروکسی  {}  ·  {:.0}%",
        "{} active" => "{} فعال", "Address: 127.0.0.1:{}" => "نشانی: 127.0.0.1:{}", "Using {p}" => "در حال استفاده از {p}", "Trace" => "ردیابی",
        "Run as administrator" => "اجرا با دسترسی مدیر", "No" => "خیر", "Yes" => "بله",
        "Connect to see which programs use the tunnel and which route they take." => "اتصال را برقرار کنید تا برنامه‌های استفاده‌کننده از تونل و مسیر ترافیکشان را ببینید.",
        "Import share links, a V2Ray JSON file or a subscription." => "پیوند سرورها، فایل V2Ray JSON یا اشتراک را درون‌ریزی کنید.",
        "Iranian domains use the direct resolver. Other domains use the proxy resolver through the tunnel. Resolvers must be IP addresses." => "دامنه‌های ایرانی از DNS مستقیم و سایر دامنه‌ها از DNS پروکسی در تونل استفاده می‌کنند. نشانی DNS باید IP باشد.",
        "No Iranian rule-set yet. Use Update now in Rules." => "مجموعهٔ قوانین ایران موجود نیست. از بخش قوانین آن را به‌روزرسانی کنید.",
        "sing-box.exe was not found. Set its path in Settings." => "sing-box.exe پیدا نشد؛ مسیر آن را در تنظیمات وارد کنید.",
        "Pick the game while it runs, choose its .exe file, or type its name." => "بازی را هنگام اجرا انتخاب کنید، فایل exe آن را پیدا کنید یا نامش را بنویسید.",
        "Show the sites this program reaches" => "نمایش سایت‌هایی که این برنامه باز می‌کند", "Rules apply on the next connect." => "قوانین از اتصال بعدی اعمال می‌شوند.",
        "Their traffic and DNS leave unchanged, so a game booster or gaming DNS keeps working." => "مسیر ترافیک و DNS این بازی تغییر نمی‌کند تا ابزارهای بهینه‌سازی و DNS بازی همچنان کار کنند.",
        "At start-up, LoneShield checks GitHub and installs a new version while you are disconnected." => "LoneShield هنگام اجرا نسخهٔ جدید را بررسی می‌کند و در صورت قطع‌بودن اتصال، آن را نصب می‌کند.",
        "LoneShield: connected" => "LoneShield: متصل", "LoneShield: connecting…" => "LoneShield: در حال اتصال…",
        "LoneShield: disconnected" => "LoneShield: قطع‌شده", "LoneShield: error" => "LoneShield: خطا",
        "Add a game" => "افزودن بازی", "Iranian rule-set" => "مجموعهٔ قوانین ایران", "Debug" => "اشکال‌زدایی",
        "Gaming" => "بازی", "VPN" => "VPN", "At start-up" => "هنگام اجرا",
        "Not connected" => "متصل نیست", "On" => "روشن", "Sites" => "سایت‌ها", "Upload" => "بارگذاری", "Download" => "دریافت",
        "Connections" => "اتصال‌ها", "App events" => "رویدادهای برنامه", "Core output" => "خروجی هسته",
        "From a subscription" => "از اشتراک", "Added by hand" => "افزوده‌شده به‌صورت دستی",
        "Private and local network addresses → Direct" => "نشانی‌های خصوصی و محلی ← مستقیم",
        "Iranian domains → Direct" => "دامنه‌های ایرانی ← مستقیم", "Iranian IP ranges (IPv4 and IPv6) → Direct" => "محدوده‌های IP ایران (IPv4 و IPv6) ← مستقیم",
        "Everything else → Proxy" => "سایر موارد ← پروکسی",
        "Your rules run after the Iranian rules" => "قوانین شما پس از قوانین ایران اجرا شوند",
        "Your rules run before the Iranian rules" => "قوانین شما پیش از قوانین ایران اجرا شوند",
        "in {p}" => "برای {p}", "Apps" => "برنامه‌ها",
        "Latency" => "تأخیر", "Public IP" => "IP عمومی",
        "no answer" => "بدون پاسخ", "checking…" => "در حال بررسی…", "Looking for running programs…" => "در حال جست‌وجوی برنامه‌های در حال اجرا…",
        "The server is removed from LoneShield. This cannot be undone." => "این سرور از LoneShield حذف می‌شود. این کار قابل بازگشت نیست.",
        _ => text,
    }
}

pub fn tr_dynamic(text: &str) -> String {
    if !is_persian() { return text.to_string(); }
    if let Some(name) = text.strip_suffix(" will bypass LoneShield") {
        return format!("{} از LoneShield عبور نمی‌کند", name);
    }
    if let Some(count) = text.strip_prefix("Added ").and_then(|s| s.strip_suffix(" servers")).and_then(|s| s.parse::<usize>().ok()) {
        return format!("{} سرور اضافه شد", count);
    }
    if let Some(count) = text.strip_prefix("Imported ").and_then(|s| s.strip_suffix(" rules")).and_then(|s| s.parse::<usize>().ok()) {
        return format!("{} قانون درون‌ریزی شد", count);
    }
    for (prefix, suffix, message) in [
        ("Subscription added with ", " servers", "اشتراک با {} سرور اضافه شد"),
        ("Subscription updated: ", " servers", "اشتراک به‌روزرسانی شد؛ {} سرور"),
    ] {
        if let Some(count) = text.strip_prefix(prefix).and_then(|s| s.strip_suffix(suffix)).and_then(|s| s.parse::<usize>().ok()) {
            return message.replacen("{}", &count.to_string(), 1);
        }
    }
    if let Some((value, rest)) = text.split_once(" goes direct in ") {
        if let Some(program) = rest.strip_suffix(" from the next connect") {
            return format!("از اتصال بعدی، {} در {} مستقیم می‌رود", value, program);
        }
    }
    if let Some((value, rest)) = text.split_once(" goes through the proxy in ") {
        if let Some(program) = rest.strip_suffix(" from the next connect") {
            return format!("از اتصال بعدی، {} در {} از پروکسی عبور می‌کند", value, program);
        }
    }
    if let Some((value, rest)) = text.strip_prefix("Rule for ").and_then(|s| s.split_once(" in ")) {
        if let Some(program) = rest.strip_suffix(" removed") {
            return format!("قانون {} برای {} حذف شد", value, program);
        }
    }
    match text {
        "Connected" => tr("Connected").into(),
        "Disconnected; routes restored" => tr("Disconnected; routes restored").into(),
        "Connected; routes restored" => tr("Connected; routes restored").into(),
        "Fastest server selected" => tr("Fastest server selected").into(),
        "Settings saved" => tr("Settings saved").into(),
        "Proxy address copied" => tr("Proxy address copied").into(),
        "Rules copied to the clipboard" => tr("Rules copied to the clipboard").into(),
        "Server deleted" => tr("Server deleted").into(),
        "No answer" => "پاسخی دریافت نشد".into(),
        "Subscription name is required" => "واردکردن نام اشتراک الزامی است".into(),
        "No supported configuration in subscription" => "هیچ پیکربندی پشتیبانی‌شده‌ای در اشتراک پیدا نشد".into(),
        "Subscription not found" => "اشتراک پیدا نشد".into(),
        "Subscription contained no supported configuration; kept existing profiles" => "اشتراک پیکربندی پشتیبانی‌شده‌ای نداشت؛ سرورهای قبلی حفظ شدند".into(),
        "Profile not found" => "پروفایل پیدا نشد".into(),
        "Disconnect before deleting the active configuration" => "برای حذف پیکربندی فعال، ابتدا اتصال را قطع کنید".into(),
        "Disconnect before switching the active configuration" => "برای تغییر پیکربندی فعال، ابتدا اتصال را قطع کنید".into(),
        "Disconnect first, then unlock" => "برای بازکردن دسترسی شبکه ابتدا اتصال را قطع کنید".into(),
        "Disconnect before choosing the best configuration" => "برای انتخاب بهترین پیکربندی ابتدا اتصال را قطع کنید".into(),
        "No configuration responded through its proxy" => "هیچ پیکربندی از طریق پروکسی پاسخ نداد".into(),
        "Dataset URLs must start with http:// or https://" => "نشانی مجموعه‌قوانین باید با http:// یا https:// شروع شود".into(),
        "No supported server in the subscription" => "هیچ سرور پشتیبانی‌شده‌ای در اشتراک پیدا نشد".into(),
        "Refresh failed; existing servers kept" => "به‌روزرسانی ناموفق بود؛ سرورهای قبلی حفظ شدند".into(),
        "Disconnect before changing the mode" => "برای تغییر حالت ابتدا اتصال را قطع کنید".into(),
        "Tray icon unavailable" => "آیکون نوار اعلان در دسترس نیست".into(),
        "You can update later from Settings" => "بعداً می‌توانید از تنظیمات به‌روزرسانی کنید".into(),
        "No release information found" => "اطلاعات انتشار پیدا نشد".into(),
        "Unexpected answer from GitHub" => "پاسخ غیرمنتظره‌ای از GitHub دریافت شد".into(),
        "sing-box.exe was not found at the configured path" => "sing-box.exe در مسیر تنظیم‌شده پیدا نشد".into(),
        "sing-box version timed out" => "مهلت بررسی نسخهٔ sing-box تمام شد".into(),
        "The file at this path did not respond like sing-box" => "فایل این مسیر به‌عنوان sing-box پاسخ نداد".into(),
        "The download is larger than expected" => "حجم فایل دریافتی بیشتر از مقدار مورد انتظار است".into(),
        "The downloaded file is not a Windows installer" => "فایل دریافتی نصب‌کنندهٔ ویندوز نیست".into(),
        "Cannot find the install folder" => "پوشهٔ نصب پیدا نشد".into(),
        "Refusing to download an installer from outside the LoneShield releases" => "دریافت نصب‌کننده از منبعی خارج از انتشارهای LoneShield مجاز نیست".into(),
        "Subscription removed" => "اشتراک حذف شد".into(),
        "Server saved. Reconnect to apply." => "سرور ذخیره شد؛ برای اعمال تغییرات دوباره وصل شوید.".into(),
        "Rule saved. It applies on the next connect." => "قانون ذخیره شد و از اتصال بعدی اعمال می‌شود.".into(),
        "Rules saved. They apply on the next connect." => "قوانین ذخیره شدند و از اتصال بعدی اعمال می‌شوند.".into(),
        "Rule removed" => "قانون حذف شد".into(),
        "This release has no Windows installer" => "برای این نسخه نصب‌کنندهٔ ویندوز موجود نیست".into(),
        "Iranian rule-sets updated" => "مجموعهٔ قوانین ایران به‌روزرسانی شد".into(),
        _ if text.starts_with("Could not save: ") => format!("ذخیره‌سازی ناموفق بود: {}", &text["Could not save: ".len()..]),
        _ if text.starts_with("Update check failed: HTTP ") => format!("بررسی به‌روزرسانی ناموفق بود؛ خطای HTTP {}", &text["Update check failed: HTTP ".len()..]),
        _ if text.starts_with("Update check failed: ") => format!("بررسی به‌روزرسانی ناموفق بود: {}", &text["Update check failed: ".len()..]),
        _ if text.starts_with("Download failed: HTTP ") => format!("دریافت ناموفق بود؛ خطای HTTP {}", &text["Download failed: HTTP ".len()..]),
        _ if text.starts_with("Download failed: ") => format!("دریافت ناموفق بود: {}", &text["Download failed: ".len()..]),
        _ if text.starts_with("Rule ") => format!("قانون {}", &text[5..]),
        _ if text.starts_with("Tray icon unavailable: ") => format!("آیکون نوار اعلان در دسترس نیست: {}", &text["Tray icon unavailable: ".len()..]),
        _ if text.starts_with("Start with Windows: ") => format!("اجرای خودکار با ویندوز: {}", &text["Start with Windows: ".len()..]),
        _ => text.to_string(),
    }
}
