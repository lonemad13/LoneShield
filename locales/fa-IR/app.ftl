# بومی‌سازی فارسی (fa-IR) برنامه LoneShield

app-name = LoneShield
app-tagline = مدیر هوشمند پروکسی

# ناوبری
nav-main = اصلی
nav-tools = ابزارها
nav-home = خانه
nav-connect = اتصال
nav-dashboard = داشبورد
nav-servers = سرورها
nav-add-connection = افزودن اتصال
nav-rules = قوانین
nav-sharing = اشتراک شبکه (LAN)
nav-diagnostics = عیب‌یابی سریع
nav-logs = گزارش‌ها
nav-settings = تنظیمات
nav-quit = خروج
nav-quit-confirm-title = خروج از LoneShield؟
nav-quit-confirm-desc = پیش از خروج، اتصال فعال تونل قطع خواهد شد.
nav-quit-confirm-btn = خروج از LoneShield
lang-switch-tooltip = تغییر زبان (فارسی / English)
theme-switch-tooltip = تغییر تم تاریک و روشن
theme-dark = تاریک
theme-light = روشن

# وضعیت‌ها و دکمه‌های اتصال
state-disconnected = قطع است
state-starting = در حال اتصال…
state-connected = متصل است
state-reconnecting = تغییر خودکار سرور…
state-stopping = در حال قطع اتصال…
state-error = خطای اتصال

action-connect = اتصال
action-disconnect = قطع اتصال
action-cancel = لغو
action-retry = تلاش مجدد
action-reconnect = اتصال مجدد
action-save = ذخیره
action-discard = انصراف
action-delete = حذف
action-edit = ویرایش
action-copy = کپی
action-copied = کپی شد
action-close = بستن
action-back = بازگشت
action-add = افزودن
action-refresh = بروزرسانی
action-update-now = بروزرسانی اکنون
action-test = تست
action-use = انتخاب
action-clear = پاک‌سازی
action-import = درون‌ریزی
action-export = برون‌ریزی

# حالت‌های تونل و مسیریابی
mode-vpn = وی‌پی‌ان (TUN)
mode-gaming = گیمینگ
mode-proxy = پروکسی محلی
mode-vpn-desc = تونل سراسری در سطح سیستم؛ سایت‌های ایرانی مستقیم و بقیه از طریق سرور انتخابی عبور می‌کنند.
mode-gaming-desc = تونل سراسری همراه با عبور مستقیم بازی‌های انتخاب‌شده پیش از تحلیل بسته و DNS.
mode-proxy-desc = پروکسی محلی SOCKS5/HTTP روی 127.0.0.1 بدون ایجاد آداپتور TUN.

routing-smart = هوشمند (ایران مستقیم)
routing-global = سراسری (همه از سرور)
routing-smart-desc = آی‌پی‌های محلی، دامنه‌ها و آی‌پی‌های ایرانی مستقیم؛ سایر مقصدها از طریق پروکسی.
routing-global-desc = تمام ترافیک عمومی از طریق سرور پروکسی انتخابی ارسال می‌شود.

# مراحل اتصال و پیش‌نیازها
step-prepare = آماده‌سازی و اعتبارسنجی کانفیگ
step-start-core = اجرای هسته sing-box
step-wait-api = برقراری تونل و کنترلر
step-ready = اعمال حفاظت و تایید
prereq-title = پیش از اتصال
prereq-no-server = حداقل یک سرور یا لینک اشتراک اضافه کنید.
prereq-no-datasets = برای حالت هوشمند، دیتاست مسیریابی ایران را دانلود کنید.
prereq-no-singbox = فایل sing-box.exe در پوشه برنامه پیدا نشد.
prereq-no-admin = حالت VPN/گیمینگ به دسترسی Administrator نیاز دارد (یا حالت پروکسی را انتخاب کنید).
prereq-download-datasets = دانلود دیتاست ایران

