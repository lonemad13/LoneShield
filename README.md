<div align="center">

<img src="assets/loneshield-social-preview.jpg" alt="LoneShield" width="520" />

<h1>LoneShield</h1>

<p>
  <strong>Fast, lightweight, native Windows proxy manager built on sing-box with smart Iran routing.</strong><br/>
  مدیر هوشمند، سریع و سبک پروکسی برای ویندوز با مسیریابی خودکار ایران و رابط دوزبانه فارسی/انگلیسی
</p>

<p>
  <a href="https://github.com/lonemad13/LoneShield/releases/latest">
    <img src="https://img.shields.io/github/v/release/lonemad13/LoneShield?style=for-the-badge&color=7c3aed&label=Download" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0ea5e9?style=for-the-badge&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Built%20with-Rust%20%2B%20sing--box-f97316?style=for-the-badge&logo=rust" alt="Rust + sing-box" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-22c55e?style=for-the-badge" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/lonemad13/LoneShield/releases/latest">Download Installer</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#فارسی">راهنمای فارسی</a>
</p>

</div>

---

## Screenshots

| Home — English (Dark) | خانه — فارسی (RTL) |
| :---: | :---: |
| ![LoneShield Dashboard EN](docs/screenshots/dashboard-en.png) | ![LoneShield Dashboard FA](docs/screenshots/dashboard-fa.png) |
| **Servers & Subscriptions** | **Smart Routing & Rule Packs** |
| ![LoneShield Servers](docs/screenshots/servers-en.png) | ![LoneShield Rules](docs/screenshots/rules-en.png) |

<details>
<summary><strong>More screenshots (Light theme, Server List, LAN Sharing, Diagnostics, Settings)</strong></summary>
<br/>

| Home — Light Theme | Servers — Compact List (FA) |
| :---: | :---: |
| ![LoneShield Light EN](docs/screenshots/dashboard-light-en.png) | ![LoneShield Server List FA](docs/screenshots/servers-list-fa.png) |
| **LAN Sharing & Mobile QR** | **Quick Diagnostics & DNS Check** |
| ![LoneShield LAN Sharing](docs/screenshots/sharing-en.png) | ![LoneShield Diagnostics FA](docs/screenshots/diagnostics-fa.png) |
| **Settings & Encrypted Backup** | |
| ![LoneShield Settings FA](docs/screenshots/settings-fa.png) | |

</details>

---

## Overview

**LoneShield** is a native Windows desktop proxy client written in Rust (no Electron or WebView) powered by `sing-box`. It connects in under a second, uses minimal RAM and CPU, and routes Iranian sites and apps directly while sending international traffic through your selected proxy.

### Download & Install

