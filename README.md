# LoneShield

<p align="center">
  <img src="assets/loneshield-social-preview.jpg" alt="LoneShield" width="640" />
</p>

[English](#english) · [فارسی](#فارسی)

---

## English

**LoneShield v2.2** is an original, native Windows proxy manager written in **Rust** with [CPUI](https://cpui.io) (`0.3.0`) and powered by [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`).
Designed with a **serene minimal static layout** (zero outer page scroll from `940×640` to `1920×1080+`), crisp **vector country flags**, single-core **keep-alive 1-RTT relay latency engine**, unified **4-panel collapsible Tools accordion** (Traffic & Active Apps, LAN Sharing, Diagnostics, Logs), **4-category sidebar Settings**, interactive **Power Shield Orb**, real-time **throughput sparkline**, **Dark & Light Cosmic Violet themes**, embedded **Vazirmatn** Persian typography, and full bilingual English/Persian RTL support—with zero WebView overhead.

### Screenshots

| Home Bento (Dark — English) | خانه (تاریک — فارسی RTL) |
|---|---|
| ![LoneShield Home Dark EN](docs/screenshots/dashboard-en.png) | ![LoneShield Home Dark FA](docs/screenshots/dashboard-fa.png) |
| **Home Bento (Pearl Violet Light)** | **Visual Server Cards & Signal Bars** |
| ![LoneShield Home Light EN](docs/screenshots/dashboard-light-en.png) | ![LoneShield Servers](docs/screenshots/servers-en.png) |
| **Rules, 1-Click Packs & Route Tester** | **LAN Sharing & Mobile QR** |
| ![LoneShield Rules](docs/screenshots/rules-en.png) | ![LoneShield LAN Sharing](docs/screenshots/sharing-en.png) |
| **Quick Diagnostics & DNS Leak Check (FA)** | **Settings & Encrypted Backup (FA)** |
| ![LoneShield Diagnostics FA](docs/screenshots/diagnostics-fa.png) | ![LoneShield Settings FA](docs/screenshots/settings-fa.png) |

### Key Features

- **Modern Bento UI & Dual Dark/Light Themes:**
  - Floating top pill navigation dock (`Home`, `Servers`, `Rules`, `Tools`, `Settings`) with instant **Dark / Light** theme switcher and **EN / FA** RTL mirroring.
  - Tactile **Power Shield Orb** centerpiece with live uptime counter, 4-step startup progress, quick-toggle Bento tiles, real-time **dual-series Download/Upload sparkline**, and circular **Traffic Split Donut Ring**.
  - **Visual Server Card Grid** with crisp custom vector country flags, single-core keep-alive 1-RTT latency probes, realistic signal bars, protocol filter chips, and 1-click Share/QR modal.
- **7 Modern Protocols & Multi-Format Importer:**
  - Share links & **Share/QR export** for `vless://` (REALITY, uTLS, Vision, WebSocket early-data, gRPC, HTTPUpgrade, TLS Fragment), `vmess://`, `trojan://`, `ss://` (SIP002 + legacy + UoT), `hysteria2://` / `hy2://`, `tuic://`, and `wireguard://` / `wg://`.
  - **Clash / Mihomo YAML**, **V2Ray / Xray JSON**, Base64 subscriptions, and drag-and-drop link import.
- **Seamless Server Switching & Native `urltest` Auto-Select:**
  - Switch servers in one click while connected from Home, Servers, or the System Tray submenu.
  - Enable **Auto (Fastest)** to emit native `sing-box` `urltest` across all valid servers with automatic low-latency selection.
- **Smart Routing, Built-in Rule Packs & Route Tester:**
  - Clean 2-way **Smart (Iran Direct)** vs **Global (All via Proxy)** routing.
  - **4 Built-in 1-click Rule Packs:** Ad & Tracker Blocker, AI Services (OpenAI/Claude/Gemini/Cursor), Developer Platforms (GitHub/Docker/npm/crates.io/PyPI), and Gaming Stores (Steam/Epic/Battle.net/Riot/EA).
  - **Instant Route Tester** to preview whether any domain, IP, or executable goes Direct, Proxy, or Block.
- **Tools Hub (LAN Sharing · Quick Diagnostics · Live Logs):**
  - **LAN Sharing:** Share your encrypted tunnel with phones, tablets, and consoles on the same Wi-Fi over HTTP/SOCKS5 (`0.0.0.0`), with optional auth, automatic `LocalSubnet`-only Windows Firewall rules, and scannable mobile QR code.
  - **Quick Diagnostics:** 5-check one-click diagnostics covering Domestic Iran HTTPS, International HTTPS, DNS poisoning (`10.10.34.x` sinkhole detection) & Public Exit IP, Active Proxy Relay latency, and Core/Dataset/Privilege health.
- **Security, Encrypted Backups & Desktop Integration:**
  - Windows DPAPI encrypted state storage (`%APPDATA%\LoneShield\state.ls`) + **IPv6 leak protection** in TUN mode.
  - **Encrypted Backup & Restore (`.lsbackup`):** Argon2id + XChaCha20-Poly1305 authenticated backups of all servers, subscriptions, rules, and settings.
  - Idempotent Windows Defender Firewall **Kill Switch**, automatic **Failover**, SHA-256 verified auto-updater, System Tray submenus, and global shortcut **`Ctrl+Alt+L`**.

### Build from Source

Requirements: Windows 10/11 x64, Rust `1.89+` (MSVC toolchain), Visual Studio Build Tools (C++ workload), and NSIS for packaging.

```powershell
cargo test --release
cargo build --release
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin
makensis /DVERSION=2.2.0 installer\loneshield.nsi
```

---

## فارسی

**LoneShield v2.2** یک مدیر هوشمند و بومی پروکسی برای ویندوز است که کاملاً از صفر با **Rust** و فریم‌ورک سریع [CPUI](https://cpui.io) (`0.3.0`) روی هسته [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`) ساخته شده است.
نسخه ۲.۲ دارای **طراحی مینیمال، خلوت و کاملاً استاتیک بدون اسکرول صفحه** (از `940×640` تا `1920×1080+`)، **پرچم‌های وکتور کشورها**، موتور تست پینگ دقیق تک‌هسته‌ای (`1-RTT`)، **مرکز ابزارهای آکاردئونی ۴ بخشی** (ترافیک و برنامه‌ها، اشتراک LAN، عیب‌یابی، گزارش‌ها)، **تنظیمات دسته‌بندی‌شده سایدباری**، گوی تعاملی اتصال، تم تاریک و روشن، فونت داخلی **وزیرمتن (Vazirmatn)** و پشتیبانی کامل راست‌به‌چپ (RTL) است.

### امکانات کلیدی

- **رابط کاربری مدرن Bento با تم تاریک و روشن:** نوار ناوبری شناور ۵ تبه در بالا بدون سایدبار سنگین، گوی تعاملی اتصال، نمودار موجی لحظه‌ای دانلود/آپلود، حلقه تفکیک ترافیک مستقیم/پروکسی و کارت‌های بصری سرورها با آنتن ۴ خطی پینگ و فیلتر پروتکل.
- **پشتیبانی از ۷ پروتکل مدرن + اشتراک‌گذاری با QR کد:** `VLESS` (همراه با REALITY، uTLS، Vision و TLS Fragment)، `VMess`، `Trojan`، `Shadowsocks`، `Hysteria2`، `TUIC` و `WireGuard` به‌اضافه درون‌ریزی مستقیم **Clash/Mihomo YAML**، **V2Ray/Xray JSON** و اشتراک‌های Base64.
- **تعویض یک‌کلیک سرور در حالت متصل و انتخاب خودکار سریع‌ترین سرور (`urltest`):** تغییر سرور بدون قطع دستی از صفحه اصلی، لیست سرورها یا منوی System Tray.
- **مسیریابی هوشمند، پک‌های آماده قوانین و تستر مسیر:** دو حالت شفاف **هوشمند (ایران مستقیم)** و **سراسری**، ۴ پک یک‌کلیک آماده (مسدودساز تبلیغات، هوش مصنوعی، برنامه‌نویسی و فروشگاه‌های بازی) و تست آنی مسیر دامنه/آی‌پی/برنامه.
- **مرکز ابزارها (اشتراک LAN، عیب‌یابی سریع، گزارش زنده):** اشتراک اتصال با موبایل و کنسول روی وای‌فای همراه با QR کد و فایروال امن `LocalSubnet`، به‌علاوه ۵ تست سریع برای تشخیص مسمومیت DNS (`10.10.34.x`) و آی‌پی خروجی.
- **امنیت و پشتیبان‌گیری رمزنگاری‌شده (`.lsbackup`):** ذخیره‌سازی امن با Windows DPAPI، پشتیبان‌گیری و بازیابی با استاندارد **Argon2id + XChaCha20-Poly1305**، مسدودسازی نشت **IPv6** در حالت TUN، کیل‌سوئیچ امن فایروال ویندوز، کلید میانبر سراسری **`Ctrl+Alt+L`** و آپدیتر خودکار با بررسی SHA-256.

### مجوز

کد اصلی LoneShield تحت مجوز **MIT** منتشر شده است. جزئیات مجوز وابستگی‌های متن‌باز (`sing-box`، `CPUI`، `Vazirmatn` و `meta-rules-dat`) در فایل [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) درج شده است.
