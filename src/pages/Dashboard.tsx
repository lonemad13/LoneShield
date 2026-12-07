import { useEffect, useState } from "react";
import { api, errorText, type AppUsage } from "../api";
import type { PageProps } from "../types";
import { Badge, Button, Card, Notice, formatBytes, formatDate, formatRate } from "../components/ui";

const STATE_TONE = { disconnected: "slate", starting: "amber", connected: "green", stopping: "amber", error: "red" } as const;
const ROUTE_TONE = { DIRECT: "sky", PROXY: "green", MIXED: "violet" } as const;

export function Dashboard({ snap, reload, toast }: PageProps) {
  const t = snap.tunnel;
  const running = t.state === "connected" || t.state === "starting";
  const active = snap.profiles.find((p) => p.id === snap.activeProfileId);
  const [busy, setBusy] = useState(false);
  const [ip, setIp] = useState<string | null>(null);
  const [ipError, setIpError] = useState<string | null>(null);
  const canConnect = !!active && snap.elevated && !!snap.singboxPath && !!snap.dataset.inUse;

  // The public IP is fetched through the tunnel, so it shows the proxy's address while connected.
  useEffect(() => {
    if (t.state !== "connected") {
      setIp(null);
      return;
    }
    let cancelled = false;
    const fetchIp = async () => {
      try {
        const v = await api.getPublicIp();
        if (!cancelled) {
          setIp(v);
          setIpError(null);
        }
      } catch (e) {
        if (!cancelled) setIpError(errorText(e));
      }
    };
    void fetchIp();
    const timer = setInterval(() => void fetchIp(), 60000);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [t.state, t.connectedAt]);

  async function toggle() {
    setBusy(true);
    try {
      if (running) {
        await api.disconnect();
        toast("Disconnected; network routes restored");
      } else {
        await api.connect();
        toast("Connected");
      }
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
      await reload();
    }
  }

  async function chooseProfile(id: string) {
    try {
      await api.setActiveProfile(id || null);
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  const reasons: string[] = [];
  if (!snap.elevated) reasons.push("Run RouteX as administrator (accept the UAC prompt).");
  if (!snap.singboxPath) reasons.push("sing-box.exe was not found. Set its path in Settings.");
  if (!snap.dataset.inUse) reasons.push("No Iranian rule-set yet. Use 'Update now' in Routing Rules.");
  if (!active) reasons.push("Choose a proxy configuration below.");

  const totalUp = t.totalUpload;
  const totalDown = t.totalDownload;

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6">
      {t.error && <Notice tone="error">{t.error}</Notice>}
      {!running && reasons.length > 0 && (
        <Notice tone="info">
          <ul className="list-disc pl-5">{reasons.map((r) => <li key={r}>{r}</li>)}</ul>
        </Notice>
      )}

      {/* Hero: state, selector, connect */}
      <section className="relative overflow-hidden rounded-3xl border border-white/5 bg-gradient-to-br from-slate-900 via-slate-900 to-emerald-950/40 p-8 shadow-2xl shadow-black/30">
        <div className="pointer-events-none absolute -right-24 -top-24 h-72 w-72 rounded-full bg-emerald-500/10 blur-3xl" />
        <div className="relative grid grid-cols-1 items-center gap-8 lg:grid-cols-[1fr_auto]">
          <div className="flex flex-col gap-5">
            <div className="flex items-center gap-3">
              <Badge tone={STATE_TONE[t.state]}>
                <span className={`inline-block h-1.5 w-1.5 rounded-full ${running ? "animate-pulse bg-current" : "bg-current opacity-60"}`} />
                {t.state}
              </Badge>
              {t.datasetSource && <Badge tone="slate">rules: {t.datasetSource}</Badge>}
            </div>

            <div>
              <div className="text-[11px] font-semibold uppercase tracking-widest text-slate-500">Proxy configuration</div>
              <select
                value={snap.activeProfileId ?? ""}
                disabled={running || busy}
                onChange={(e) => void chooseProfile(e.target.value)}
                className="mt-2 w-full max-w-md truncate rounded-xl border border-white/10 bg-slate-950/80 px-4 py-2.5 text-base font-semibold text-slate-100 focus:border-emerald-400/70 focus:outline-none disabled:opacity-60"
              >
                <option value="">— none selected —</option>
                {snap.profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} · {p.protocol} · {p.server}
                  </option>
                ))}
              </select>
              {running && <p className="mt-2 text-xs text-slate-500">Disconnect to change the configuration.</p>}
            </div>

            <div className="grid grid-cols-2 gap-x-10 gap-y-3 text-sm md:grid-cols-4">
              <Meta label="Latency" value={t.latencyMs != null ? `${t.latencyMs} ms` : t.latencyError ?? "—"} />
              <Meta label="Public IP" value={ip ?? (t.state === "connected" ? "checking…" : "—")} mono />
              <Meta label="Connected since" value={formatDate(t.connectedAt)} />
              <Meta label="Connections" value={String(t.activeConnections)} />
            </div>
            {ipError && <div className="text-xs text-rose-300">{ipError}</div>}
          </div>

          <div className="flex flex-col items-center gap-3">
            <button
              onClick={toggle}
              disabled={busy || t.state === "stopping" || (!running && !canConnect)}
              className={`group relative h-36 w-36 rounded-full text-base font-bold tracking-wide shadow-2xl transition-transform active:scale-95 disabled:cursor-not-allowed disabled:opacity-40 ${
                running
                  ? "bg-gradient-to-br from-rose-500 to-rose-700 text-white shadow-rose-900/40"
                  : "bg-gradient-to-br from-emerald-400 to-emerald-600 text-slate-950 shadow-emerald-900/40"
              }`}
            >
              <span className={`absolute inset-0 rounded-full ring-4 ${running ? "ring-rose-400/30 animate-pulse" : "ring-emerald-300/20"}`} />
              {busy ? "…" : running ? "Disconnect" : "Connect"}
            </button>
            <Button variant="ghost" onClick={async () => { try { setIp(await api.getPublicIp()); setIpError(null); } catch (e) { setIpError(errorText(e)); } }}>
              Refresh IP
            </Button>
          </div>
        </div>
      </section>

      {/* Live rates + totals */}
      <div className="grid grid-cols-1 gap-6 md:grid-cols-3">
        <Rate label="Upload" value={formatRate(t.uploadSpeed)} total={formatBytes(totalUp)} tone="text-emerald-300" />
        <Rate label="Download" value={formatRate(t.downloadSpeed)} total={formatBytes(totalDown)} tone="text-sky-300" />
        <Card title="Routing split">
          <Split direct={t.directUpload + t.directDownload} proxied={t.proxyUpload + t.proxyDownload} />
        </Card>
      </div>

      <div className="grid grid-cols-1 gap-6 md:grid-cols-2">
        <Card title="Direct (bypassed) traffic">
          <Traffic up={t.directUpload} down={t.directDownload} tone="sky" />
        </Card>
        <Card title="Proxied traffic">
          <Traffic up={t.proxyUpload} down={t.proxyDownload} tone="emerald" />
        </Card>
      </div>

      {/* Per-application usage */}
      <Card title={`Applications (${t.apps.length})`}>
        {!running ? (
          <p className="text-sm text-slate-500">Connect to see which applications use the tunnel and whether they go direct or through the proxy.</p>
        ) : t.apps.length === 0 ? (
          <p className="text-sm text-slate-500">No application traffic yet.</p>
        ) : (
          <AppTable apps={t.apps} />
        )}
      </Card>
    </div>
  );
}