# داشبورد
dash-title = داشبورد
dash-subtitle = وضعیت اتصال، آمار لحظه‌ای ترافیک و کنترل مسیریابی هوشمند.
dash-simple-title = اتصال
dash-simple-subtitle = سرور دلخواه را انتخاب کنید و با مسیریابی هوشمند ایران متصل شوید.
dash-select-server = انتخاب سرور
dash-auto-fastest = خودکار (سریع‌ترین سرور با urltest)
dash-auto-fastest-desc = تست خودکار تمام سرورهای معتبر داخل هسته sing-box و عبور هوشمند از کم‌تاخیرترین سرور.
dash-switching = در حال تغییر سرور…
dash-no-servers = هنوز سروری اضافه نشده است. یک اشتراک یا لینک پروکسی وارد کنید.
dash-no-servers-short = سروری انتخاب نشده
dash-orb-hint = روی گوی بزنید یا Ctrl+Alt+L را فشار دهید
dash-kill-switch-short = کیل‌سوئیچ
dash-lan-on = فعال
dash-lan-setup = تنظیمات
dash-live-speed = سرعت لحظه‌ای شبکه
dash-add-first-server = افزودن سرور یا اشتراک
dash-proxy-endpoint = نشانی پروکسی محلی
dash-system-proxy-on = پروکسی سیستم ویندوز فعال است
dash-kill-switch-on = کیل‌سوئیچ فعال است
dash-stat-latency = پینگ
dash-stat-ip = آی‌پی عمومی
dash-stat-upload = سرعت آپلود
dash-stat-download = سرعت دانلود
dash-checking = در حال بررسی…
dash-no-answer = بدون پاسخ
dash-routing-split = تفکیک ترافیک
dash-direct-label = مستقیم
dash-proxy-label = پروکسی
dash-failover-title = تعویض خودکار سرور
dash-failover-desc = در صورت قطع پاسخ سرور فعلی، به صورت خودکار سریع‌ترین سرور در دسترس جایگزین می‌شود.
dash-sub-usage-title = مصرف اشتراک
dash-sub-active = فعال
dash-sub-low = حجم رو به اتمام
dash-sub-expired = منقضی شده
dash-sub-unlimited = نامحدود
dash-apps-title = برنامه‌های فعال
dash-apps-empty = هنگام اتصال، ترافیک برنامه‌ها اینجا نمایش داده می‌شود.
dash-apps-sites = سایت‌ها ({ $count })
dash-always-direct = همیشه مستقیم
dash-always-proxy = همیشه پروکسی
dash-reset-rule = بازنشانی
dash-history-title = ترافیک ۷ روز اخیر
dash-games-title = بازی‌های مستثنی‌شده (حالت گیمینگ)
dash-games-desc = ترافیک و DNS این برنامه‌ها بدون عبور از پروکسی مستقیماً متصل می‌شوند.
dash-games-add = افزودن بازی
dash-games-placeholder = مثلاً valorant.exe
dash-games-running = برنامه‌های در حال اجرا
dash-games-empty = هنوز بازی‌ای اضافه نشده است.

# سرورها و افزودن اتصال
servers-title = سرورها و اشتراک‌ها
servers-subtitle = مدیریت سرورها، لینک‌های اشتراک، تست پینگ و تست سرعت واقعی.
servers-search-placeholder = جستجو بر اساس نام، نشانی یا پروتکل…
servers-update-all = بروزرسانی همه
servers-test-all = تست پینگ همه
servers-use-fastest = انتخاب سریع‌ترین
servers-col-name = سرور
servers-col-protocol = پروتکل
servers-col-address = نشانی
servers-col-latency = پینگ
servers-col-speed = سرعت
servers-col-actions = عملیات
servers-empty = هنوز سروری ندارید. روی «افزودن اتصال» بزنید و لینک، Clash YAML، JSON یا اشتراک وارد کنید.
servers-active-tag = فعال
servers-speed-test = تست سرعت
servers-share-qr = اشتراک / کد QR
servers-share-title = اشتراک‌گذاری کانفیگ سرور
servers-share-desc = این کد QR را با گوشی خود اسکن کنید یا لینک زیر را کپی نمایید.
servers-delete-title = حذف سرور؟
servers-delete-desc = این سرور به طور کامل از LoneShield حذف خواهد شد.
servers-edit-title = ویرایش سرور
servers-field-name = نام نمایشی
servers-field-host = نشانی سرور
servers-field-port = پورت

subs-section-title = اشتراک‌ها
subs-empty = هنوز اشتراکی ثبت نشده است.
subs-col-name = نام
subs-col-count = سرورها
subs-col-status = وضعیت
subs-col-actions = عملیات
subs-rename-placeholder = نام اشتراک
subs-remove-title = حذف اشتراک؟
subs-remove-desc = با حذف اشتراک، سرورهای مرتبط با آن نیز حذف می‌شوند.

