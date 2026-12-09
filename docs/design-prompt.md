# Design prompt for LoneShield (paste into Claude Design)

---

Design a new visual identity and full screen set for **LoneShield**, a Windows desktop app. Produce high-fidelity designs for every screen and state listed below, plus a small design system (tokens and components) so the result can be built exactly.

## 1. What LoneShield is

LoneShield is a smart proxy manager for Windows, mainly for users in Iran. It runs a system-wide tunnel (based on the sing-box core) and splits traffic automatically:

- **Iranian destinations** (Iranian websites, services and IP ranges) go **direct** over the user's normal internet.
- **Everything else** goes **through the proxy server** the user selected.

Users import proxy configurations (VLESS, VMess, Trojan, Shadowsocks share links, V2Ray JSON, or subscription URLs), pick one, and press Connect. Power users fine-tune routing per program and per website.

Audience: technical-minded everyday users and gamers. They want a calm, trustworthy, fast tool, not a flashy one. The most important thing is that the connection state and "what goes where" are instantly clear.

## 2. Hard constraints (the design must respect these)

The interface is drawn with **CPUI** (cpui.io), a native Rust UI framework rendered on the CPU. It is not a web page. Design only what CPUI can build:

- **Window:** a normal Windows desktop window with the system title bar. Default size **1120 × 740**, minimum **920 × 620**. Layout: **fixed left sidebar (~232 px) + scrolling content area**.
- **Theme:** dark by default (a light variant is a bonus). Colours must be expressed as **named roles**, not hues: background / foreground, surface, muted / muted foreground, border / strong border, accent (+ hover, pressed, accent foreground), secondary, danger (+ hover, pressed), success, warning, focus ring, shadow, scrim, tooltip, selection. Give exact hex values for each role.
- **Type:** the system UI font (Segoe UI on Windows) and one monospace font for addresses, logs and code. Sizes: body 14, small 12, heading 18, title 24. Weights can vary.
- **Metrics:** one base spacing unit (multiples of it), three radii (small: rows, checkboxes, tags; medium: buttons, inputs, menus; large: cards, dialogs, toasts), control heights 24 / 32 / 40, table row height 28, a 3 px focus ring, motion about 0.12 s.
- **Available components (use only these):** text, heading, title, rich text, button (primary, outline, ghost, danger, link; small/large; with icon; loading), checkbox, radio, switch, toggle, segmented control, select, combobox, text input, multi-line text input, number input, slider, tabs, sidebar item and sidebar label, card, table (columns, rows with cells that can hold widgets), list (virtualised rows), badge (neutral, primary, success, warning, danger), alert, progress bar, spinner, empty state, tooltip, popover, dropdown menu, context menu, dialog, alert dialog (confirm/cancel), toast (bottom-right stack, success/danger, optional action), separator, image, icon, simple canvas drawing (bars, lines, rounded rectangles) for charts.
- **Icons:** a Lucide-like line icon set (home, server, shield-check, list, settings, power, globe, timer, upload, download, plus, trash, refresh, copy, zap, play, close, chevron, folder-open, link, monitor, navigation, etc.).
- **Language:** English UI, left-to-right. Server names may contain Persian text and flag emoji; layouts must tolerate long and mixed-script names (truncate with tooltip).
- **No gradients-heavy, glassmorphism or web-only effects.** Flat surfaces, subtle borders, soft shadows, rounded corners. Everything must stay readable at 100% and 125% Windows scaling.

## 3. Brand

- Name: **LoneShield**. Existing logo: a white "R" with an orange curved road/arrow on a dark rounded tile. Keep the logo; design around it (orange can be a secondary brand accent; the current UI accent is emerald green `#10B981` — propose the best accent pairing).
- Tone: calm, precise, "network engineer's tool made friendly". Status colours must be unambiguous: **Direct** and **Proxy** need two clearly different, colour-blind-safe treatments (not two greens). Connected = success, connecting = warning, error = danger.

## 4. Screens to design (all with real-looking sample data)

Use sample data: servers like "Germany 1 · vless · de1.example.com:443", public IP `203.0.113.24`, programs `chrome.exe`, `telegram.exe`, `steam.exe`, sites like `youtube.com`, `digikala.com`, `aparat.com`.

### 4.1 Start-up screen (splash)
Full window, centred. Logo (96 px), "LoneShield", version. Four states:
1. **Checking for updates** — spinner + "Checking for updates…".
2. **No update** — brief "You have the latest version", then the app opens.
3. **Update available** — card: "LoneShield 0.4.0 is available", one line of explanation (downloads, installs over this version, restarts; servers and settings are kept), buttons **Later** (ghost) and **Update now** (primary).
4. **Downloading / installing** — progress bar with "9.2 MB of 24.5 MB", then "Installing… LoneShield restarts in a moment".

### 4.2 Sidebar (on every page)
Logo + "LoneShield" at the top. Grouped navigation: *Overview* (Dashboard, Servers), *Routing* (Rules, Connection logs), *App* (Settings). At the bottom: a compact status card (state badge: Connected / Connecting / Disconnected / Error; active server name; current mode: VPN / Gaming / Proxy) and the app version.

