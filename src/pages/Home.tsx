import { useEffect, useState } from "react";
import { api, errorText, type AppUsage, type DayTraffic } from "../api";
import type { PageProps } from "../types";
import { formatBytes, formatRate } from "../components/ui";

const ROUTE_STYLE: Record<string, string> = {
  DIRECT: "bg-sky-400/10 text-sky-300 ring-sky-400/25",
  PROXY: "bg-emerald-400/10 text-emerald-300 ring-emerald-400/25",
  MIXED: "bg-violet-400/10 text-violet-300 ring-violet-400/25",
};

export function Home({ snap, reload, toast, t }: PageProps) {
  const tun = snap.tunnel;
  const running = tun.state === "connected" || tun.state === "starting";
  const active = snap.profiles.find((p) => p.id === snap.activeProfileId);
  const [busy, setBusy] = useState(false);
  const [ip, setIp] = useState<string | null>(null);

  // Public IP is requested through the tunnel, so it shows the proxy's address while connected.
  useEffect(() => {
    if (tun.state !== "connected") {
      setIp(null);
      return;
    }
    let cancelled = false;
    const fetchIp = () =>
      api.getPublicIp().then((v) => !cancelled && setIp(v)).catch(() => !cancelled && setIp(null));
    void fetchIp();
    const timer = setInterval(() => void fetchIp(), 60000);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [tun.state, tun.connectedAt]);

  const canConnect = !!active && snap.elevated && !!snap.singboxPath && !!snap.dataset.inUse;

  async function toggle() {
    setBusy(true);
    try {
      if (running) {
        await api.disconnect();
        toast(t("disconnected"));
      } else {
        await api.connect();
        toast(t("connected"));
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

  async function quickRule(app: AppUsage, action: "DIRECT" | "PROXY") {
    try {
      const rules = [
        ...snap.rules.filter((r) => !(r.kind === "process_name" && r.value === app.name.toLowerCase())),
        { id: "", kind: "process_name" as const, value: app.name, action, enabled: true },
      ];
      await api.saveRules(rules);
      toast(t("ruleAdded"));
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  async function resetRule(app: AppUsage) {
    try {
      const rules = snap.rules.filter((r) => !(r.kind === "process_name" && r.value === app.name.toLowerCase()));
      await api.saveRules(rules);
      toast(t("ruleReset"));
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  async function unlock() {
    try {
      await api.unlockNetwork();
      toast(t("unlocked"));
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  const stateLabel = tun.state === "connected" ? t("connected") : tun.state === "starting" ? t("starting") : t("disconnected");
  const ringTone = running ? "from-rose-500 to-rose-700 shadow-rose-900/50" : "from-emerald-400 to-teal-600 shadow-emerald-900/50";

  return (
    <div className="flex flex-col gap-4">
      {snap.killSwitchActive && !running && (
        <div className="flex items-center justify-between gap-3 rounded-2xl bg-rose-500/10 px-4 py-3 text-xs text-rose-200 ring-1 ring-rose-500/30">
          <span>{t("killSwitchLocked")}</span>
          <button onClick={unlock} className="rounded-lg bg-rose-500 px-3 py-1.5 font-semibold text-white">{t("unlockNetwork")}</button>
        </div>
      )}

      {/* Connect */}
      <section className="flex flex-col items-center gap-4 rounded-3xl bg-gradient-to-b from-slate-900 to-slate-950 px-5 pb-6 pt-7 ring-1 ring-white/5">
        <button
          onClick={toggle}
          disabled={busy || tun.state === "stopping" || (!running && !canConnect)}
          className={`relative h-40 w-40 rounded-full bg-gradient-to-br ${ringTone} ${running ? "" : "anim-glow"} text-base font-bold text-white shadow-2xl transition active:scale-95 disabled:cursor-not-allowed disabled:opacity-40`}
        >
          <span className={`absolute inset-2 rounded-full ring-2 ${running ? "ring-rose-200/30 animate-pulse" : "ring-emerald-100/30"}`} />
          <span className="relative">{busy ? "…" : running ? t("disconnect") : t("connect")}</span>
        </button>
        <div className="text-sm font-semibold text-slate-200">{stateLabel}</div>
        {!running && !canConnect && <p className="text-center text-xs text-slate-500">{t("connectHint")}</p>}

        <div className="w-full">
          <div className="mb-1.5 text-[11px] font-semibold text-slate-500">{t("activeServer")}</div>
          <select
            value={snap.activeProfileId ?? ""}
            disabled={running || busy}
            onChange={(e) => void chooseProfile(e.target.value)}
            className="w-full truncate rounded-xl border border-white/10 bg-slate-950 px-3.5 py-2.5 text-sm font-medium text-slate-100 focus:border-emerald-400/60 focus:outline-none disabled:opacity-50"
          >
            <option value="">{t("chooseServer")}</option>
            {snap.profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} · {p.protocol}
              </option>
            ))}
          </select>
          {running && <p className="mt-1.5 text-[11px] text-slate-500">{t("switchLocked")}</p>}
        </div>
      </section>

      {/* Stats */}
      <section className="grid grid-cols-2 gap-3">
        <Stat label={t("latency")} value={tun.latencyMs != null ? `${tun.latencyMs} ms` : tun.latencyError ? "—" : "—"} />
        <Stat label={t("publicIp")} value={ip ?? (tun.state === "connected" ? t("checking") : "—")} mono />
        <Stat label={t("upload")} value={formatRate(tun.uploadSpeed)} tone="text-emerald-300" />
        <Stat label={t("download")} value={formatRate(tun.downloadSpeed)} tone="text-sky-300" />
      </section>

      {/* Routing split */}
      <Split direct={tun.directUpload + tun.directDownload} proxied={tun.proxyUpload + tun.proxyDownload} t={t} />

      {/* Applications */}
      <section className="rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/5">
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-sm font-semibold">{t("apps")}</h3>
          <span className="text-[11px] text-slate-500">{tun.apps.length}</span>
        </div>
        {!running ? (
          <p className="text-xs text-slate-500">{t("appsEmpty")}</p>
        ) : tun.apps.length === 0 ? (
          <p className="text-xs text-slate-500">{t("appsNone")}</p>
        ) : (
          <ul className="flex flex-col gap-2.5">
            {tun.apps.map((a) => (
              <li key={a.name} className="rounded-xl bg-slate-950/60 p-3 ring-1 ring-white/5">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate text-sm font-medium" title={a.name}>{a.name}</span>
                  <span className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold ring-1 ${ROUTE_STYLE[a.route] ?? ""}`}>{a.route}</span>
                </div>
                <div className="mt-1.5 flex items-center justify-between text-[11px] text-slate-500">
                  <span className="tabular-nums">↑ {formatBytes(a.up)} · ↓ {formatBytes(a.down)}</span>
                  <span className="tabular-nums">{a.direct} / {a.proxy} {t("openDirectProxy")}</span>
                </div>
                {a.name !== "Unknown" && (() => {
                  const rule = snap.rules.find((r) => r.kind === "process_name" && r.value === a.name.toLowerCase());
                  if (rule) {
                    return (
                      <div className="mt-2 flex items-center gap-2">
                        <span className={`flex-1 rounded-lg py-1.5 text-center text-[11px] font-medium ring-1 ${rule.action === "DIRECT" ? "bg-sky-500/10 text-sky-300 ring-sky-500/25" : "bg-emerald-500/10 text-emerald-300 ring-emerald-500/25"}`}>
                          {rule.action === "DIRECT" ? t("alwaysDirect") : t("alwaysProxy")}
                        </span>
                        <button onClick={() => resetRule(a)} className="rounded-lg bg-white/5 px-3 py-1.5 text-[11px] font-semibold text-slate-200 ring-1 ring-white/10 transition hover:bg-white/10">{t("resetRule")}</button>
                      </div>
                    );
                  }
                  return (
                    <div className="mt-2 flex gap-2">
                      <button onClick={() => quickRule(a, "DIRECT")} className="flex-1 rounded-lg bg-sky-500/10 py-1.5 text-[11px] font-medium text-sky-300 ring-1 ring-sky-500/20 transition hover:bg-sky-500/20">{t("alwaysDirect")}</button>
                      <button onClick={() => quickRule(a, "PROXY")} className="flex-1 rounded-lg bg-emerald-500/10 py-1.5 text-[11px] font-medium text-emerald-300 ring-1 ring-emerald-500/20 transition hover:bg-emerald-500/20">{t("alwaysProxy")}</button>
                    </div>
                  );
                })()}
              </li>
            ))}
          </ul>
        )}
      </section>

      {/* History */}
      <History days={snap.traffic} t={t} />
    </div>
  );
}

function Stat({ label, value, tone = "text-slate-100", mono }: { label: string; value: string; tone?: string; mono?: boolean }) {
  return (
    <div className="rounded-2xl bg-white/[0.03] p-3.5 ring-1 ring-white/5">
      <div className="text-[11px] text-slate-500">{label}</div>
      <div className={`mt-1 truncate text-sm font-semibold tabular-nums ${tone} ${mono ? "font-mono text-xs" : ""}`} title={value}>{value}</div>
    </div>
  );
}

function Split({ direct, proxied, t }: { direct: number; proxied: number; t: PageProps["t"] }) {
  const total = direct + proxied;
  const d = total > 0 ? Math.round((direct / total) * 100) : 0;
  return (
    <section className="rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/5">
      <div className="mb-2.5 flex justify-between text-xs">
        <span className="font-semibold text-slate-300">{t("routingSplit")}</span>
        <span className="tabular-nums text-slate-500">{formatBytes(total)}</span>
      </div>
      <div className="flex h-2.5 w-full overflow-hidden rounded-full bg-white/5">
        <div className="h-full bg-sky-400 transition-all" style={{ width: `${d}%` }} />
        <div className="h-full bg-emerald-400 transition-all" style={{ width: `${total > 0 ? 100 - d : 0}%` }} />
      </div>
      <div className="mt-2 flex justify-between text-[11px]">
        <span className="text-sky-300">{t("direct")} {d}%</span>
        <span className="text-emerald-300">{t("proxy")} {total > 0 ? 100 - d : 0}%</span>
      </div>
    </section>
  );
}

function History({ days, t }: { days: DayTraffic[]; t: PageProps["t"] }) {
  const last = days.slice(-7);
  const max = Math.max(1, ...last.map((d) => d.directDown + d.directUp + d.proxyDown + d.proxyUp));
  return (
    <section className="rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/5">
      <h3 className="mb-3 text-sm font-semibold">{t("history")}</h3>
      {last.length === 0 ? (
        <p className="text-xs text-slate-500">{t("noHistory")}</p>
      ) : (
        <div className="flex h-28 items-end justify-between gap-2">
          {last.map((d) => {
            const dir = d.directDown + d.directUp;
            const prx = d.proxyDown + d.proxyUp;
            const hDir = (dir / max) * 100;
            const hPrx = (prx / max) * 100;
            return (
              <div key={d.day} className="flex flex-1 flex-col items-center gap-1.5" title={`${d.day}: ${formatBytes(dir + prx)}`}>
                <div className="flex w-full flex-1 flex-col-reverse overflow-hidden rounded-lg bg-white/[0.03]">
                  <div className="w-full bg-sky-400" style={{ height: `${hDir}%` }} />
                  <div className="w-full bg-emerald-400" style={{ height: `${hPrx}%` }} />
                </div>
                <span className="text-[10px] text-slate-500">{d.day.slice(5)}</span>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