add-title = افزودن اتصال
add-subtitle = لینک اشتراک، لینک‌های پروکسی (VLESS، VMess، Trojan، SS، Hysteria2، TUIC، WireGuard)، فایل Clash YAML یا V2Ray JSON را وارد کنید.
add-input-label = نشانی اشتراک یا کانفیگ سرورها
add-input-placeholder = https://provider.example/sub  یا  vless://...  hy2://...  tuic://...  wg://...
add-detected-sub = لینک اشتراک HTTP(S) شناسایی شد
add-detected-nodes = تعداد { $count } سرور معتبر شناسایی شد
add-sub-name-label = نام اشتراک (اختیاری)
add-sub-name-placeholder = تشخیص خودکار از سرویس‌دهنده یا اشتراک شماره…
add-sub-auto-update = بروزرسانی خودکار این اشتراک
add-submit-sub = افزودن اشتراک
add-submit-links = درون‌ریزی سرورها
add-success-title = با موفقیت اضافه شد
add-go-dashboard = رفتن به داشبورد
add-go-servers = مشاهده سرورها

# قوانین مسیریابی، پک‌های آماده و تست مسیر
rules-title = قوانین مسیریابی
rules-subtitle = تعیین نحوه عبور ترافیک ایران، بین‌الملل و قوانین سفارشی.
rules-mode-card = حالت مسیریابی
rules-order-card = ترتیب ارزیابی قوانین
rules-priority-label = جایگاه قوانین سفارشی
rules-priority-after = پس از قوانین ایران (پیشنهادی)
rules-priority-before = پیش از قوانین ایران (اولویت روی دامنه‌های .ir / GeoSite)
rules-packs-card = پک‌های آماده قوانین
rules-packs-desc = مجموعه‌قوانین آماده با یک کلیک؛ مستقیماً در هسته sing-box اعمال می‌شوند.
pack-adblock-name = مسدودسازی تبلیغات و ردیاب‌ها
pack-adblock-desc = مسدودسازی شبکه‌های تبلیغاتی و آمارگیرهای بین‌المللی و ایرانی.
pack-ai-name = سرویس‌های هوش مصنوعی (پروکسی)
pack-ai-desc = عبور قطعی ChatGPT، Claude، Gemini، Perplexity، Grok و Cursor از پروکسی.
pack-dev-name = سرویس‌های برنامه‌نویسی (پروکسی)
pack-dev-desc = عبور GitHub، Docker، npm، crates.io، PyPI و JetBrains از پروکسی.
pack-gaming-name = فروشگاه‌های بازی (پروکسی)
pack-gaming-desc = عبور استیم، اپیک گیمز، بتل‌نت، رایت و EA از پروکسی.
rules-tester-card = تست مسیر دامنه یا آی‌پی
rules-tester-desc = بررسی فوری اینکه هر دامنه، آی‌پی یا برنامه به صورت مستقیم، پروکسی یا مسدود مسیریابی می‌شود.
rules-tester-host = دامنه یا آی‌پی (مثلاً openai.com یا snapp.ir)
rules-tester-app = برنامه (chrome.exe)
rules-tester-result = مسیر تشخیص‌داده‌شده
rules-custom-card = قوانین سفارشی ({ $count })
rules-add-placeholder = دامنه، آی‌پی، CIDR یا نام برنامه (app.exe)
rules-scope-placeholder = برنامه (chrome.exe)
rules-kind-domain = دامنه دقیق
rules-kind-suffix = پسوند دامنه
rules-kind-ip = آی‌پی
rules-kind-cidr = بازه CIDR
rules-kind-process = برنامه (.exe)
rules-action-direct = مستقیم
rules-action-proxy = پروکسی
rules-action-block = مسدود
rules-empty = هنوز قانون سفارشی تعریف نشده است.
rules-datasets-card = دیتاست مسیریابی ایران (MetaCubeX)
rules-datasets-ready = آماده است
rules-datasets-missing = دانلود نشده
rules-datasets-desc = فایل‌های باینری GeoIP و GeoSite باعث عبور مستقیم سایت‌ها و بانک‌های ایرانی می‌شوند.
rules-import-title = درون‌ریزی قوانین JSON
rules-import-placeholder = متن JSON قوانین LoneShield را اینجا بچسبانید…

