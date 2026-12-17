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
| **Servers & Subscriptions** | **Routing Rules** |
| ![LoneShield Servers](docs/screenshots/servers-en.png) | ![LoneShield Rules](docs/screenshots/rules-en.png) |

### Key Features

- **7 Modern Protocols & Multi-Format Importer:**
  - Share links: `vless://` (REALITY, uTLS, Vision, WebSocket early-data, gRPC, HTTPUpgrade, XHTTP, TLS Fragment), `vmess://`, `trojan://`, `ss://` (SIP002 + legacy + UoT), `hysteria2://` / `hy2://`, `tuic://`, and `wireguard://` / `wg://`.
  - **Clash / Mihomo YAML**, **V2Ray / Xray JSON**, Base64 subscriptions, and drag-and-drop link import.
- **Smart Subscriptions:** Auto-refresh schedules (`30m`–`24h`), exponential backoff on dead links, `subscription-userinfo` traffic/expiry meter, and lossless deduplication on refresh.
- **Three Connection Modes:**
  - **VPN (TUN):** System-wide virtual tunnel (`sing-box` Wintun) with Iranian split routing.
  - **Gaming:** System-wide tunnel with per-game executable bypass before sniffing/DNS capture.
  - **Proxy:** Local SOCKS5/HTTP proxy on `127.0.0.1:10808` with optional automatic **Windows System Proxy (WinINET)** toggle (works without Administrator rights!).
- **Smart Routing & Strict Private DNS:**
  - Routing modes: **Smart (Iran Direct)**, **Global (All via Proxy)**, and **Direct Only**.
  - Custom rules by Domain, Domain Suffix, IP, CIDR, Executable, and **per-site-within-app** rules, with `BeforeIran` / `AfterIran` precedence honored in both traffic routing and DNS.
  - Strict Private DNS enabled by default to prevent ISP DNS poisoning of foreign sites, with DoT, DoH, and UDP support.
- **Security & Reliability:**
  - Windows DPAPI encrypted state storage (`%APPDATA%\LoneShield\state.ls`).
  - Idempotent Windows Defender Firewall **Kill Switch** with crash recovery.
  - Automatic server **Failover** when the active relay stops responding.
  - SHA-256 verified GitHub Releases auto-updater.
  - Native Windows tray, single-instance guard, desktop notifications, and elevated logon autostart.
- **Bilingual EN / FA with Embedded Vazirmatn Font:**
  - Powered by Fluent `.ftl` localization with automated unit tests verifying 100% EN/FA translation parity and headless `cpui-test` UI tests.

### Build from Source

Requirements: Windows 10/11 x64, Rust `1.89+` (MSVC toolchain), Visual Studio Build Tools (C++ workload), and NSIS for packaging.

```powershell
cargo test --release
cargo build --release
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin
makensis /DVERSION=1.0.0 installer\loneshield.nsi
```

---

## فارسی

**LoneShield** یک مدیر هوشمند و بومی پروکسی برای ویندوز است که کاملاً از صفر با **Rust** و فریم‌ورک سریع [CPUI](https://cpui.io) (`0.3.0`) روی هسته [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`) ساخته شده است.
مقصدهای ایرانی به صورت هوشمند **مستقیم** و ترافیک بین‌الملل از طریق **پروکسی انتخابی** عبور می‌کند—بدون مرورگر داخلی، با مصرف رم بسیار کم، فونت فارسی **وزیرمتن (Vazirmatn)** و پشتیبانی کامل دو‌زبانه فارسی/انگلیسی و چیدمان راست‌به‌چپ.

### امکانات کلیدی

- **پشتیبانی از ۷ پروتکل مدرن و فرمت‌های متنوع:** `VLESS` (همراه با REALITY، uTLS، Vision، TLS Fragment و XHTTP)، `VMess`، `Trojan`، `Shadowsocks`، `Hysteria2`، `TUIC` و `WireGuard` به‌اضافه درون‌ریزی مستقیم **Clash/Mihomo YAML**، **V2Ray/Xray JSON** و اشتراک‌های Base64.
- **مدیریت هوشمند اشتراک‌ها:** بروزرسانی زمان‌بندی‌شده، نمایش حجم مصرفی و تاریخ انقضا، و جلوگیری کامل از تکرار سرورها هنگام آپدیت.
- **سه حالت اتصال:** **VPN (تونل سراسری TUN)**، **Gaming (عبور مستقیم بازی‌ها پیش از اسنیف و DNS)** و **Proxy محلی** (با امکان تنظیم خودکار پروکسی سیستم ویندوز بدون نیاز به دسترسی ادمین).
- **مسیریابی هوشمند و DNS خصوصی ضد مسمومیت:** پشتیبانی از DoT/DoH، قوانین سفارشی بر اساس دامنه، پسوند، IP، CIDR، برنامه و هر سایت داخل یک برنامه، همراه با دیتاست‌های ایرانی MetaCubeX.
- **امنیت و پایداری:** رمزنگاری اطلاعات با Windows DPAPI، کیل‌سوئیچ امن فایروال ویندوز با بازیابی پس از کرش، تعویض خودکار سرور (Failover)، و آپدیتر خودکار با بررسی SHA-256.
- **رابط کاربری دوزبانه (فارسی/انگلیسی):** دو حالت **ساده (پیش‌فرض)** و **پیشرفته** با فونت داخلی وزیرمتن و تست خودکار یکپارچگی ترجمه‌ها.

### مجوز

کد اصلی LoneShield تحت مجوز **MIT** منتشر شده است. جزئیات مجوز وابستگی‌های متن‌باز (`sing-box`، `CPUI`، `Vazirmatn` و `meta-rules-dat`) در فایل [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) درج شده است.
