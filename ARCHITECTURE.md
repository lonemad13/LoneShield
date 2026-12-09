# LoneShield – Architecture

## 1. Goal
A Windows desktop app (native Rust, interface drawn with CPUI on the CPU) that imports V2Ray-style
proxy configurations and runs **sing-box** as a system-wide TUN tunnel. Iranian destinations
(domains and IP ranges) go DIRECT; everything else goes through the selected proxy.

sing-box does the packet work (TUN, TCP/UDP, protocols). LoneShield never implements a proxy
protocol itself; it parses links, generates a sing-box config, runs and supervises the core,
and reads its state back through the sing-box Clash-compatible API.

## 2. Modules (`src/`)

| Module | Responsibility |
|---|---|
| `model.rs` | Canonical data types: `Profile`, `CustomRule`, `Settings`, `Persisted`. |
| `parse/` | Link parsers (vless, vmess, trojan, ss), V2Ray JSON importer, subscription fetch + base64 decode. Output is always `Profile`. |
| `store.rs` | Persistence of `Persisted` as a DPAPI-encrypted file (user scope) with atomic write and corrupt-file quarantine. |
| `routing.rs` | Custom rule validation, import/export, precedence setting. |
| `singbox/config.rs` | Pure function: `Profile + Settings + rules + dataset paths → sing-box JSON`. No I/O. Unit-tested. |
| `singbox/process.rs` | Spawns `sing-box run`, pipes stdout/stderr to the log service, kills on disconnect. |
| `dns` (inside config) | DNS server set and DNS rules generated in `config.rs`. |
| `datasets.rs` | Downloads MetaCubeX Iranian rule-sets to a staging dir, validates, promotes to `active`, keeps `previous` as fallback, records metadata. |
| `netwin.rs` | Windows integration: admin check, removal of routes that belong to the LoneShield adapter only, orphan-process recovery. |
| `tunnel.rs` | State machine: `Disconnected → Starting → Connected → Stopping`, owns the sing-box process and the Clash-API poller. |
| `monitor.rs` | Polls `/connections` every second: speeds, totals (direct / proxy), per-connection log entries. |
| `logs.rs` | Bounded ring buffer of log entries with filter by route; emits `log` events. |
| `commands.rs` | Operation surface used by the interface (thin layer over the modules above). |
| `ctx.rs`, `shim.rs` | Shared context and background jobs; `shim` routes backend events to the interface and wakes it. |
| `profiles.rs` | LoneShield Profiles: built-in presets, sync of the active profile on every save, apply + verify, export/import without credentials. |
| `intel.rs` | Intelligence: probe rounds, speed samples and session events per server (`intelligence.json`), scenario-weighted scores, recommendations, insights, hourly history. |
| `diagnostics.rs` | Network Diagnostics: read-only checks (PowerShell network facts, raw DNS, TCP/HTTPS probes, relay probes, rule conflicts, live route classification) and the redacted text report. |
| `doctor.rs` | Doctor: maps scan results and state to issues with impact, severity and repairs; history (`doctor.json`). |
| `features.rs` | Operations for profiles, server switching, analysis, scans and verified repairs. |
| `watch.rs` | One watchdog task: drops and unresponsive servers → Doctor history, notifications, opt-in auto-reconnect / auto-switch. |
| `health.rs` | Internet Reality Check: staged HTTPS probes (DNS, TCP, TLS, first byte, transfer) to Iranian and international sites, stability series, classification into a status with reasons; history (`health.json`). |
| `netid.rs` | Network identity: a local key per network (name, router MAC, adapter), kind guess, change notifications from Windows, opt-in ISP lookup. Known networks live in `Persisted.networks`. |
| `dnsintel.rs` | Smart DNS: resolver list, tests over UDP / DoT / DoH (speed, reliability, filtered answers, Iranian names, IPv6), consistency, best-resolver choice, leak test, Windows cache; results in `dnshealth.json`. |
| `bench.rs` | Real Connection Benchmark through a short-lived core per server: set-up, TLS, first byte, initial vs sustained download, upload, jitter, loss, stability series; history (`benchmarks.json`). |
| `compat.rs` | App compatibility: routes each test target with the simulator's evaluator, then tests TCP / TLS / UDP (STUN over SOCKS5 UDP) on exactly that path. |
| `timeline.rs` | Network timeline: bounded, batched event history from every module (`timeline.json`), filters, co-occurrence clusters, redacted export. |
| LAN sharing | `singbox_config::inbounds` adds a password-protected `lan-in` port; `system::allow_lan_port` opens it in the firewall for the local subnet while connected; `ui/sharing_page.rs` shows the address, a QR code and the devices using it. |
| `insight.rs` | Glue for the above: network watcher (auto profile per network), the 10-minute light health check, resolver tests, benchmarks and ISP lookup, each recorded on the timeline. |
| `hotkeys.rs`, `notify.rs` | Global shortcuts (`RegisterHotKey` on a message thread) and Windows toasts under the `LoneShield.Desktop` AppUserModelID. |
| `ui/` | CPUI interface: `mod.rs` (state, async operations, window and tray lifecycle), `pages.rs` (pages), `insight_pages.rs` (Internet health, Networks, Smart DNS, Benchmark, App compatibility, Live connections, Timeline), `sharing_page.rs` (LAN sharing), `tray.rs` (tray icon via `tray-icon`). |