### 4.3 Dashboard
Header: title + one-line description. Then:
- **Alerts area** (only when needed): connection error (danger), "Before you connect" checklist (warning) — not administrator, sing-box missing, no rule-set yet, no server chosen.
- **Connection card** (the hero of the app):
  - **Mode selector** (segmented: VPN, Gaming, Proxy) with a one-line explanation of the selected mode. Locked while connected.
  - **Server picker** (select) and the big **Connect / Disconnect** button (primary vs. danger, loading state). Hint "Disconnect to change the server or the mode" while connected.
  - **Gaming mode panel:** "Games that bypass LoneShield" — removable chips (`valorant.exe`, `cs2.exe` …) + "Add game" button.
  - **Proxy mode panel:** "SOCKS5 and HTTP proxy at 127.0.0.1:10808" with a Copy button and a state hint.
- **Live stats:** four stat cards — Latency, Public IP, Upload speed, Download speed.
- **Routing split:** a bar showing direct vs. proxied share, with byte totals and percentages.
- **Applications:** table of programs using the tunnel — name, route badge (Direct / Proxy / Mixed), open connections (direct / proxy), upload, download, **Sites** expander (count), and rule actions (Always direct / Always proxy, or the current rule + Reset).
  - **Expanded sites panel** for one program (e.g. Chrome): table of sites — site (mono), route badge, open connections, download, and per-site actions **Direct / Proxy / Reset** that apply to *this site inside this program only*. Explain that in one line.
- **Last 7 days:** small bar chart, direct vs. proxied per day, with day labels and a legend.
- **Not connected** empty state for the Applications card.

### 4.4 Servers
- Header with actions: **Import**, **Test all**, **Use fastest** (primary).
- Servers table: name (with "Active" badge, truncation), protocol, address (mono), relay delay ("182 ms", "failed" with tooltip, "—"), row actions **Use**, **Test**, and a **More** menu (Edit, Delete).
- Empty state ("No servers yet").
- **Subscriptions** card: name + URL inputs + Add; table with name, server count, last updated, status badge (OK / Error with tooltip), Refresh / Remove. Note "Refreshed every 6 hours".
- **Import dialog:** explanation, large multi-line input for links/JSON, error list, Import button.
- **Edit server dialog:** name, server, port, UUID or password, transport (TCP / WebSocket / gRPC / HTTP upgrade / HTTP/2), path or service name, TLS switch, SNI, Cancel / Save.
- **Delete confirmation** alert dialog.
- **Add game dialog** (opened from the dashboard): list of running programs with Add buttons and Refresh, manual name input, "Choose file…".

### 4.5 Rules
- **Evaluation order** card: numbered list (private addresses → Iranian domains → Iranian IP ranges → your rules → everything else via proxy) and a select "Your rules run after / before the Iranian rules".
- **Custom rules** card: add row (type select: domain suffix, domain, IP, CIDR, program .exe; value input; Direct/Proxy select; Add), rules table (type, value — with "in chrome.exe" when a rule is scoped to a program —, route badge, on/off switch, Remove), footer with "Unsaved changes" badge, Discard, **Save rules**, plus "Copy as JSON" and "Import" actions.
- **Iranian rule-set** card: in use / last updated / fallback, **Update now**, warning when missing.
- Import rules dialog.

### 4.6 Connection logs
- Filters: segmented *Connections / App events / Core output / All* and, for connections, *Any route / Direct / Proxy*. Count summary ("3 entries · 1 open"). Clear button.
- Log table with a header row: Time (mono), Route badge, Destination (mono, truncated), Protocol (TCP/443), Duration ("12.4 s", "1m 35s", "open"), Status badge (Active / Closed / Error / Info).
- Empty states per filter.

### 4.7 Settings
Cards, each with a heading and short explanations:
- **Protection:** Kill switch switch + status alert (on and waiting / active / could not be enabled + reason), Unlock network button (when the network is blocked), Start with Windows switch.
- **DNS:** direct resolver, proxy resolver, transport select (DNS over TLS / UDP), IPv6 switch.
- **sing-box core:** path input + Check, version line, log level select, TUN MTU number input.
- **Proxy mode:** port number input + resulting address.
- **Rule-set sources:** two URL inputs, "Update daily" switch.
- **Updates:** current version, Check for updates, update-available alert with **Update now** and Release notes, "Install updates automatically" switch, administrator status line.
- A sticky or end-of-page **Save settings / Discard** bar when there are unsaved changes.

### 4.8 System tray menu (Windows context menu)
Show LoneShield · Connect/Disconnect · Mode ▸ (VPN / Gaming / Proxy, checked) · Switch server ▸ (list, checked, disabled while connected) · separator · Quit LoneShield. Tooltip text "LoneShield: connected".

### 4.9 Feedback
Toasts (success and error, with optional action), tooltips, focus states, disabled states, loading states on buttons, hover/pressed states for table rows and buttons.

### 4.10 Installer artwork (optional)
NSIS installer: a **164 × 314** welcome/finish sidebar bitmap and a **150 × 57** header bitmap in the new style.

## 5. Deliverables

1. **Design tokens:** every colour role (dark, and light if provided) with hex; spacing unit; the three radii; control heights; shadow; focus ring; type scale and weights.
2. **Component sheet:** each component above in all its states (default, hover, pressed, focus, disabled, loading; badge tones; alert tones; table with selection).
3. **Screens:** every screen and state in section 4 at 1120 × 740, plus Dashboard and Settings shown as full-length scrolling pages.
4. **Specs:** paddings, gaps and alignment notes per screen so it can be rebuilt in CPUI with rows, columns, cards, grids and tables.
5. A short rationale: how the design makes the connection state and the Direct-vs-Proxy split obvious at a glance.
