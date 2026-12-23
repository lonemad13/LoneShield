# LoneShield

<p align="center">
  <img src="assets/loneshield-social-preview.jpg" alt="LoneShield" width="640" />
</p>

[English](#english) · [فارسی](#فارسی)

---

## English

**LoneShield v3.6** is an original, native Windows proxy manager written in **Rust** with [CPUI](https://cpui.io) (`0.3.0`) and powered by [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`).
Engineered for **sub-second native Win32 connect/disconnect** (zero PowerShell child processes, native IP Helper + COM Defender Firewall, adaptive loopback readiness probing) and an **ultra-low CPU & RAM footprint** (event-driven UI rendering, O(1) `Arc` snapshots, `GOGC`/`GOMEMLIMIT` core tuning, automatic tray working-set trimming). Designed with a **whisper-clean frameless titlebar** (with native Windows 11 Snap Layouts and a `Ctrl+K` Quick Command Palette), a **persistent RTL/LTR sidebar shell**, a **geographically accurate WGS-84 World Tunnel Map** (`Iran ➔ Exact Destination Country`) with breathing Power Shield Orb, **smooth cubic Bezier throughput sparklines**, **dual Grid & v2rayN-style List server views** with **1-click Clipboard Paste (`Ctrl+V`)**, **Subscription & Favorite (`★`) filter tabs**, **1-click Dead Server cleanup**, **dual HTTP 1-RTT (raw SOCKS5) & TCPing latency engine**, crisp **official HiDPI country flags (83 nations)**, embedded **Vazirmatn** Persian typography, and zero WebView overhead.

### Screenshots

| Home Bento (Dark — English) | خانه (تاریک — فارسی RTL) |
|---|---|
| ![LoneShield Home Dark EN](docs/screenshots/dashboard-en.png) | ![LoneShield Home Dark FA](docs/screenshots/dashboard-fa.png) |
| **Servers (Card View)** | **Servers (Compact v2rayN List — FA)** |
| ![LoneShield Servers](docs/screenshots/servers-en.png) | ![LoneShield Servers List FA](docs/screenshots/servers-list-fa.png) |
| **Rules, 1-Click Packs & Route Tester** | **LAN Sharing & Mobile QR** |
| ![LoneShield Rules](docs/screenshots/rules-en.png) | ![LoneShield LAN Sharing](docs/screenshots/sharing-en.png) |
| **Quick Diagnostics & DNS Leak Check (FA)** | **Settings & Encrypted Backup (FA)** |
| ![LoneShield Diagnostics FA](docs/screenshots/diagnostics-fa.png) | ![LoneShield Settings FA](docs/screenshots/settings-fa.png) |

### Key Features

- **Flagship v3.1 Desktop UI & Dual Dark/Light Themes:**
  - **Frameless Integrated Titlebar** with native OS drag, Windows 11 Snap Layouts, and a Raycast-style **`Ctrl+K` Quick Command Palette** to switch servers or run actions in milliseconds.
  - Persistent **RTL/LTR Sidebar Rail** with live always-visible connection status pill and 1-click connect/disconnect toggle from any page.
  - Atmospheric **Dotted World Tunnel Map** (`IR ➔ Active Exit Node`) + breathing **Power Shield Orb**, unified 4-metric KPI strip with live **Exit Country Flag**, smooth **cubic Bezier Download/Upload sparkline**, and 2-tab **Active Apps (with smart categorized icons) / Usage & Subscription** panel.
  - **Dual Server Views (Calm Cards & Compact v2rayN-style List)** with 1-click **Default / Ping ↑ / Name sorting**, crisp vector country flags, dual **HTTP Real Delay** (raw SOCKS5 keep-alive 1-RTT) & **TCPing** latency modes with configurable test URL, signal bars, protocol chips, and 1-click Share/QR modal.
- **Smart Subscriptions (Auto-Refresh + Auto-Ping & Info Notices):** Automatically refreshes subscriptions and pings all servers on startup with a live progress bar, optionally auto-connects to the fastest server, cleanly extracts & displays provider version/expiry/service-name notices (e.g. `0:100` panel info nodes and `announce` headers) on Servers & Home, and automatically reconnects cleanly after Windows Sleep/Wake or Wi-Fi/Ethernet network switches.
- **Visual Per-App Split Tunneling (Blacklist & Whitelist Modes):** 1-click searchable Windows app selector to bypass specific apps OR route **only selected apps** (both connections and DNS) through the encrypted proxy while keeping the rest of Windows direct.
- **Dynamic Status System Tray Icon:** Live color-coded taskbar status indicator (Purple = Disconnected, Emerald = Connected, Amber = Reconnecting, Rose = Error) with full server/mode submenus.
- **7 Modern Protocols & Multi-Format Importer:**
  - Share links & **Share/QR export** for `vless://` (REALITY, uTLS, Vision, WebSocket early-data, gRPC, HTTPUpgrade, TLS Fragment), `vmess://`, `trojan://`, `ss://` (SIP002 + legacy + UoT), `hysteria2://` / `hy2://`, `tuic://`, and `wireguard://` / `wg://`.
  - **Clash / Mihomo YAML**, **V2Ray / Xray JSON**, Base64 subscriptions, and drag-and-drop link import.
- **Seamless Server Switching & Native `urltest` Auto-Select:**
  - Switch servers in one click while connected from Home, Servers, or the System Tray submenu.
  - Enable **Auto (Fastest)** to emit native `sing-box` `urltest` across all valid servers with automatic low-latency selection.
- **Smart Routing, Built-in Rule Packs & Route Tester:**
  - Clean 2-way **Smart (Iran Direct)** vs **Global (All via Proxy)** routing backed by daily **`Chocolate4U/Iran-sing-box-rules`** (`300 KB+` `geosite-ir.srs` + `geoip-ir.srs`) covering `.ir` and tens of thousands of Iran-hosted `.com`/`.net`/`.org` domains, plus automatic **`action: resolve`** before `geoip-ir` in Proxy & LAN Sharing modes.
  - **5 Built-in 1-click Rule Packs:** **Iranian Apps & Services (Direct — enabled by default)** for Windows desktop apps (`Eitaa`, `Bale`, `Rubika`, `Shad`, `SoroushPlus`, `Skyroom`, exchanges, etc.) & major non-`.ir` sites, Ad & Tracker Blocker, AI Services (OpenAI/Claude/Gemini/Cursor), Developer Platforms (GitHub/Docker/npm/crates.io/PyPI), and Gaming Stores (Steam/Epic/Battle.net/Riot/EA).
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
makensis /DVERSION=3.6.0 installer\loneshield.nsi
```

---

## فارسی

**LoneShield v3.6** یک مدیر هوشمند و بومی پروکسی برای ویندوز است که کاملاً از صفر با **Rust** و فریم‌ورک سریع [CPUI](https://cpui.io) (`0.3.0`) روی هسته [sing-box](https://github.com/SagerNet/sing-box) (`1.14.x`) ساخته شده است.
نسخه ۳.۶ علاوه بر **اتصال و قطع فوق‌سریع زیر یک ثانیه**، **مصرف فوق‌العاده پایین CPU و رم** و **۸۳ پرچم رسمی HiDPI**، شامل **تفکیک گرافیکی برنامه‌ها (Split Tunneling با حالت فقط برنامه‌های انتخابی)**، **اتصال خودکار به سریع‌ترین سرور هنگام اجرا**، **بازیابی خودکار تونل پس از Sleep و تغییر شبکه**، **آیکون پویا در System Tray**، **نوار پیشرفت زنده تست پینگ**، **بروزرسانی و پینگ خودکار اشتراک‌ها با نمایش پیام‌های نسخه/حجم** و **نقشه جغرافیایی دقیق WGS-84 (ایران ← مقصد)** است.

### امکانات کلیدی

- **رابط کاربری حرفه‌ای v3.1 با تم تاریک و روشن:** نوار عنوان یکپارچه با میانبر **`Ctrl+K`**، نقشه نقطه‌ای جهان با مسیر زنده تونل، گوی تعاملی اتصال با هاله تنفسی، نمودار منحنی نرم دانلود/آپلود، آیکون هوشمند برنامه‌های فعال، و نمای دوحالته سرورها (کارتی و جدولی شبیه v2rayN) با مرتب‌سازی خودکار بر اساس سریع‌ترین پینگ.
- **پشتیبانی از ۷ پروتکل مدرن + اشتراک‌گذاری با QR کد:** `VLESS` (همراه با REALITY، uTLS، Vision و TLS Fragment)، `VMess`، `Trojan`، `Shadowsocks`، `Hysteria2`، `TUIC` و `WireGuard` به‌اضافه درون‌ریزی مستقیم **Clash/Mihomo YAML**، **V2Ray/Xray JSON** و اشتراک‌های Base64.
- **تعویض یک‌کلیک سرور در حالت متصل و انتخاب خودکار سریع‌ترین سرور (`urltest`):** تغییر سرور بدون قطع دستی از صفحه اصلی، لیست سرورها یا منوی System Tray.
- **مسیریابی فوق‌هوشمند ایران، ۵ پک آماده قوانین و تستر مسیر:** دیتاست کامل روزانه **`Iran-sing-box-rules`** برای همه دامنه‌های `.ir` و غیر `.ir` ایرانی + `resolve` خودکار پیش از `geoip-ir` در حالت پروکسی محلی و اشتراک LAN + ۵ پک یک‌کلیک (اپلیکیشن‌ها و سرویس‌های ایرانی، مسدودساز تبلیغات، هوش مصنوعی، برنامه‌نویسی و فروشگاه‌های بازی) و تست آنی مسیر دامنه/آی‌پی/برنامه.
- **مرکز ابزارها (اشتراک LAN، عیب‌یابی سریع، گزارش زنده):** اشتراک اتصال با موبایل و کنسول روی وای‌فای همراه با QR کد و فایروال امن `LocalSubnet`، به‌علاوه ۵ تست سریع برای تشخیص مسمومیت DNS (`10.10.34.x`) و آی‌پی خروجی.
- **امنیت و پشتیبان‌گیری رمزنگاری‌شده (`.lsbackup`):** ذخیره‌سازی امن با Windows DPAPI، پشتیبان‌گیری و بازیابی با استاندارد **Argon2id + XChaCha20-Poly1305**، مسدودسازی نشت **IPv6** در حالت TUN، کیل‌سوئیچ امن فایروال ویندوز، کلید میانبر سراسری **`Ctrl+Alt+L`** و آپدیتر خودکار با بررسی SHA-256.

### مجوز

کد اصلی LoneShield تحت مجوز **MIT** منتشر شده است. جزئیات مجوز وابستگی‌های متن‌باز (`sing-box`، `CPUI`، `Vazirmatn` و `Iran-sing-box-rules`) در فایل [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) درج شده است.
