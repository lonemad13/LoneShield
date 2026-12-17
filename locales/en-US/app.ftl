# LoneShield English (en-US) Fluent localization

app-name = LoneShield
app-tagline = SMART PROXY MANAGER

# Navigation
nav-main = Main
nav-tools = Tools
nav-connect = Connect
nav-dashboard = Dashboard
nav-servers = Servers
nav-add-connection = Add connection
nav-rules = Rules
nav-logs = Logs
nav-settings = Settings
nav-quit = Quit
nav-quit-confirm-title = Quit LoneShield?
nav-quit-confirm-desc = Active tunnel connections will be disconnected before exiting.
nav-quit-confirm-btn = Quit LoneShield
lang-switch-tooltip = Switch language (English / فارسی)

# Connection states & actions
state-disconnected = Disconnected
state-starting = Connecting…
state-connected = Connected
state-reconnecting = Failover reconnecting…
state-stopping = Disconnecting…
state-error = Connection error

action-connect = Connect
action-disconnect = Disconnect
action-cancel = Cancel
action-retry = Try again
action-reconnect = Reconnect
action-save = Save
action-discard = Discard
action-delete = Delete
action-edit = Edit
action-copy = Copy
action-copied = Copied
action-close = Close
action-back = Back
action-add = Add
action-refresh = Refresh
action-update-now = Update now
action-test = Test
action-use = Use
action-clear = Clear
action-import = Import
action-export = Export

# Tunnel & routing modes
mode-vpn = VPN
mode-gaming = Gaming
mode-proxy = Proxy
mode-vpn-desc = System-wide TUN tunnel. Iranian sites go direct; all other traffic uses your proxy.
mode-gaming-desc = System-wide TUN tunnel with chosen games bypassed before sniffing or DNS capture.
mode-proxy-desc = Local SOCKS5/HTTP proxy on 127.0.0.1 without modifying TUN routes.

routing-smart = Smart (Iran Direct)
routing-global = Global (All via Proxy)
routing-direct = Direct Only
routing-smart-desc = Private IPs and Iranian domains/IPs go directly; everything else goes through the server.
routing-global-desc = All public traffic goes through the selected proxy server.
routing-direct-desc = All traffic connects directly without using a proxy server.

# Startup checklist / Connect steps
step-prepare = Prepare & validate config
step-start-core = Launch sing-box core
step-wait-api = Establish tunnel & API
step-ready = Apply protection & verify
prereq-title = Before you connect
prereq-no-server = Add at least one proxy server or subscription.
prereq-no-datasets = Download the Iranian routing datasets for Smart mode.
prereq-no-singbox = sing-box.exe was not found in the application directory.
prereq-no-admin = VPN/Gaming mode requires administrator rights (or switch to Proxy mode).
prereq-download-datasets = Download datasets

# Dashboard
dash-title = Dashboard
dash-subtitle = Connection overview, live telemetry, and smart routing controls.
dash-simple-title = Connection
dash-simple-subtitle = Select a server and connect with automatic Iranian split routing.
dash-select-server = Choose a server
dash-no-servers = No servers added yet. Add a subscription or proxy link to get started.
dash-add-first-server = Add server or subscription
dash-proxy-endpoint = Local Proxy Address
dash-system-proxy-on = Windows System Proxy active
dash-kill-switch-on = Kill Switch active
dash-stat-latency = Latency
dash-stat-ip = Public IP
dash-stat-upload = Upload speed
dash-stat-download = Download speed
dash-checking = Checking…
dash-no-answer = No answer
dash-routing-split = Routing split
dash-direct-label = Direct
dash-proxy-label = Proxy
dash-failover-title = Automatic failover
dash-failover-desc = Automatically probe and switch to the fastest reachable server if the current server stops answering.
dash-sub-usage-title = Subscription usage
dash-sub-active = Active
dash-sub-low = Running low
dash-sub-expired = Expired
dash-sub-unlimited = Unlimited
dash-apps-title = Active applications
dash-apps-empty = Application traffic appears here while connected.
dash-apps-sites = Sites ({ $count })
dash-always-direct = Always Direct
dash-always-proxy = Always Proxy
dash-reset-rule = Reset
dash-history-title = Last 7 days traffic
dash-games-title = Bypassed games (Gaming mode)
dash-games-desc = Traffic and DNS for these executables bypass LoneShield directly.
dash-games-add = Add game
dash-games-placeholder = e.g. valorant.exe
dash-games-running = Running applications
dash-games-empty = No games added yet.

# Servers & Add Connection
servers-title = Servers & Subscriptions
servers-subtitle = Manage imported servers, subscriptions, latency probes, and speed tests.
servers-search-placeholder = Search servers by name, address, or protocol…
servers-update-all = Update all
servers-test-all = Test all
servers-use-fastest = Use fastest
servers-col-name = Server
servers-col-protocol = Protocol
servers-col-address = Address
servers-col-latency = Latency
servers-col-speed = Speed
servers-col-actions = Actions
servers-empty = No servers yet. Click "Add connection" to import links, Clash YAML, V2Ray JSON, or a subscription URL.
servers-active-tag = Active
servers-speed-test = Speed test
servers-delete-title = Delete server?
servers-delete-desc = This server will be permanently removed from LoneShield.
servers-edit-title = Edit server
servers-field-name = Display name
servers-field-host = Server address
servers-field-port = Port