1. Download the latest **`LoneShield_1.0.0_x64-setup.exe`** from [GitHub Releases](https://github.com/lonemad13/LoneShield/releases/latest).
2. Run the installer (`sing-box` is bundled automatically — no separate files needed).
3. Paste your subscription link or server links with **`Ctrl+V`**, pick a server, and click **Connect**.

> Every release includes a `.sha256` checksum file for verification.

### Features

- **3 Connection Modes:**
  - **VPN (TUN):** System-wide encrypted tunnel for all Windows apps.
  - **Gaming:** System-wide tunnel that bypasses selected games directly for lowest ping.
  - **Local Proxy:** Local SOCKS5/HTTP proxy with optional Windows System Proxy auto-configuration.
- **Smart Iran Routing & Split Tunneling:**
  - Automatically routes `.ir` domains, Iran-hosted `.com`/`.net` sites, and Iranian desktop apps directly using daily updated rule-sets.
  - **5 One-Click Rule Packs:** Iranian Apps (Direct), Ad & Tracker Blocker, AI Services, Developer Platforms, and Gaming Stores.
  - **Per-App Split Tunneling:** Choose to tunnel all apps (with exceptions) or **only selected apps**.
- **Broad Protocol & Import Support:**
  - `VLESS` (REALITY, Vision, uTLS, TLS Fragment), `VMess`, `Trojan`, `Shadowsocks`, `Hysteria2`, `TUIC`, and `WireGuard`.
  - Import from subscription URLs, `Ctrl+V` clipboard paste, Base64 lists, Clash/Mihomo YAML, and V2Ray/Xray JSON, or share any server via QR code.
- **Accurate Ping, Speed Test & Failover:**
  - Dual **Real Delay** (HTTP 204 through proxy) and **TCPing** modes, built-in download/upload speed test, native `urltest` Auto-Fastest mode, and automatic server failover.
- **Built-in Network Tools:**
  - **LAN Sharing:** Share your connection with phones, tablets, or consoles on the same Wi-Fi with a scannable QR code.
  - **Quick Diagnostics:** Check Iranian connectivity, international access, DNS poisoning, exit IP, and tunnel health in one click.
  - **Live Logs & Active Apps:** Inspect per-app connections and set Always Direct / Always Proxy rules instantly.
- **Security & Reliability:**
  - Kernel-level **WFP Kill Switch**, IPv6 leak protection, Windows DPAPI encrypted local storage, and password-protected `.lsbackup` backups (`Argon2id + XChaCha20-Poly1305`).
  - Auto-reconnects after Windows Sleep/Wake or Wi-Fi/Ethernet switches, and runs quietly in the System Tray.

### Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` | Open Quick Command Palette (switch servers or run actions) |
| `Ctrl+V` | Import server links or subscription URL from clipboard |
| `Ctrl+Alt+L` | Global toggle Connect / Disconnect |

### Build from Source

Requires Windows 10/11 x64, Rust `1.89+` (MSVC), Visual Studio C++ Build Tools, and NSIS (optional, for installer packaging).

```powershell
cargo test --release --locked
cargo build --release --locked
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin
makensis /DVERSION=1.0.0 /DVI_VERSION=1.0.0 installer\loneshield.nsi
```

---

<div dir="rtl" id="فارسی">

## فارسی

**LoneShield** یک اپلیکیشن بومی، سبک و سریع مدیریت پروکسی برای ویندوز است که با **Rust** و بر پایه هسته **sing-box** ساخته شده است. بدون نیاز به WebView یا مرورگر داخلی اجرا می‌شود، زیر یک ثانیه متصل می‌شود و سایت‌ها و برنامه‌های ایرانی را به‌صورت هوشمند و مستقیم عبور می‌دهد.

### دانلود و نصب

1. فایل نصاب **`LoneShield_1.0.0_x64-setup.exe`** را از صفحه [Releases](https://github.com/lonemad13/LoneShield/releases/latest) دانلود و نصب کنید.
2. هسته `sing-box` همراه نصاب نصب می‌شود و نیازی به تنظیم اضافه ندارید.
3. لینک اشتراک (Subscription) یا کانفیگ‌های خود را با **`Ctrl+V`** داخل برنامه پیست کنید و دکمه **اتصال** را بزنید.

### امکانات کاربردی

- **۳ حالت اتصال:** حالت **VPN (TUN)** برای کل سیستم، حالت **گیمینگ** (عبور مستقیم بازی‌ها برای کمترین پینگ) و حالت **پروکسی محلی** (SOCKS5/HTTP).
- **مسیریابی هوشمند ایران و تفکیک برنامه‌ها (Split Tunneling):**
  - عبور مستقیم سایت‌های `.ir`، سایت‌های ایرانی با دامنه غیر `.ir` و اپلیکیشن‌های ایرانی با آپدیت روزانه دیتاست.
  - **۵ پک آماده یک‌کلیک:** اپلیکیشن‌های ایرانی (مستقیم)، مسدودساز تبلیغات، سرویس‌های هوش مصنوعی، ابزارهای برنامه‌نویسی و فروشگاه‌های بازی.
  - امکان انتخاب اینکه همه برنامه‌ها از تونل رد شوند یا **فقط برنامه‌های انتخاب‌شده**.
- **پشتیبانی از پروتکل‌های رایج و مدیریت اشتراک:**
  - پشتیبانی از `VLESS` (REALITY / Vision / TLS Fragment)، `VMess`، `Trojan`، `Shadowsocks`، `Hysteria2`، `TUIC` و `WireGuard`.
  - درون‌ریزی مستقیم لینک اشتراک، Clash YAML، V2Ray JSON و Base64، آپدیت و پینگ خودکار هنگام اجرا، نمایش وضعیت حجم و پیام‌های نسخه اشتراک، و اشتراک‌گذاری سرور با QR کد.
- **تست پینگ دقیق، تست سرعت و تعویض خودکار سرور:**
  - تست پینگ واقعی (Real Delay) و TCPing، تست سرعت دانلود/آپلود، انتخاب خودکار سریع‌ترین سرور (`urltest`) و تعویض خودکار سرور هنگام قطعی.
- **ابزارهای شبکه داخلی:**
  - **اشتراک شبکه محلی (LAN):** به اشتراک گذاشتن اینترنت تونل با گوشی، تبلت و کنسول روی همان وای‌فای همراه با QR کد.
  - **عیب‌یابی سریع:** بررسی یک‌کلیک اینترنت داخلی، بین‌المللی، مسمومیت DNS و نمایش آی‌پی خروجی.
  - **برنامه‌های فعال و گزارش زنده:** مشاهده ترافیک هر برنامه و تعیین مسیر مستقیم یا پروکسی با یک کلیک.
- **امنیت و پایداری:**
  - کیل‌سوئیچ سطح کرنل ویندوز (WFP)، جلوگیری از نشت IPv6، ذخیره‌سازی امن با Windows DPAPI، پشتیبان‌گیری رمزنگاری‌شده (`.lsbackup`) و اتصال مجدد خودکار پس از Sleep یا تغییر شبکه.

### کلیدهای میانبر

| کلید میانبر | عملکرد |
| :--- | :--- |
| `Ctrl+K` | باز کردن منوی سریع (تعویض فوری سرور یا اجرای دستورات) |
| `Ctrl+V` | افزودن سریع لینک سرور یا اشتراک از کلیپ‌بورد |
| `Ctrl+Alt+L` | اتصال یا قطع سریع تونل از هر جای ویندوز |

### مجوز

LoneShield تحت مجوز **MIT** منتشر شده است. اطلاعات مجوز کتابخانه‌ها و ابزارهای متن‌باز مورد استفاده در فایل [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) درج شده است.

</div>