Interface: CPUI immediate-mode UI. The app owns its state; slow work runs on a Tokio runtime and
reports back through a channel and a CPUI `Waker`. Pages: Dashboard, Servers (with subscriptions),
Rules, Connection logs, Settings. Every control calls a real backend operation.

## 3. Networking flow

```
App ──(TUN adapter "LoneShield" [legacy name], 172.19.0.1/30, fdfe:dcba:9876::1/126)
 │
 ├─ sing-box inbound tun-in (auto_route, strict_route, stack=mixed)
 │     │
 │     ├─ sniff (TLS SNI / HTTP Host / QUIC) → domain names for routing
 │     ├─ DNS queries (port 53) → hijack-dns → sing-box DNS module
 │     │       ├─ geosite-ir domain  → dns-direct (plain IP resolver, physical NIC)
 │     │       └─ everything else    → dns-proxy (DoT/DoH/UDP reached through proxy)
 │     │
 │     └─ route rules, first match wins:
 │           1. ip_is_private                 → direct
 │           2. rule_set geosite-ir (domains) → direct
 │           3. rule_set geoip-ir (v4+v6 IPs) → direct
 │           4. user rules (order configurable, see §6)
 │           5. final                         → proxy
 │
 ├─ direct outbound  : bound to the physical interface (auto_detect_interface)
 └─ proxy outbound   : vless/vmess/trojan/ss to the configured server
                       (server connection bound to physical NIC → not routed into TUN: no loop)
```

Loop prevention:
- sing-box's own sockets are bound to the physical interface (`route.auto_detect_interface`), so
  they never re-enter the TUN.
- The proxy server host is resolved through `dns-direct` (`dns.rules` entry), so the tunnel's own
  DNS cannot recurse through the tunnel.
- DNS servers are configured as IP literals. A hostname DNS server would need a bootstrap resolver
  and is rejected by validation.

DNS leak prevention: while connected, all port-53 traffic is hijacked into sing-box's DNS module,
so the OS resolver's queries do not leave on the physical NIC unrouted.

## 4. Data models

```rust
Profile {
  id: String (uuid), name: String,
  protocol: Vless | Vmess | Trojan | Shadowsocks,
  server: String, port: u16,
  uuid: Option<String>,        // vless / vmess
  flow: Option<String>,        // vless (xtls-rprx-vision)
  password: Option<String>,    // trojan / shadowsocks
  method: Option<String>,      // shadowsocks cipher, vmess security (default "auto")
  transport: { kind: tcp|ws|grpc|httpupgrade, path, host, service_name },
  tls: { enabled, server_name, insecure, alpn[], fingerprint,
         reality: Option<{ public_key, short_id }> },
  subscription_id: Option<String>,
  created_at: u64,
}
CustomRule { id, kind: domain|domain_suffix|ip|cidr, value, action: direct|proxy, enabled }
Subscription { id, name, url, last_updated: Option<u64>, profile_count, last_error }
Settings { singbox_path, direct_dns: IP, proxy_dns: IP, proxy_dns_type: udp|tls|https,
           ipv6: bool, custom_rules_priority: after_iran|before_iran,
           geoip_url, geosite_url, auto_update_datasets: bool, log_level, mtu }
Persisted { profiles, subscriptions, rules, settings, active_profile_id }
DatasetMeta { updated_at, sha256_geoip, sha256_geosite, source_urls, previous_available }
```

