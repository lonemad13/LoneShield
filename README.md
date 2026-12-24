<div align="center">

<img src="assets/loneshield-social-preview.jpg" alt="LoneShield" width="520" />

<h1>LoneShield</h1>

<p>
  <strong>Fast, lightweight, native Windows, Linux &amp; Android proxy manager built on sing-box with smart Iran routing.</strong><br/>
  مدیر هوشمند، سریع و سبک پروکسی برای ویندوز، لینوکس و اندروید با مسیریابی خودکار ایران و رابط دوزبانه فارسی/انگلیسی
</p>

<p>
  <a href="https://github.com/lonemad13/LoneShield/releases/latest">
    <img src="https://img.shields.io/github/v/release/lonemad13/LoneShield?style=for-the-badge&color=7c3aed&label=Download" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0ea5e9?style=for-the-badge&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Linux-x86__64%20(.deb%20%7C%20AppImage)-10b981?style=for-the-badge&logo=linux" alt="Linux x64" />
  <img src="https://img.shields.io/badge/Android-7.0%2B%20APK-3ddc84?style=for-the-badge&logo=android" alt="Android APK" />
  <img src="https://img.shields.io/badge/Built%20with-Rust%20%2B%20Kotlin%20%2B%20sing--box-f97316?style=for-the-badge" alt="Rust + Kotlin + sing-box" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-22c55e?style=for-the-badge" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/lonemad13/LoneShield/releases/latest">Download</a> ·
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

**LoneShield** is a native proxy client for **Windows**, **Linux**, and **Android** powered by `sing-box 1.14.8`. It connects in under a second, uses minimal RAM and battery, and routes Iranian sites and apps directly while sending international traffic through your selected proxy.

### Download & Install

