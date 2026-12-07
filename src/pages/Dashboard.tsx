import { useState } from "react";
import { api, errorText } from "../api";
import type { PageProps } from "../types";
import { Badge, Button, Card, Notice, formatBytes, formatDate, formatRate } from "../components/ui";

const STATE_TONE = { disconnected: "slate", starting: "amber", connected: "green", stopping: "amber", error: "red" } as const;

export function Dashboard({ snap, reload, toast }: PageProps) {
  const t = snap.tunnel;
  const active = snap.profiles.find((p) => p.id === snap.activeProfileId);
  const [busy, setBusy] = useState(false);
  const [ip, setIp] = useState<string | null>(null);
  const [ipError, setIpError] = useState<string | null>(null);
  const running = t.state === "connected" || t.state === "starting";
  const canConnect = !!active && snap.elevated && !!snap.singboxPath && !!snap.dataset.inUse;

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

  async function checkIp() {
    setIpError(null);
    try {
      setIp(await api.getPublicIp());
    } catch (e) {
      setIpError(errorText(e));
    }
  }

  const reasons: string[] = [];
  if (!snap.elevated) reasons.push("Run SmartRoute as administrator (accept the UAC prompt).");
  if (!snap.singboxPath) reasons.push("sing-box.exe was not found. Set its path in Settings.");
  if (!snap.dataset.inUse) reasons.push("No Iranian rule-set yet. Run 'Update datasets' in Routing Rules.");
  if (!active) reasons.push("Select an active proxy configuration in Proxy Configurations.");

  return (
    <div className="flex flex-col gap-6">
      {t.error && <Notice tone="error">{t.error}</Notice>}
      {!running && reasons.length > 0 && (
        <Notice tone="info">
          <ul className="list-disc pl-5">{reasons.map((r) => <li key={r}>{r}</li>)}</ul>
        </Notice>
      )}

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        <Card title="Connection" className="xl:col-span-2">
          <div className="flex flex-wrap items-center justify-between gap-6">
            <div className="flex flex-col gap-3">
              <Badge tone={STATE_TONE[t.state]}>{t.state}</Badge>
              <div>
                <div className="text-xs uppercase tracking-wide text-slate-500">Active proxy</div>
                <div className="text-xl font-semibold">{t.profileName ?? active?.name ?? "None selected"}</div>
              </div>
              <div className="grid grid-cols-2 gap-x-8 gap-y-2 text-sm">
                <div><span className="text-slate-500">Latency: </span>{t.latencyMs != null ? `${t.latencyMs} ms` : t.latencyError ?? "—"}</div>
                <div><span className="text-slate-500">Connected since: </span>{formatDate(t.connectedAt)}</div>
                <div><span className="text-slate-500">Public IP: </span>{ip ?? "—"}</div>
                <div><span className="text-slate-500">Rule-set: </span>{t.datasetSource ?? snap.dataset.inUse ?? "none"}</div>
              </div>
              {ipError && <div className="text-xs text-rose-300">{ipError}</div>}
            </div>
            <div className="flex flex-col items-end gap-3">
              <button
                onClick={toggle}
                disabled={busy || t.state === "stopping" || (!running && !canConnect)}
                className={`h-28 w-28 rounded-full text-base font-semibold shadow-lg transition disabled:cursor-not-allowed disabled:opacity-40 ${
                  running ? "bg-rose-600 text-white hover:bg-rose-500" : "bg-emerald-500 text-slate-950 hover:bg-emerald-400"
                }`}
              >
                {busy ? "…" : running ? "Disconnect" : "Connect"}
              </button>
              <Button variant="ghost" onClick={checkIp}>Check public IP</Button>
            </div>
          </div>
        </Card>

        <Card title="Live speed">
          <div className="flex flex-col gap-4">
            <Stat label="Upload" value={formatRate(t.uploadSpeed)} />
            <Stat label="Download" value={formatRate(t.downloadSpeed)} />
            <Stat label="Open connections" value={String(t.activeConnections)} />
          </div>
        </Card>
      </div>

      <Card title="Traffic">
        <div className="grid grid-cols-1 gap-6 md:grid-cols-3">
          <Traffic label="Total" up={t.totalUpload} down={t.totalDownload} />
          <Traffic label="Direct (bypassed)" up={t.directUpload} down={t.directDownload} />
          <Traffic label="Proxied" up={t.proxyUpload} down={t.proxyDownload} />
        </div>
      </Card>
    </div>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <div className="text-xs uppercase tracking-wide text-slate-500">{label}</div>
      <div className="text-2xl font-semibold tabular-nums">{value}</div>
    </div>
  );
}

function Traffic({ label, up, down }: { label: string; up: number; down: number }) {
  return (
    <div className="rounded-lg border border-slate-800 p-4">
      <div className="text-sm font-medium text-slate-300">{label}</div>
      <div className="mt-2 flex justify-between text-sm tabular-nums">
        <span className="text-slate-500">↑ {formatBytes(up)}</span>
        <span className="text-slate-500">↓ {formatBytes(down)}</span>
      </div>
    </div>
  );
}