Credentials (`uuid`, `password`) live only in the encrypted store and in the generated sing-box
config (which is written under app data with a restrictive ACL). They are never written to logs.

## 5. sing-box configuration strategy
- Target: sing-box **1.12.x** schema (new DNS server format with `type`, `default_domain_resolver`,
  `sniff`/`hijack-dns` route actions). The version is verified with `sing-box check` before connect.
- Rule-sets are `type: local, format: binary` pointing at `datasets/active/*.srs`, so the running
  config never depends on network access to fetch rules.
- The config is regenerated from scratch on every connect; there is no in-place patching.
- The Clash API listens on `127.0.0.1:<random free port>` with a random per-session secret used by
  the monitor. The port and secret are not persisted.
- `cache_file` is enabled so DNS answers and the FakeIP/cache state survive restarts.

## 6. Rule precedence
Fixed: private IPs → Iranian domains → Iranian IPs. Configurable: user rules placed either after the
Iranian rules (default, `after_iran`) or before them (`before_iran`). Within user rules, the list
order is the evaluation order and is shown in the UI. The final outbound is always `proxy`.

## 7. Dataset management
- Default sources: MetaCubeX `meta-rules-dat` (`sing` branch) `geo/geoip/ir.srs` and
  `geo/geosite/category-ir.srs` (URLs are settings, so they can be changed).
- Flow: download to `datasets/staging/` → validate (non-empty, size bound, sing-box rule-set magic
  bytes, `sing-box rule-set` decode when the binary is present) → rename `active → previous` →
  rename `staging → active` → write metadata. Any failure leaves `active` untouched.
- Connect uses `active`, falling back to `previous` if `active` is missing or invalid.
- Auto-update runs at most once every 24 h while the app is open, and never disconnects a running
  tunnel; the new dataset is used at the next connect.

## 8. Windows integration
- **Administrator:** TUN needs admin. The app manifest requests `requireAdministrator`, so Windows
  prompts UAC at launch. `netwin` also reports elevation status in the UI.
- **Routes:** sing-box `auto_route` adds routes that point at the `LoneShield`-named adapter and removes
  them on clean exit. After an unclean exit LoneShield removes only routes whose interface is the
  `LoneShield`-named adapter, and only after confirming no sing-box process from this session is alive.
- **Recovery:** `session.json` records the sing-box PID and start time while connected. On startup,
  a leftover session causes the orphaned process to be killed and the adapter routes to be removed.
- **Not modified:** the physical adapters, default routes, the system DNS settings and the
  firewall are never changed by LoneShield.

## 9. Windows-specific limitations
- Wintun driver is required; sing-box ships `wintun.dll` next to the binary. The installer places it.
- TUN and route changes require admin; the app cannot run unelevated in TUN mode.
- Windows does not give a single cross-process "network changed" signal to a user app, so
  network switches (Wi-Fi ↔ Ethernet) are handled by sing-box's `auto_detect_interface`, not by
  LoneShield.
- IPv6 leak protection depends on the adapter having an IPv6 address; with `ipv6: false` the TUN
  is created IPv4-only and the DNS strategy is `ipv4_only`.
- No kill-switch in this build. A Windows kill-switch needs the global firewall outbound policy to
  change, which must be recorded and reversed exactly; it is not exposed in the UI until that is
  implemented and tested.

## 10. Build & distribution
- `installer/loneshield.nsi` (NSIS) produces the installer. The `sing-box.exe` and `wintun.dll`
  files are bundled as resources and copied to app data on first run.
- Dev runs need an elevated shell because of the admin manifest.

## 11. Status of this build
See `README.md` for what was verified on this machine and what remains open.
