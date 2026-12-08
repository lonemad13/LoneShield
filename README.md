# RouteX

[English](#english) · [فارسی](#فارسی)

---

## English

**RouteX** is a Windows proxy manager built on [sing-box](https://github.com/SagerNet/sing-box).
You import V2Ray-style configurations (VLESS, VMess, Trojan, Shadowsocks), and RouteX runs a system-wide TUN tunnel that sends **Iranian destinations directly** and **everything else through your selected proxy**.

The interface is native Rust drawn with [CPUI](https://cpui.io), rendered on the CPU: no browser engine, no WebView, a small executable and a light memory footprint.

> This project was vibe-coded with [Claude](https://claude.ai) (Claude Code). Review the code before relying on it for anything important.

### Screenshots

![Dashboard: connection, live speeds, routing split and the programs using the tunnel](docs/screenshots/dashboard.png)

| Servers | Rules |
|---|---|
| ![Servers and subscriptions with relay delay](docs/screenshots/servers.png) | ![Evaluation order and custom rules](docs/screenshots/rules.png) |
| **Connection logs** | **Settings** |
| ![Connection logs with route, duration and status](docs/screenshots/logs.png) | ![Kill switch, DNS and sing-box settings](docs/screenshots/settings.png) |

*Screenshots use sample data; the servers and addresses shown are not real.*

### Modes

| Mode | What it does |
|---|---|
| **VPN** | System-wide tunnel. Every app goes through RouteX: Iranian destinations go direct, everything else through the proxy. |
| **Gaming** | Like VPN, but the games you choose bypass RouteX completely: their traffic and DNS leave unchanged, before any sniffing or DNS capture, so a game booster or gaming DNS keeps working. Pick a game while it runs, choose its `.exe`, or type its name. |
| **Proxy** | No system-wide tunnel. RouteX opens a SOCKS5 and HTTP proxy at `127.0.0.1:10808` (port changeable in Settings) with the same Iranian-direct routing, for apps you point at it. |

Windows routes are global, so a game in Gaming mode still passes through the tunnel adapter, but RouteX forwards it untouched to its original destination. A booster that creates its own VPN adapter conflicts with any system-wide tunnel; use Proxy mode with those.

### Features

- Import share links (`vless://`, `vmess://`, `trojan://`, `ss://`), V2Ray/Xray JSON and base64 subscription bodies.
- Subscriptions, refreshed every 6 hours; a failed refresh keeps the existing servers.
- Relay-delay test for each server (a real request through the proxy) and a "Use fastest" button.
- Smart routing: private IPs → Iranian domains → Iranian IP ranges (IPv4 + IPv6) → your rules → proxy.
- Custom rules by domain, domain suffix, IP, CIDR or **program** (`chrome.exe`), each Direct or Proxy.
- Dashboard: latency, public IP, live speeds, direct/proxy split, the programs using the tunnel and the route each takes, with one-click "Always direct" / "Always proxy" / "Reset" per program, and a 7-day traffic chart.
- Per-site control inside a program: open a mixed app such as Chrome to see every site it reaches, and set Direct or Proxy for one site in that program only (a rule matching both the site and the program).
- DNS: Iranian domains use a direct resolver, others a resolver reached through the proxy.
- Kill switch (opt-in): blocks traffic outside the tunnel while connected; firewall defaults are restored on disconnect and after a crash.
- Start with Windows (elevated, minimised to the tray), tray menu with connect/disconnect and server switching.
- Iranian rule-sets from [MetaCubeX/meta-rules-dat](https://github.com/MetaCubeX/meta-rules-dat), validated before use, with the previous set kept as a fallback and a daily update.
- Stored credentials encrypted with Windows DPAPI. Crash recovery removes leftover routes and processes.
- Update check against GitHub Releases, with **Update now** (downloads, installs in place and restarts) and an optional automatic update at start-up while disconnected.
- One RouteX at a time: opening it again brings the running window forward. Installers update the existing install in place.
- **RouteX Doctor**: scans the network, DNS, core, server, tunnel adapter and routing, explains each problem in plain words with its impact and severity, and repairs what it safely can (after asking first when a repair interrupts the connection). Every repair is verified by running the checks again; problems and repairs are kept in a history. A background monitor records drops and an unresponsive server, and can reconnect once by itself.
- **Profiles**: General, Gaming, Development, Privacy and Custom, plus your own. Each keeps its own server, mode, rules, DNS and connection behaviour; switch, rename, duplicate, import/export (without credentials) and set a default.
- **Intelligence**: scores servers from real measurements (latency, jitter, loss, uptime, speed tests) for the scenario you are in, so a steady server beats a fast but unstable one for gaming. Recommendations, insights backed by numbers, 24-hour history, and an opt-in automatic switch when the server stops answering.
- **Live Network Map**: programs → route (direct, proxy server, local) → destinations, live, with search, filters, zoom, pan and details for every node; site names can be shortened for privacy.
- **Quick Actions**: global keyboard shortcuts with conflict detection, a Quick Actions palette, a mini always-on-top window, a richer tray menu (status, profiles, recent servers, recommended server) and Windows notifications you can choose.
- **Network Diagnostics**: one-click scan of connectivity, DNS, proxy, TUN, routing and IPv4/IPv6 with pass/warning/fail results, timings, plain explanations and technical details; export a report without credentials, server addresses or subscription data.

### Requirements

- Windows 10 or 11, x64. Windows 7 is not supported (CPUI and current sing-box builds require Windows 10).
- **Administrator rights**: TUN mode needs them; Windows asks at launch.

### Install

Download `RouteX_<version>_x64-setup.exe` from [Releases](https://github.com/Sajjadcnr/RouteX/releases). The installer includes the sing-box core. Updating keeps your servers, rules and settings.

Closing the window keeps RouteX running in the tray. Use **Quit RouteX** in the tray menu to exit; it disconnects first.

### Build from source

Requirements: Rust 1.89 or newer (MSVC toolchain), Visual Studio Build Tools with the C++ workload, and [NSIS](https://nsis.sourceforge.io) for the installer.

```powershell
cargo build --release                          # target\release\routex.exe
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin # sing-box core for the installer
makensis /DVERSION=0.3.0 installer\routex.nsi  # dist\RouteX_0.3.0_x64-setup.exe
```

`cargo test` needs an elevated terminal, because the binary carries the administrator manifest.
`routex --screenshots <folder>` renders every page to PNG files with CPUI's offscreen renderer; add `--demo` to render sample data instead of your own (this is how the README images are made).
Set `ROUTEX_DATA_DIR` to run a development build with its own data folder.

### CI and releases

- `.github/workflows/ci.yml` runs tests and a release build on every push and pull request.
- `.github/workflows/release.yml` runs when you push a tag `vX.Y.Z`. It stops if the tag does not match the version in `Cargo.toml`, then builds the installer and publishes it to a GitHub Release.

### Licence and disclaimer

sing-box is licensed under GPL-3.0 and its licence file ships with the installer. CPUI is licensed under Apache-2.0. The Iranian rule-sets come from MetaCubeX/meta-rules-dat. You are responsible for complying with the laws that apply to you when you use a proxy or tunnel.

---

## فارسی

**RouteX** یک مدیر پروکسی برای ویندوز است که روی [sing-box](https://github.com/SagerNet/sing-box) ساخته شده است.
کانفیگ‌های V2Ray (VLESS، VMess، Trojan، Shadowsocks) را وارد می‌کنید و RouteX یک تونل TUN در سطح سیستم راه می‌اندازد که **مقصدهای ایرانی را مستقیم** و **بقیه را از طریق پروکسی انتخابی** می‌فرستد.

رابط کاربری به‌صورت native با Rust و [CPUI](https://cpui.io) ساخته شده و با CPU رسم می‌شود: بدون مرورگر و WebView، با فایل اجرایی کوچک و مصرف حافظه کم.

> این پروژه با [Claude](https://claude.ai) (Claude Code) و به روش «وایب کدینگ» ساخته شده است. پیش از استفاده در کارهای مهم، کد را بررسی کنید.

### تصاویر

![داشبورد: اتصال، سرعت زنده، تقسیم مسیر و برنامه‌هایی که از تونل استفاده می‌کنند](docs/screenshots/dashboard.png)

| سرورها | قوانین |
|---|---|
| ![سرورها و اشتراک‌ها با تأخیر رله](docs/screenshots/servers.png) | ![ترتیب بررسی و قوانین سفارشی](docs/screenshots/rules.png) |
| **گزارش اتصال‌ها** | **تنظیمات** |
| ![گزارش اتصال‌ها با مسیر، مدت و وضعیت](docs/screenshots/logs.png) | ![کیل‌سوئیچ، DNS و تنظیمات sing-box](docs/screenshots/settings.png) |

*تصاویر با داده نمونه ساخته شده‌اند؛ سرورها و آدرس‌های نشان‌داده‌شده واقعی نیستند.*

### حالت‌ها

| حالت | کاری که انجام می‌دهد |
|---|---|
| **VPN** | تونل در سطح سیستم. همه برنامه‌ها از RouteX رد می‌شوند: مقصدهای ایرانی مستقیم و بقیه از طریق پروکسی. |
| **Gaming** | مثل VPN، اما بازی‌هایی که انتخاب می‌کنید کاملاً از RouteX عبور می‌کنند: ترافیک و DNS آن‌ها قبل از هر پردازشی بدون تغییر خارج می‌شود، تا بوستر بازی یا DNS گیمینگ شما کار کند. بازی را در حال اجرا انتخاب کنید، فایل `.exe` آن را بدهید یا نامش را بنویسید. |
| **Proxy** | بدون تونل سراسری. RouteX یک پروکسی SOCKS5 و HTTP روی `127.0.0.1:10808` باز می‌کند (پورت از تنظیمات قابل تغییر است) با همان مسیریابی ایرانی/خارجی، برای برنامه‌هایی که به آن وصلشان می‌کنید. |

در ویندوز مسیرها سراسری هستند، پس بازی در حالت Gaming همچنان از آداپتور تونل رد می‌شود، اما RouteX آن را بدون دستکاری به مقصد اصلی‌اش می‌فرستد. بوسترهایی که خودشان آداپتور VPN جدا می‌سازند با هر تونل سراسری تداخل دارند؛ برای آن‌ها از حالت Proxy استفاده کنید.

### امکانات

- وارد کردن لینک‌های اشتراک (`vless://`، `vmess://`، `trojan://`، `ss://`)، JSON به سبک V2Ray/Xray و متن اشتراک base64.
- اشتراک‌ها هر ۶ ساعت بروزرسانی می‌شوند؛ اگر بروزرسانی خطا بدهد، سرورهای قبلی حفظ می‌شوند.
- تست تأخیر رله برای هر سرور (درخواست واقعی از طریق پروکسی) و دکمه «سریع‌ترین».
- مسیریابی هوشمند: آی‌پی‌های خصوصی ← دامنه‌های ایرانی ← آی‌پی‌های ایرانی (IPv4 و IPv6) ← قوانین شما ← پروکسی.
- قوانین سفارشی بر اساس دامنه، پسوند دامنه، آی‌پی، CIDR یا **برنامه** (مثلاً `chrome.exe`)، هرکدام مستقیم یا پروکسی.
- داشبورد: تأخیر، آی‌پی عمومی، سرعت زنده، تقسیم مستقیم/پروکسی، برنامه‌هایی که از تونل استفاده می‌کنند و مسیر هرکدام، با دکمه‌های «همیشه مستقیم»، «همیشه پروکسی» و «ریست»، و نمودار ترافیک ۷ روزه.
- کنترل هر سایت داخل یک برنامه: یک برنامه ترکیبی مثل کروم را باز کنید تا همه سایت‌هایی که به آن‌ها وصل می‌شود را ببینید، و برای یک سایت فقط در همان برنامه مستقیم یا پروکسی تعیین کنید.
- DNS: دامنه‌های ایرانی با resolver مستقیم و بقیه با resolver از طریق پروکسی.
- کیل‌سوئیچ (اختیاری): وقتی متصلید، ترافیک خارج از تونل بلاک می‌شود؛ تنظیمات فایروال هنگام قطع اتصال و بعد از کرش برگردانده می‌شود.
- اجرا با ویندوز (با دسترسی ادمین و کوچک‌شده در تری)، و منوی تری برای اتصال، قطع و تغییر سرور.
- قوانین ایرانی از [MetaCubeX/meta-rules-dat](https://github.com/MetaCubeX/meta-rules-dat) که قبل از استفاده اعتبارسنجی می‌شوند، با نسخه پشتیبان و بروزرسانی روزانه.
- اطلاعات ورود سرورها با DPAPI ویندوز رمزنگاری می‌شوند. بعد از کرش، مسیرها و پروسه‌های باقیمانده پاک می‌شوند.
- بررسی نسخه جدید از Releases گیت‌هاب، با دکمه **Update now** (دانلود، نصب روی همان نسخه و اجرای دوباره) و آپدیت خودکار اختیاری هنگام اجرا وقتی متصل نیستید.
- فقط یک RouteX اجرا می‌شود: اگر دوباره بازش کنید، همان پنجره قبلی جلو می‌آید. نصب‌کننده نسخه جدید را روی نسخه قبلی نصب می‌کند.
- **RouteX Doctor**: شبکه، DNS، هسته، سرور، آداپتور تونل و مسیریابی را بررسی می‌کند، هر مشکل را به زبان ساده با اثر و شدتش توضیح می‌دهد و آنچه را بی‌خطر است خودش درست می‌کند (اگر اتصال قطع شود، اول می‌پرسد). نتیجه هر تعمیر با بررسی دوباره تأیید و در تاریخچه ثبت می‌شود.
- **پروفایل‌ها**: عمومی، گیمینگ، توسعه، حریم خصوصی و سفارشی؛ هرکدام سرور، حالت، قوانین، DNS و رفتار اتصال خودش را دارد.
- **هوشمندی**: امتیاز سرورها از اندازه‌گیری واقعی (تأخیر، جیتر، از دست رفتن درخواست، پایداری، تست سرعت) بر اساس کاربری، پیشنهاد سرور، بینش‌های مستند و تاریخچه ۲۴ ساعته.
- **نقشه زنده شبکه**: برنامه‌ها ← مسیر (مستقیم، سرور پروکسی، محلی) ← مقصدها، به‌صورت زنده با جستجو، فیلتر، زوم و جزئیات.
- **اقدامات سریع**: میانبرهای سراسری کیبورد با تشخیص تداخل، پنل اقدامات سریع، پنجره کوچک همیشه‌رو، منوی کامل‌تر تری و اعلان‌های ویندوز.
- **عیب‌یابی شبکه**: بررسی یک‌کلیکی اتصال، DNS، پروکسی، TUN، مسیریابی و IPv4/IPv6 با نتیجه، زمان و توضیح، و خروجی گزارش بدون اطلاعات محرمانه.

### پیش‌نیازها

- ویندوز ۱۰ یا ۱۱ با معماری x64. ویندوز ۷ پشتیبانی نمی‌شود (CPUI و نسخه‌های فعلی sing-box ویندوز ۱۰ لازم دارند).
- **دسترسی Administrator**: حالت TUN به آن نیاز دارد و ویندوز هنگام اجرا آن را می‌پرسد.

### نصب

فایل `RouteX_<version>_x64-setup.exe` را از صفحه [Releases](https://github.com/Sajjadcnr/RouteX/releases) دانلود کنید. هسته sing-box داخل نصب‌کننده است. با بروزرسانی، سرورها، قوانین و تنظیمات شما حفظ می‌شوند.

با بستن پنجره، RouteX در تری می‌ماند. برای خروج از منوی تری گزینه **Quit RouteX** را بزنید؛ قبل از خروج اتصال قطع می‌شود.

### ساخت از سورس

نیازمندی‌ها: Rust نسخه ۱.۸۹ به بالا (toolchain مربوط به MSVC)، Visual Studio Build Tools با بخش C++، و [NSIS](https://nsis.sourceforge.io) برای ساخت نصب‌کننده.

```powershell
cargo build --release                          # target\release\routex.exe
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin # هسته sing-box برای نصب‌کننده
makensis /DVERSION=0.3.0 installer\routex.nsi  # dist\RouteX_0.3.0_x64-setup.exe
```

اجرای `cargo test` به ترمینال با دسترسی Administrator نیاز دارد، چون فایل اجرایی manifest ادمین دارد.
دستور `routex --screenshots <folder>` همه صفحه‌ها را با رندر offscreen خود CPUI به فایل PNG تبدیل می‌کند؛ با افزودن `--demo` به جای داده شما از داده نمونه استفاده می‌شود (تصاویر README همین‌طور ساخته شده‌اند).
با متغیر `ROUTEX_DATA_DIR` می‌توانید نسخه توسعه را با پوشه داده جداگانه اجرا کنید.

### CI و ریلیز

- فایل `.github/workflows/ci.yml` در هر push و pull request تست‌ها و build نسخه release را اجرا می‌کند.
- فایل `.github/workflows/release.yml` وقتی تگ `vX.Y.Z` push شود اجرا می‌شود. اگر تگ با نسخه `Cargo.toml` یکی نباشد متوقف می‌شود؛ در غیر این صورت نصب‌کننده را می‌سازد و در یک Release در گیت‌هاب منتشر می‌کند.

### لایسنس و سلب مسئولیت

sing-box تحت لایسنس GPL-3.0 است و فایل لایسنس آن همراه نصب‌کننده است. CPUI تحت لایسنس Apache-2.0 است. قوانین ایرانی از MetaCubeX/meta-rules-dat گرفته شده‌اند. استفاده از پروکسی یا تونل بر عهده شماست و باید با قوانین حاکم بر شما مطابقت داشته باشد.
