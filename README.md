# LoneShield

<p align="center">
  <img src="assets/loneshield-social-preview.jpg" alt="LoneShield" width="640" />
</p>

[English](#english) · [فارسی](#فارسی)

---

## English

**LoneShield** is an original, native Windows proxy manager written in **Rust** with [CPUI](https://cpui.io) (`0.3.0`) and powered by [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`).
It routes **Iranian destinations directly** and sends **international traffic through your selected proxy** with zero browser engine overhead, low memory usage, embedded **Vazirmatn** Persian typography, and full bilingual English/Persian RTL support.

### Screenshots

| Dashboard (English) | داشبورد (فارسی RTL) |
|---|---|
| ![LoneShield Dashboard EN](docs/screenshots/dashboard-en.png) | ![LoneShield Dashboard FA](docs/screenshots/dashboard-fa.png) |
| **Rules, Packs & Route Tester** | **LAN Sharing & Mobile QR** |
| ![LoneShield Rules](docs/screenshots/rules-en.png) | ![LoneShield LAN Sharing](docs/screenshots/sharing-en.png) |
| **Servers & Subscriptions** | **عیب‌یابی سریع و تست نشت DNS** |
| ![LoneShield Servers](docs/screenshots/servers-en.png) | ![LoneShield Diagnostics FA](docs/screenshots/diagnostics-fa.png) |

### Key Features

- **7 Modern Protocols & Multi-Format Importer:**
  - Share links & **Share/QR export** for `vless://` (REALITY, uTLS, Vision, WebSocket early-data, gRPC, HTTPUpgrade, TLS Fragment), `vmess://`, `trojan://`, `ss://` (SIP002 + legacy + UoT), `hysteria2://` / `hy2://`, `tuic://`, and `wireguard://` / `wg://`.
  - **Clash / Mihomo YAML**, **V2Ray / Xray JSON**, Base64 subscriptions, and drag-and-drop link import.
- **Seamless Server Switching & Native `urltest` Auto-Select:**
  - Switch servers in one click while connected from the Dashboard, Servers table, or System Tray submenu.
  - Enable **Auto (Fastest)** to emit native `sing-box` `urltest` across all valid servers with automatic low-latency selection.
- **Smart Routing, Built-in Rule Packs & Route Tester:**
  - Clean 2-way **Smart (Iran Direct)** vs **Global (All via Proxy)** routing.
  - **4 Built-in 1-click Rule Packs:** Ad & Tracker Blocker, AI Services (OpenAI/Claude/Gemini/Cursor), Developer Platforms (GitHub/Docker/npm/crates.io/PyPI), and Gaming Stores (Steam/Epic/Battle.net/Riot/EA).
  - **Instant Route Tester** to preview whether any domain, IP, or executable goes Direct, Proxy, or Block.
  - Custom rules by Domain, Domain Suffix, IP, CIDR, Executable, and **per-site-within-app** rules, with `BeforeIran` / `AfterIran` precedence honored in both traffic routing and DNS.
- **LAN Sharing & Mobile QR Code:**
  - Share your encrypted tunnel with phones, tablets, and consoles on the same Wi-Fi over HTTP/SOCKS5 (`0.0.0.0`), with optional username/password authentication, automatic `LocalSubnet`-only Windows Firewall rules, and a scannable mobile QR code.
- **Quick Diagnostics & DNS Leak Check:**
  - 5-check one-click diagnostics covering Domestic Iran HTTPS, International HTTPS, DNS poisoning (`10.10.34.x` sinkhole detection) & Public Exit IP, Active Proxy Relay latency, and Core/Dataset/Privilege health.
- **Three Connection Modes:**
  - **VPN (TUN):** System-wide virtual tunnel (`sing-box` Wintun) with Iranian split routing and **IPv6 leak protection** enabled by default.
  - **Gaming:** System-wide tunnel with per-game executable bypass before sniffing/DNS capture.
  - **Proxy:** Local SOCKS5/HTTP proxy on `127.0.0.1:10808` with optional automatic **Windows System Proxy (WinINET)** toggle (works without Administrator rights!).
- **Security, Encrypted Backups & Desktop Integration:**
  - Windows DPAPI encrypted state storage (`%APPDATA%\LoneShield\state.ls`).
  - **Encrypted Backup & Restore (`.lsbackup`):** Argon2id + XChaCha20-Poly1305 authenticated backups of all servers, subscriptions, rules, and settings.
  - Idempotent Windows Defender Firewall **Kill Switch** with crash recovery, automatic server **Failover**, and SHA-256 verified GitHub Releases auto-updater.
  - Native Windows tray with **Mode & Server submenus**, global shortcut **`Ctrl+Alt+L`**, single-instance guard, desktop notifications, and elevated logon autostart.
- **Bilingual EN / FA with Embedded Vazirmatn Font:**
  - Powered by Fluent `.ftl` localization with automated unit tests verifying 100% EN/FA translation parity and headless `cpui-test` UI tests.

### Build from Source

Requirements: Windows 10/11 x64, Rust `1.89+` (MSVC toolchain), Visual Studio Build Tools (C++ workload), and NSIS for packaging.

```powershell
cargo test --release
cargo build --release
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin
makensis /DVERSION=1.1.0 installer\loneshield.nsi
```

---

## فارسی

**LoneShield** یک مدیر هوشمند و بومی پروکسی برای ویندوز است که کاملاً از صفر با **Rust** و فریم‌ورک سریع [CPUI](https://cpui.io) (`0.3.0`) روی هسته [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`) ساخته شده است.
مقصدهای ایرانی به صورت هوشمند **مستقیم** و ترافیک بین‌الملل از طریق **پروکسی انتخابی** عبور می‌کند—بدون مرورگر داخلی، با مصرف رم بسیار کم، فونت فارسی **وزیرمتن (Vazirmatn)** و پشتیبانی کامل دو‌زبانه فارسی/انگلیسی و چیدمان راست‌به‌چپ.

### امکانات کلیدی

- **پشتیبانی از ۷ پروتکل مدرن + اشتراک‌گذاری با QR کد:** `VLESS` (همراه با REALITY، uTLS، Vision و TLS Fragment)، `VMess`، `Trojan`، `Shadowsocks`، `Hysteria2`، `TUIC` و `WireGuard` به‌اضافه درون‌ریزی مستقیم **Clash/Mihomo YAML**، **V2Ray/Xray JSON** و اشتراک‌های Base64.
- **تعویض یک‌کلیک سرور در حالت متصل و انتخاب خودکار سریع‌ترین سرور (`urltest`):** تغییر سرور بدون نیاز به قطع دستی از داشبورد، لیست سرورها یا منوی System Tray.
- **مسیریابی هوشمند، پک‌های آماده قوانین و تستر مسیر:** دو حالت شفاف **هوشمند (ایران مستقیم)** و **سراسری**، ۴ پک یک‌کلیک آماده (مسدودساز تبلیغات، سرویس‌های هوش مصنوعی، سرویس‌های برنامه‌نویسی و فروشگاه‌های بازی)، تست آنی مسیر دامنه/آی‌پی/برنامه و قوانین سفارشی.
- **اشتراک‌گذاری روی شبکه محلی (LAN Sharing) با QR کد:** اشتراک اتصال رمزنگاری‌شده با موبایل و کنسول بازی روی همین وای‌فای همراه با نام کاربری/رمز عبور و قانون فایروال امنِ محدود به `LocalSubnet`.
- **عیب‌یابی سریع و تست نشت/مسمومیت DNS:** ۵ تست سریع شامل اینترنت ایران، دسترسی بین‌المللی، تشخیص مسمومیت DNS (`10.10.34.x`) و آی‌پی خروجی، پینگ سرور فعال و سلامت هسته.
- **امنیت و پشتیبان‌گیری رمزنگاری‌شده (`.lsbackup`):** ذخیره‌سازی امن با Windows DPAPI، پشتیبان‌گیری و بازیابی با استاندارد **Argon2id + XChaCha20-Poly1305**، مسدودسازی نشت **IPv6** در حالت TUN، کیل‌سوئیچ امن فایروال ویندوز، کلید میانبر سراسری **`Ctrl+Alt+L`** و آپدیتر خودکار با بررسی SHA-256.
- **رابط کاربری دوزبانه (فارسی/انگلیسی):** دو حالت **ساده (پیش‌فرض)** و **پیشرفته** با فونت داخلی وزیرمتن و تست خودکار یکپارچگی ترجمه‌ها.

### مجوز

کد اصلی LoneShield تحت مجوز **MIT** منتشر شده است. جزئیات مجوز وابستگی‌های متن‌باز (`sing-box`، `CPUI`، `Vazirmatn` و `meta-rules-dat`) در فایل [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) درج شده است.