All installers bundle `sing-box` automatically and include a `.sha256` checksum on [GitHub Releases](https://github.com/lonemad13/LoneShield/releases/latest).

#### Windows 10 / 11 (x64)
1. Download **`LoneShield_1.0.0_x64-setup.exe`** and run the installer.
2. Paste your subscription link or server links with **`Ctrl+V`**, pick a server, and click **Connect**.

#### Linux (x86_64)
- **Ubuntu / Debian / Pop!_OS / Mint (Recommended — zero-root TUN ready):**
  ```bash
  sudo apt install ./LoneShield_1.0.0_amd64.deb
  ```
  > The `.deb` installer automatically grants `CAP_NET_ADMIN` to `/usr/lib/loneshield/bin/sing-box`, so **VPN (TUN)** and **Gaming** modes run seamlessly without launching the UI as root.
- **Any Linux Distro (Portable AppImage):**
  ```bash
  chmod +x LoneShield_1.0.0_x86_64.AppImage
  ./LoneShield_1.0.0_x86_64.AppImage
  ```
- **Arch / Fedora / openSUSE (Portable Tarball with installer):**
  ```bash
  tar -xzf LoneShield_1.0.0_linux-x86_64.tar.gz
  cd LoneShield-1.0.0-linux-x86_64 && ./install.sh
  ```

#### Android (7.0+)
- **Recommended (most modern phones):** Download **`LoneShield_1.0.0_android-arm64-v8a.apk`**
- **Universal (arm64 + armv7):** Download **`LoneShield_1.0.0_android-universal.apk`**
- Built with an isolated `:vpn` service process, `sing-box` `with_low_memory` core (`GOGC=20`, `GOMEMLIMIT=16MiB`, `20 MiB` OOM cap, zero `clash_api`), screen-off pause/wake, fail-closed in-app **Kill Switch**, V2Box-style grouped Configs UI, native kernel Per-App Split Tunneling (with automatic Iranian banking & messenger bypass), Camera QR scanner, Quick Settings Tile, and `.lsbackup` compatibility with Windows & Linux!

### Features

- **3 Connection Modes:**
  - **VPN (TUN):** System-wide encrypted tunnel for all apps (`Wintun` on Windows, native kernel `tun` on Linux).
  - **Gaming:** System-wide tunnel that bypasses selected games directly for lowest ping.
  - **Local Proxy:** Local SOCKS5/HTTP proxy with optional automatic System Proxy configuration (Windows WinINET, Linux GNOME/Cinnamon/MATE & KDE Plasma).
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
  - Kernel-level Kill Switch (**Windows WFP** / **Linux nftables**), IPv6 leak protection, encrypted local storage (**Windows DPAPI** / **Linux XChaCha20-Poly1305**), and password-protected `.lsbackup` backups (`Argon2id + XChaCha20-Poly1305`).
  - Auto-reconnects after Sleep/Wake or Wi-Fi/Ethernet switches, and runs quietly in the System Tray.

### Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` | Open Quick Command Palette (switch servers or run actions) |
| `Ctrl+V` | Import server links or subscription URL from clipboard |
| `Ctrl+Alt+L` | Global toggle Connect / Disconnect |

### Build from Source

<details>
<summary>Windows &amp; Linux build commands</summary>

**Windows (Rust 1.89+ MSVC + optional NSIS):**
```powershell
cargo test --release --locked
cargo build --release --locked
pwsh ./scripts/fetch-singbox.ps1 -Dest dist/bin
makensis /DVERSION=1.0.0 /DVI_VERSION=1.0.0 installer\loneshield.nsi
```

**Linux (Rust 1.89+ + X11/Wayland/Fontconfig dev headers):**
```bash
sudo apt install pkg-config libfontconfig1-dev libx11-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev
cargo test --release --locked
cargo build --release --locked
bash scripts/fetch-singbox.sh 1.14.8 dist/bin
bash scripts/build-linux-packages.sh 1.0.0 target/release/loneshield dist/bin/sing-box dist
```

</details>

---

<div dir="rtl" id="فارسی">

## فارسی

**LoneShield** یک اپلیکیشن بومی، سبک و سریع مدیریت پروکسی برای **ویندوز، لینوکس و اندروید** بر پایه هسته **sing-box** است. زیر یک ثانیه متصل می‌شود، کمترین رم و باتری را مصرف می‌کند و سایت‌ها و برنامه‌های ایرانی را به‌صورت هوشمند و مستقیم عبور می‌دهد.

### دانلود و نصب

همه نسخه‌ها شامل هسته `sing-box` و فایل صحت‌سنجی `.sha256` در صفحه [Releases](https://github.com/lonemad13/LoneShield/releases/latest) هستند:

**ویندوز ۱۰ و ۱۱ (۶۴ بیتی):**
1. فایل **`LoneShield_1.0.0_x64-setup.exe`** را دانلود و نصب کنید.
2. لینک اشتراک یا سرورهای خود را با **`Ctrl+V`** داخل برنامه پیست کنید و **اتصال** را بزنید.

**لینوکس (۶۴ بیتی):**
- **اوبونتو / دبیان / مینت / Pop!_OS (پیشنهادی):**
  ```bash
  sudo apt install ./LoneShield_1.0.0_amd64.deb
  ```
  > نصاب `.deb` دسترسی `CAP_NET_ADMIN` را خودکار روی `sing-box` تنظیم می‌کند تا حالت **VPN (TUN)** و **گیمینگ** بدون نیاز به اجرای گرافیکی با `root` کار کنند.
- **سایر توزیع‌ها (AppImage قابل‌حمل):**
  ```bash
  chmod +x LoneShield_1.0.0_x86_64.AppImage && ./LoneShield_1.0.0_x86_64.AppImage
  ```
- **آرچ / فدورا / openSUSE (بسته tar.gz همراه اسکریپت نصب):**
  ```bash
  tar -xzf LoneShield_1.0.0_linux-x86_64.tar.gz && cd LoneShield-1.0.0-linux-x86_64 && ./install.sh
  ```

**اندروید (نسخه ۷ به بالا):**
- **پیشنهادی (اغلب گوشی‌های جدید):** فایل **`LoneShield_1.0.0_android-arm64-v8a.apk`**
- **همگانی (همه پردازنده‌ها):** فایل **`LoneShield_1.0.0_android-universal.apk`**
- مجهز به پردازش مجزای `:vpn` با تنظیمات رم فوق‌العاده کم (`GOGC=20` و `GOMEMLIMIT=16MiB`)، **کیل‌سوئیچ واقعی درون‌برنامه‌ای**، صفحه سرورهای گروه‌بندی‌شده مشابه V2Box، توقف خودکار در خاموشی صفحه برای حفظ باتری، اسکنر QR دوربین، کاشی تنظیمات سریع، تفکیک اپلیکیشن‌های گوشی و همراه بانک‌های ایرانی، و سازگاری کامل بکاپ `.lsbackup` با ویندوز و لینوکس!

### امکانات کاربردی

- **۳ حالت اتصال:** حالت **VPN (TUN)** برای کل سیستم، حالت **گیمینگ** (عبور مستقیم بازی‌ها برای کمترین پینگ) و حالت **پروکسی محلی** (SOCKS5/HTTP با تنظیم خودکار پروکسی سیستم در ویندوز، GNOME و KDE).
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
  - کیل‌سوئیچ سطح کرنل (**WFP** در ویندوز / **nftables** در لینوکس)، جلوگیری از نشت IPv6، ذخیره‌سازی رمزنگاری‌شده، پشتیبان‌گیری رمزنگاری‌شده (`.lsbackup`) و اتصال مجدد خودکار پس از Sleep یا تغییر شبکه.

### کلیدهای میانبر

| کلید میانبر | عملکرد |
| :--- | :--- |
| `Ctrl+K` | باز کردن منوی سریع (تعویض فوری سرور یا اجرای دستورات) |
| `Ctrl+V` | افزودن سریع لینک سرور یا اشتراک از کلیپ‌بورد |
| `Ctrl+Alt+L` | اتصال یا قطع سریع تونل از هر جای سیستم |

### مجوز

LoneShield تحت مجوز **MIT** منتشر شده است. اطلاعات مجوز کتابخانه‌ها و ابزارهای متن‌باز مورد استفاده در فایل [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) درج شده است.

</div>
