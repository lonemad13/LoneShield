// Typed wrappers around the Tauri command surface. Field names mirror the Rust structs (camelCase).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Protocol = "vless" | "vmess" | "trojan" | "shadowsocks";
export type RuleKind = "domain" | "domain_suffix" | "ip" | "cidr" | "process_name";
export type RouteAction = "DIRECT" | "PROXY";
export type RulePriority = "after_iran" | "before_iran";
export type DnsProxyType = "udp" | "tls";

export interface Transport {
  kind: string;
  path?: string | null;
  host?: string | null;
  serviceName?: string | null;
}
export interface Reality {
  publicKey: string;
  shortId?: string | null;
}
export interface Tls {
  enabled: boolean;
  serverName?: string | null;
  insecure: boolean;
  alpn: string[];
  fingerprint?: string | null;
  reality?: Reality | null;
}
export interface Profile {
  id: string;
  name: string;
  protocol: Protocol;
  server: string;
  port: number;
  uuid?: string | null;
  flow?: string | null;
  password?: string | null;
  method?: string | null;
  transport: Transport;
  tls: Tls;
  subscriptionId?: string | null;
  createdAt: number;
}
export interface CustomRule {
  id: string;
  kind: RuleKind;
  value: string;
  action: RouteAction;
  enabled: boolean;
}
export interface Settings {
  singboxPath: string;
  directDns: string;
  proxyDns: string;
  proxyDnsType: DnsProxyType;
  ipv6: boolean;
  rulePriority: RulePriority;
  geoipUrl: string;
  geositeUrl: string;
  autoUpdateDatasets: boolean;
  logLevel: string;
  mtu: number;
  killSwitch: boolean;
  autostart: boolean;
  language: "fa" | "en";
}
export interface Subscription {
  id: string;
  name: string;
  url: string;
  lastUpdated?: number | null;
  profileCount: number;
  lastError?: string | null;
}
export interface DatasetMeta {
  updatedAt: number;
  geoipSha256: string;
  geositeSha256: string;
  geoipBytes: number;
  geositeBytes: number;
  geoipUrl: string;
  geositeUrl: string;
}
export interface DatasetStatus {
  active: DatasetMeta | null;
  previous: DatasetMeta | null;
  inUse: "active" | "previous" | null;
}
export interface AppUsage {
  name: string;
  route: "DIRECT" | "PROXY" | "MIXED";
  up: number;
  down: number;
  direct: number;
  proxy: number;
}
export interface TunnelStatus {
  state: "disconnected" | "starting" | "connected" | "stopping" | "error";
  profileId?: string | null;
  profileName?: string | null;
  error?: string | null;
  connectedAt?: number | null;
  latencyMs?: number | null;
  latencyError?: string | null;
  uploadSpeed: number;
  downloadSpeed: number;
  totalUpload: number;
  totalDownload: number;
  directUpload: number;
  directDownload: number;
  proxyUpload: number;
  proxyDownload: number;
  activeConnections: number;
  apps: AppUsage[];
  killSwitchError?: string | null;
  datasetSource?: string | null;
}
export interface DayTraffic {
  day: string;
  directUp: number;
  directDown: number;
  proxyUp: number;
  proxyDown: number;
}
export interface UpdateInfo {
  current: string;
  latest: string;
  url: string;
  updateAvailable: boolean;
}
export interface Snapshot {
  traffic: DayTraffic[];
  killSwitchActive: boolean;
  autostart: boolean;
  appVersion: string;
  profiles: Profile[];
  subscriptions: Subscription[];
  rules: CustomRule[];
  settings: Settings;
  activeProfileId: string | null;
  elevated: boolean;
  singboxPath: string | null;
  dataset: DatasetStatus;
  tunnel: TunnelStatus;
}
export interface ImportSummary {
  added: number;
  errors: string[];
}
export interface LatencyResult {
  profileId: string;
  latencyMs: number | null;
  error: string | null;
}
export interface LogEntry {
  id: number;
  ts: number;
  kind: "connection" | "system" | "singbox";
  host: string;
  route: "DIRECT" | "PROXY" | "";
  protocol: string;
  status: "active" | "closed" | "info" | "error";
  durationMs: number | null;
  message: string;
}

export const api = {
  getSnapshot: () => invoke<Snapshot>("get_snapshot"),
  importProfiles: (text: string) => invoke<ImportSummary>("import_profiles", { text }),
  addSubscription: (name: string, url: string) => invoke<ImportSummary>("add_subscription", { name, url }),
  refreshSubscription: (id: string) => invoke<ImportSummary>("refresh_subscription", { id }),
  removeSubscription: (id: string) => invoke<void>("remove_subscription", { id }),
  updateProfile: (profile: Profile) => invoke<void>("update_profile", { profile }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  setActiveProfile: (id: string | null) => invoke<void>("set_active_profile", { id }),
  testProfile: (id: string) => invoke<number>("test_profile", { id }),
  testAllProfiles: () => invoke<LatencyResult[]>("test_all_profiles"),
  saveRules: (rules: CustomRule[]) => invoke<CustomRule[]>("save_rules", { rules }),
  exportRules: () => invoke<string>("export_rules"),
  importRules: (text: string) => invoke<number>("import_rules", { text }),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  updateDatasets: () => invoke<DatasetStatus>("update_datasets"),
  connect: () => invoke<TunnelStatus>("connect"),
  disconnect: () => invoke<TunnelStatus>("disconnect"),
  getPublicIp: () => invoke<string>("get_public_ip"),
  getLogs: (route?: string, kind?: string, limit = 500) =>
    invoke<LogEntry[]>("get_logs", { route: route ?? null, kind: kind ?? null, limit }),
  clearLogs: () => invoke<void>("clear_logs"),
  checkSingbox: () => invoke<string>("check_singbox"),
  unlockNetwork: () => invoke<void>("unlock_network"),
  selectBestProfile: () => invoke<LatencyResult>("select_best_profile"),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
};

export function onTunnelStatus(cb: (s: TunnelStatus) => void): Promise<UnlistenFn> {
  return listen<TunnelStatus>("tunnel-status", (e) => cb(e.payload));
}
export function onEvent(name: string, cb: () => void): Promise<UnlistenFn> {
  return listen(name, () => cb());
}

/** Turns a Tauri rejection (string) into readable text. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Unexpected error";
}

/** Listens for a plain-text event payload from the backend. */
export function onMessage(name: string, cb: (message: string) => void): Promise<UnlistenFn> {
  return listen<string>(name, (e) => cb(e.payload));
}