# اشتراک‌گذاری روی شبکه محلی (LAN)
sharing-title = اشتراک شبکه محلی (LAN)
sharing-subtitle = اتصال امن LoneShield را با گوشی، تبلت و کنسول بازی روی همین وای‌فای به اشتراک بگذارید.
sharing-enable = فعال‌سازی اشتراک پروکسی در شبکه محلی
sharing-enable-desc = پروکسی HTTP/SOCKS5 را روی 0.0.0.0 فعال کرده و هنگام اتصال قانون فایروال محدود به LocalSubnet باز می‌کند.
sharing-port = پورت اشتراک LAN
sharing-auth = نیاز به نام کاربری و رمز عبور
sharing-user = نام کاربری
sharing-password = رمز عبور (حداقل ۶ کاراکتر)
sharing-regenerate = تولید مجدد
sharing-reconnect-banner = تنظیمات اشتراک LAN تغییر کرده است. برای اعمال تغییرات دوباره متصل شوید.
sharing-endpoints-title = مشخصات اتصال برای دستگاه‌های دیگر
sharing-ip-label = آی‌پی شبکه محلی این سیستم
sharing-ip-unknown = شناسایی نشد (اتصال وای‌فای یا کابل را بررسی کنید)
sharing-qr-title = اسکن با موبایل (SOCKS5)
sharing-qr-hint = با v2rayNG، Streisand یا Shadowrocket اسکن کنید یا نشانی HTTP/SOCKS5 را در تنظیمات پروکسی وای‌فای وارد نمایید.
sharing-connect-hint = برای فعال شدن شنونده پروکسی LAN ابتدا LoneShield را متصل کنید.
sharing-fw-open = فایروال باز است (فقط شبکه محلی)

# عیب‌یابی سریع
diag-title = عیب‌یابی سریع و تست نشت DNS
diag-subtitle = اجرای ۵ تست سریع برای اینترنت داخلی، دسترسی بین‌المللی، مسمومیت و نشت DNS، سرور فعال و سلامت هسته.
diag-run = شروع عیب‌یابی
diag-running = در حال بررسی…
diag-empty = روی «شروع عیب‌یابی» بزنید تا اینترنت داخلی، مسیر خارجی، سلامت DNS و سرور فعال بررسی شوند.
diag-check-domestic = اینترنت داخلی ایران (آپارات)
diag-check-international = دسترسی بین‌المللی (Google 204)
diag-check-dns = سلامت DNS و آی‌پی خروجی عمومی
diag-check-server = پاسخ‌دهی سرور فعال
diag-check-core = هسته، دیتاست ایران و دسترسی‌ها
diag-status-pass = سالم
diag-status-warn = هشدار
diag-status-fail = خطا
diag-status-skipped = رد شد

# گزارش‌ها
logs-title = گزارش اتصال‌ها و سیستم
logs-subtitle = مشاهده لحظه‌ای اتصال‌های مسیریابی‌شده، خروجی هسته و رویدادهای برنامه.
logs-filter-connections = اتصال‌ها
logs-filter-system = سیستم
logs-filter-core = هسته
logs-filter-all = همه
logs-route-any = همه مسیرها
logs-route-direct = مستقیم
logs-route-proxy = پروکسی
logs-col-time = زمان
logs-col-route = مسیر
logs-col-target = مقصد / پیام
logs-col-process = برنامه
logs-col-duration = مدت
logs-open = باز
logs-empty = هیچ گزارشی با فیلتر فعلی وجود ندارد.

# تنظیمات
settings-title = تنظیمات
settings-subtitle = تنظیم ظاهر، زبان، هسته sing-box، DNS، حفاظت، پشتیبان‌گیری و بروزرسانی.
settings-unsaved = تغییرات ذخیره‌نشده دارید.
settings-section-interface = ظاهر و پیش‌فرض‌ها
settings-theme = پوسته ظاهری
settings-interface-mode = حالت رابط کاربری
settings-interface-simple = ساده (پیش‌فرض)
settings-interface-advanced = پیشرفته (تمام ابزارها)
settings-language = زبان
settings-tunnel-mode = حالت اتصال
settings-routing-mode = حالت مسیریابی