subs-section-title = Subscriptions
subs-empty = No subscriptions added yet.
subs-col-name = Name
subs-col-count = Servers
subs-col-status = Status
subs-col-actions = Actions
subs-rename-placeholder = Subscription name
subs-remove-title = Remove subscription?
subs-remove-desc = Removing a subscription also deletes its imported servers.

add-title = Add connection
add-subtitle = Paste a subscription URL, proxy links (VLESS, VMess, Trojan, SS, Hysteria2, TUIC, WireGuard), Clash YAML, or V2Ray JSON.
add-input-label = Subscription URL or server configuration
add-input-placeholder = https://provider.example/sub  or  vless://...  hy2://...  tuic://...  wg://...
add-detected-sub = Detected HTTP(S) subscription URL
add-detected-nodes = Detected { $count } valid server(s)
add-sub-name-label = Subscription name (optional)
add-sub-name-placeholder = Auto-detect from provider or Subscription #
add-sub-auto-update = Refresh this subscription automatically
add-submit-sub = Add subscription
add-submit-links = Import servers
add-success-title = Added successfully
add-go-dashboard = Go to Dashboard
add-go-servers = View Servers

# Rules
rules-title = Routing Rules
rules-subtitle = Control how Iranian, international, and custom traffic is routed.
rules-mode-card = Routing mode
rules-order-card = Evaluation order
rules-priority-label = Custom rules placement
rules-priority-after = After Iranian rules (recommended)
rules-priority-before = Before Iranian rules (override .ir / GeoSite)
rules-custom-card = Custom rules ({ $count })
rules-add-placeholder = Domain, IP, CIDR, or app.exe
rules-scope-placeholder = Optional app scope (e.g. chrome.exe)
rules-kind-domain = Domain
rules-kind-suffix = Domain suffix
rules-kind-ip = IP
rules-kind-cidr = CIDR
rules-kind-process = Program
rules-action-direct = Direct
rules-action-proxy = Proxy
rules-action-block = Block
rules-empty = No custom rules defined.
rules-datasets-card = Iranian routing datasets (MetaCubeX)
rules-datasets-ready = Ready
rules-datasets-missing = Not downloaded
rules-datasets-desc = Binary GeoIP and GeoSite rule-sets keep Iranian sites and banks direct.
rules-import-title = Import rules JSON
rules-import-placeholder = Paste exported LoneShield rules JSON…

# Logs
logs-title = Connection & System Logs
logs-subtitle = Inspect live routed connections, core messages, and application events.
logs-filter-connections = Connections
logs-filter-system = System
logs-filter-core = Core
logs-filter-all = All
logs-route-any = Any route
logs-route-direct = Direct
logs-route-proxy = Proxy
logs-col-time = Time
logs-col-route = Route
logs-col-target = Target / Message
logs-col-process = App
logs-col-duration = Duration
logs-open = open
logs-empty = No log entries match the current filter.

# Settings
settings-title = Settings
settings-subtitle = Configure appearance, language, core engine, DNS, protection, and updates.
settings-unsaved = You have unsaved changes.
settings-section-interface = Interface & Language
settings-interface-mode = Interface mode
settings-interface-simple = Simple (Default)
settings-interface-advanced = Advanced (All tools)
settings-language = Language
settings-tunnel-mode = Connection mode
settings-routing-mode = Routing mode

settings-section-protection = Protection & Startup
settings-kill-switch = Kill switch (block non-TUN traffic while connected)
settings-unlock-network = Emergency unlock network
settings-system-proxy = Set Windows System Proxy automatically in Proxy mode
settings-autostart = Start with Windows (minimized to tray)
settings-minimize-tray = Keep running in system tray when window closes
settings-auto-failover = Automatic server failover
settings-failover-threshold = Failed checks before failover
settings-tls-fragment = Default TLS fragmentation (anti-DPI for plain TLS nodes)

settings-section-dns = Smart DNS
settings-direct-dns = Direct DNS (Iranian domains: IP or "auto")
settings-proxy-dns = Proxy DNS (international domains)
settings-proxy-dns-proto = Proxy DNS protocol
settings-dns-private = Strict private DNS (never query ISP DNS for foreign domains — prevents poisoning)

settings-section-core = sing-box Core & Network
settings-singbox-path = Custom sing-box.exe path (optional)
settings-check-core = Verify core
settings-proxy-port = Local Proxy mode port
settings-mtu = TUN MTU (1280–9000)
settings-log-level = Core log level

settings-section-datasets = Datasets & Subscriptions
settings-geoip-url = GeoIP IR URL (HTTPS)
settings-geosite-url = GeoSite IR URL (HTTPS)
settings-auto-datasets = Update Iranian datasets daily
settings-sub-interval = Subscription refresh cadence
interval-30m = 30 minutes
interval-1h = 1 hour
interval-3h = 3 hours
interval-6h = 6 hours
interval-12h = 12 hours
interval-24h = 24 hours
interval-off = Off

settings-section-updates = Updates & About
settings-version-label = LoneShield version { $version }
settings-auto-update = Check & install updates automatically at startup
settings-check-updates = Check for updates
settings-update-available = Version { $version } is available!
settings-up-to-date = You are running the latest version.
settings-elevation-ok = Running with Administrator privileges (TUN available).
settings-elevation-warn = Running without Administrator privileges (Proxy mode only).

# Splash & Tray
splash-checking = Checking for updates…
splash-update-title = LoneShield { $version } is available
splash-install-now = Update now
splash-skip = Continue
splash-downloading = Downloading and verifying update…
tray-open = Open LoneShield
tray-connect = Connect
tray-disconnect = Disconnect
tray-quit = Quit LoneShield