function AppTable({ apps }: { apps: AppUsage[] }) {
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-sm">
        <thead className="text-left text-[11px] font-semibold uppercase tracking-widest text-slate-500">
          <tr>
            <th className="pb-3">Application</th>
            <th className="pb-3">Route</th>
            <th className="pb-3">Open (direct / proxy)</th>
            <th className="pb-3 text-right">Upload</th>
            <th className="pb-3 text-right">Download</th>
          </tr>
        </thead>
        <tbody>
          {apps.map((a) => (
            <tr key={a.name} className="border-t border-white/5">
              <td className="max-w-[16rem] truncate py-3 font-medium text-slate-100" title={a.name}>{a.name}</td>
              <td>
                <Badge tone={ROUTE_TONE[a.route as keyof typeof ROUTE_TONE] ?? "slate"}>{a.route}</Badge>
              </td>
              <td className="tabular-nums text-slate-400">
                {a.direct} / {a.proxy}
              </td>
              <td className="text-right tabular-nums text-slate-300">{formatBytes(a.up)}</td>
              <td className="text-right tabular-nums text-slate-300">{formatBytes(a.down)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Meta({ label, value, mono }: { label: string; value: string; mono?: boolean }) {
  return (
    <div>
      <div className="text-[11px] font-semibold uppercase tracking-widest text-slate-500">{label}</div>
      <div className={`mt-1 break-words text-slate-200 ${mono ? "break-all font-mono text-xs" : "text-sm"}`}>{value}</div>
    </div>
  );
}

function Rate({ label, value, total, tone }: { label: string; value: string; total: string; tone: string }) {
  return (
    <Card>
      <div className="text-[11px] font-semibold uppercase tracking-widest text-slate-500">{label}</div>
      <div className={`mt-2 text-3xl font-bold tabular-nums ${tone}`}>{value}</div>
      <div className="mt-2 text-xs text-slate-500">Session total: {total}</div>
    </Card>
  );
}

function Split({ direct, proxied }: { direct: number; proxied: number }) {
  const total = direct + proxied;
  const pct = total > 0 ? Math.round((direct / total) * 100) : 0;
  return (
    <div className="flex flex-col gap-4">
      <div className="h-3 w-full overflow-hidden rounded-full bg-white/5">
        <div className="h-full bg-sky-400" style={{ width: `${pct}%` }} />
      </div>
      <div className="flex justify-between text-sm">
        <span className="text-sky-300">Direct {pct}%</span>
        <span className="text-emerald-300">Proxy {total > 0 ? 100 - pct : 0}%</span>
      </div>
    </div>
  );
}

function Traffic({ up, down, tone }: { up: number; down: number; tone: "sky" | "emerald" }) {
  const color = tone === "sky" ? "text-sky-300" : "text-emerald-300";
  return (
    <div className="grid grid-cols-2 gap-4">
      <div>
        <div className="text-xs text-slate-500">Upload</div>
        <div className={`text-xl font-semibold tabular-nums ${color}`}>{formatBytes(up)}</div>
      </div>
      <div>
        <div className="text-xs text-slate-500">Download</div>
        <div className={`text-xl font-semibold tabular-nums ${color}`}>{formatBytes(down)}</div>
      </div>
    </div>
  );
}
