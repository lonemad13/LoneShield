# SmartRoute (RouteX)

[English](#english) · [فارسی](#فارسی)

---

## English

**SmartRoute** is a Windows desktop proxy manager built on [sing-box](https://github.com/SagerNet/sing-box).
You import V2Ray-style configurations (VLESS, VMess, Trojan, Shadowsocks), and SmartRoute runs a system-wide TUN tunnel that sends **Iranian destinations directly** and **everything else through your selected proxy**.

> This project was vibe-coded with [Claude](https://claude.ai) (Claude Code). Review the code before relying on it for anything important.

### Features

- Import share links (`vless://`, `vmess://`, `trojan://`, `ss://`), V2Ray/Xray JSON, and base64 subscription bodies.
- Subscription manager: add, refresh (keeps old configs if a refresh fails) and remove subscriptions.
- Add, edit, rename, delete, test (TCP latency) and select the active configuration.
- Smart routing with a fixed evaluation order: private IPs → Iranian domains → Iranian IP ranges (IPv4 + IPv6) → your rules → PROXY.
- Custom rules: domain, domain suffix, IP, CIDR; each DIRECT or PROXY; import and export as JSON; configurable priority relative to the Iranian rules.
- DNS: Iranian domains use a direct resolver, other domains use a proxy-side resolver; IPv4/IPv6 switch; DNS cache survives reconnects.
- Dashboard: connection state, active proxy, latency, public IP check, live upload/download speed, total / direct / proxied traffic.
- Connection logs with filtering by route (DIRECT / PROXY). Credentials are redacted from logs.
- Iranian rule-set updater from [MetaCubeX/meta-rules-dat](https://github.com/MetaCubeX/meta-rules-dat): validates the download (sing-box binary rule-set header), keeps the previous set as a fallback, optional daily auto-update.
- Stored proxy credentials are encrypted with Windows DPAPI (current user only).
- Crash recovery: on startup, an orphaned sing-box process and leftover TUN routes from an unclean exit are cleaned up. Routes are removed on disconnect and when the app exits.

### Requirements

- Windows 10 or 11, x64.
- **Administrator rights.** TUN mode needs them; the app asks for elevation at launch.
- WebView2 runtime (installed by the installer if missing).

### Install

Download the latest `SmartRoute_<version>_x64-setup.exe` (or `.msi`) from the [Releases](https://github.com/Sajjadcnr/RouteX/releases) page. The installer includes the sing-box core.

### How routing works

```
TUN adapter "SmartRoute"  →  sing-box
  sniff domain → hijack DNS
  private IP            → direct
  Iranian domain (geosite-ir)   → direct
  Iranian IP (geoip-ir)         → direct
  your rules (order configurable)
  everything else       → proxy
```

sing-box's own sockets are bound to the physical interface, so the tunnel does not loop into itself. The proxy server's hostname is resolved directly so the tunnel endpoint is not resolved through the tunnel.

Full design: [ARCHITECTURE.md](ARCHITECTURE.md).

### Known limitations (0.1.0)

- No kill-switch yet. It needs global firewall changes that must be reversed exactly; it is not exposed in the UI.
- Per-profile latency is a TCP connect test. While connected, only the active profile is measured, through sing-box.
- Proxy resolvers must be IP addresses; DoH is not offered in this version.
- The app does not change system DNS or physical adapters.

### Build from source

Requirements: Node.js 20+, Rust stable (MSVC toolchain), Visual Studio Build Tools with the C++ workload.

```powershell
# 1. Put sing-box in src-tauri/resources/bin (same script CI uses)
pwsh ./scripts/fetch-singbox.ps1
# 2. Frontend + backend
npm ci
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
# 3. Installers (src-tauri/target/release/bundle)
npm run tauri build
```

Development: `npm run tauri dev` from an elevated terminal.

### CI and releases

- `.github/workflows/ci.yml` runs on every push to `main` and on pull requests: version check, typecheck, Rust tests, installer build, and uploads the installers as workflow artifacts.
- `.github/workflows/release.yml` runs when you push a tag `vX.Y.Z`. It refuses to build if the tag does not match the version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, then publishes the installers to a GitHub Release.

To release: bump the version in those three files, commit, then `git tag vX.Y.Z && git push origin vX.Y.Z`.

### Licence and disclaimer

sing-box is licensed under GPL-3.0; its licence file is included in the installer. The Iranian rule-sets come from MetaCubeX/meta-rules-dat. You are responsible for complying with the laws that apply to you when you use a proxy or tunnel.

---

## فارسی

**SmartRoute** یک مدیر پروکسی برای ویندوز است که روی [sing-box](https://github.com/SagerNet/sing-box) ساخته شده است.
کانفیگ‌های V2Ray (VLESS، VMess، Trojan، Shadowsocks) را وارد می‌کنید و SmartRoute یک تونل TUN در سطح سیستم راه می‌اندازد که **مقصدهای ایرانی را مستقیم** و **بقیه را از طریق پروکسی انتخابی** می‌فرستد.

> این پروژه با [Claude](https://claude.ai) (Claude Code) و به روش «وایب کدینگ» ساخته شده است. پیش از استفاده در کارهای مهم، کد را بررسی کنید.

### امکانات

- وارد کردن لینک‌های اشتراک (`vless://`، `vmess://`، `trojan://`، `ss://`)، JSON به سبک V2Ray/Xray و بدنه‌های اشتراک با کدگذاری base64.
- مدیریت اشتراک‌ها: افزودن، به‌روزرسانی (اگر به‌روزرسانی خطا بدهد کانفیگ‌های قبلی حفظ می‌شوند) و حذف.
- افزودن، ویرایش، تغییر نام، حذف، تست (تأخیر TCP) و انتخاب کانفیگ فعال.
- مسیریابی هوشمند با ترتیب ثابت: آی‌پی‌های خصوصی ← دامنه‌های ایرانی ← بازه‌های آی‌پی ایرانی (IPv4 و IPv6) ← قوانین شما ← PROXY.
- قوانین سفارشی: دامنه، پسوند دامنه، آی‌پی و CIDR؛ هرکدام DIRECT یا PROXY؛ وارد کردن و خروجی گرفتن به صورت JSON؛ و امکان تعیین اولویت نسبت به قوانین ایرانی.
- DNS: دامنه‌های ایرانی با resolver مستقیم و بقیه با resolver از طریق پروکسی حل می‌شوند؛ امکان تغییر IPv4/IPv6؛ کش DNS بعد از اتصال مجدد حفظ می‌شود.
- داشبورد: وضعیت اتصال، پروکسی فعال، تأخیر، بررسی آی‌پی عمومی، سرعت آپلود و دانلود زنده، و ترافیک کل / مستقیم / پروکسی‌شده.
- لاگ اتصال با فیلتر بر اساس مسیر (DIRECT / PROXY). اطلاعات محرمانه در لاگ پنهان می‌شوند.
- به‌روزرسانی مجموعه قوانین ایرانی از [MetaCubeX/meta-rules-dat](https://github.com/MetaCubeX/meta-rules-dat): فایل دانلودشده اعتبارسنجی می‌شود، نسخه قبلی به عنوان پشتیبان نگه داشته می‌شود و به‌روزرسانی روزانه خودکار (اختیاری) دارد.
- اطلاعات ورود پروکسی‌ها با DPAPI ویندوز و فقط برای کاربر جاری رمزنگاری می‌شوند.
- بازیابی بعد از کرش: هنگام اجرا، پروسه sing-box باقیمانده و مسیرهای TUN مانده از خروج ناقص پاک می‌شوند. مسیرها هنگام قطع اتصال و خروج از برنامه برگردانده می‌شوند.

### پیش‌نیازها

- ویندوز ۱۰ یا ۱۱ با معماری x64.
- **دسترسی Administrator.** حالت TUN به آن نیاز دارد و برنامه هنگام اجرا درخواست UAC می‌دهد.
- WebView2 (اگر نصب نباشد، نصب‌کننده آن را نصب می‌کند).

### نصب

آخرین فایل `SmartRoute_<version>_x64-setup.exe` (یا `.msi`) را از صفحه [Releases](https://github.com/Sajjadcnr/RouteX/releases) دانلود کنید. هسته sing-box داخل نصب‌کننده است.

### نحوه مسیریابی

```
آداپتور TUN با نام "SmartRoute"  →  sing-box
  تشخیص دامنه ← هدایت DNS
  آی‌پی خصوصی                  → direct
  دامنه ایرانی (geosite-ir)      → direct
  آی‌پی ایرانی (geoip-ir)        → direct
  قوانین شما (ترتیب قابل تنظیم)
  بقیه                         → proxy
```

سوکت‌های خود sing-box به اینترفیس فیزیکی متصل می‌شوند، پس تونل خودش را دوباره وارد تونل نمی‌کند. نام سرور پروکسی هم مستقیم حل می‌شود تا برای پیدا کردن خود سرور از تونل استفاده نشود.

طراحی کامل: [ARCHITECTURE.md](ARCHITECTURE.md) (انگلیسی).

### محدودیت‌های شناخته‌شده (نسخه 0.1.0)

- کلید قطع خودکار (kill-switch) هنوز نیست. این قابلیت به تغییر فایروال سراسری نیاز دارد که باید دقیقاً برگردانده شود؛ در رابط کاربری نمایش داده نشده است.
- تأخیر هر کانفیگ با تست TCP اندازه‌گیری می‌شود. وقتی متصل هستید فقط کانفیگ فعال، از طریق sing-box، اندازه‌گیری می‌شود.
- resolverهای پروکسی باید آی‌پی باشند؛ DoH در این نسخه وجود ندارد.
- برنامه DNS سیستم یا آداپتورهای فیزیکی را تغییر نمی‌دهد.

### ساخت از سورس

نیازمندی‌ها: Node.js نسخه ۲۰ به بالا، Rust نسخه stable (toolchain مربوط به MSVC)، و Visual Studio Build Tools با بخش C++.

```powershell
# ۱. قرار دادن sing-box در src-tauri/resources/bin (همان اسکریپتی که CI استفاده می‌کند)
pwsh ./scripts/fetch-singbox.ps1
# ۲. فرانت‌اند و بک‌اند
npm ci
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
# ۳. نصب‌کننده‌ها (در src-tauri/target/release/bundle)
npm run tauri build
```

برای توسعه: `npm run tauri dev` را از ترمینال با دسترسی Administrator اجرا کنید.

### CI و ریلیز

- فایل `.github/workflows/ci.yml` در هر push روی `main` و هر pull request اجرا می‌شود: بررسی نسخه، typecheck، تست‌های Rust، ساخت نصب‌کننده و آپلود آن به عنوان artifact.
- فایل `.github/workflows/release.yml` وقتی تگ `vX.Y.Z` push شود اجرا می‌شود. اگر تگ با نسخه‌های `package.json`، `src-tauri/tauri.conf.json` و `src-tauri/Cargo.toml` یکی نباشد، ساخت متوقف می‌شود؛ در غیر این صورت نصب‌کننده‌ها در یک Release در GitHub منتشر می‌شوند.

برای انتشار: نسخه را در هر سه فایل بالا عوض کنید، commit کنید، سپس `git tag vX.Y.Z && git push origin vX.Y.Z` را اجرا کنید.

### لایسنس و سلب مسئولیت

sing-box تحت لایسنس GPL-3.0 است و فایل لایسنس آن داخل نصب‌کننده قرار دارد. قوانین ایرانی از MetaCubeX/meta-rules-dat گرفته شده‌اند. استفاده از پروکسی یا تونل بر عهده شماست و باید با قوانین حاکم بر شما مطابقت داشته باشد.