settings-section-protection = حفاظت و راه‌اندازی
settings-kill-switch = کیل‌سوئیچ (مسدودسازی ترافیک خارج از تونل هنگام اتصال)
settings-block-ipv6 = مسدودسازی نشت IPv6 در حالت TUN (جلوگیری از دور زدن تونل توسط IPv6 اپراتور)
settings-unlock-network = باز کردن اضطراری شبکه
settings-system-proxy = تنظیم خودکار پروکسی سیستم ویندوز در حالت پروکسی
settings-autostart = اجرا هم‌زمان با ویندوز (در نوار اعلان)
settings-minimize-tray = ادامه اجرا در System Tray پس از بستن پنجره
settings-global-hotkey = کلید میانبر سراسری (Ctrl+Alt+L برای اتصال و قطع سریع)
settings-auto-failover = تعویض خودکار سرور هنگام قطعی
settings-failover-threshold = تعداد خطای متوالی پیش از تعویض سرور
settings-tls-fragment = تکه‌تکه‌سازی پیش‌فرض TLS (مقاومت در برابر فیلترینگ DPI)

settings-section-dns = تنظیمات DNS هوشمند
settings-direct-dns = DNS مستقیم (سایت‌های ایرانی: IP یا "auto")
settings-proxy-dns = DNS پروکسی (سایت‌های خارجی)
settings-proxy-dns-proto = پروتکل DNS پروکسی
settings-dns-private = حالت DNS خصوصی اکید (جلوگیری از ارسال نام سایت‌های خارجی به DNS ایران و مسمومیت DNS)

settings-section-core = هسته sing-box و شبکه
settings-singbox-path = مسیر سفارشی sing-box.exe (اختیاری)
settings-check-core = بررسی هسته
settings-proxy-port = پورت حالت پروکسی محلی
settings-mtu = مقدار MTU تونل (۱۲۸۰ تا ۹۰۰۰)
settings-log-level = سطح لاگ هسته
settings-expert-toggle = تنظیمات تخصصی (MTU، سطح لاگ، نشانی دیتاست)

settings-section-datasets = دیتاست و اشتراک‌ها
settings-geoip-url = نشانی GeoIP ایران (HTTPS)
settings-geosite-url = نشانی GeoSite ایران (HTTPS)
settings-auto-datasets = بروزرسانی روزانه دیتاست ایران
settings-sub-interval = دوره بروزرسانی خودکار اشتراک‌ها
interval-30m = هر ۳۰ دقیقه
interval-1h = هر ۱ ساعت
interval-3h = هر ۳ ساعت
interval-6h = هر ۶ ساعت
interval-12h = هر ۱۲ ساعت
interval-24h = هر ۲۴ ساعت
interval-off = خاموش

settings-section-backup = پشتیبان‌گیری و بازیابی رمزنگاری‌شده
settings-backup-desc = خروجی گرفتن از تمام سرورها، اشتراک‌ها، قوانین و تنظیمات در فایل رمزنگاری‌شده .lsbackup با استاندارد Argon2id و XChaCha20-Poly1305.
settings-backup-export = ذخیره فایل پشتیبان
settings-backup-restore = بازیابی از پشتیبان
settings-backup-pw-title-export = رمزنگاری فایل پشتیبان
settings-backup-pw-title-restore = رمزگشایی و بازیابی پشتیبان
settings-backup-pw-label = رمز عبور پشتیبان (حداقل ۶ کاراکتر)
settings-backup-pw-confirm = تکرار رمز عبور
settings-backup-pw-mismatch = رمزهای عبور یکسان نیستند

settings-section-updates = بروزرسانی و درباره برنامه
settings-version-label = نسخه LoneShield { $version }
settings-auto-update = بررسی و نصب خودکار بروزرسانی هنگام اجرا
settings-check-updates = بررسی بروزرسانی
settings-update-available = نسخه { $version } آماده نصب است!
settings-up-to-date = شما از آخرین نسخه استفاده می‌کنید.
settings-elevation-ok = اجرا با دسترسی Administrator (حالت TUN در دسترس است).
settings-elevation-warn = اجرا بدون دسترسی Administrator (فقط حالت پروکسی در دسترس است).

# اسپلش و نوار اعلان (Tray)
splash-checking = در حال بررسی بروزرسانی…
splash-update-title = نسخه جدید LoneShield { $version } منتشر شده است
splash-install-now = نصب بروزرسانی
splash-skip = ادامه
splash-downloading = در حال دانلود و تایید امضای SHA-256…
tray-open = باز کردن LoneShield
tray-connect = اتصال
tray-disconnect = قطع اتصال
tray-mode = حالت اتصال
tray-servers = تغییر سرور
tray-auto-fastest = خودکار (سریع‌ترین)
tray-quit = خروج از LoneShield
