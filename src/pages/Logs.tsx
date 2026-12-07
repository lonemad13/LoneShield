import { useCallback, useEffect, useState } from "react";
import { api, errorText, onEvent, type LogEntry } from "../api";
import type { PageProps } from "../types";
import { formatTime } from "../components/ui";

export function Logs({ toast, t }: PageProps) {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const [route, setRoute] = useState<"all" | "DIRECT" | "PROXY">("all");
  const [kind, setKind] = useState<"all" | "connection" | "system">("all");

  const load = useCallback(async () => {
    try {
      setEntries(await api.getLogs(route === "all" ? undefined : route, kind === "all" ? undefined : kind, 300));
    } catch (e) {
      toast(errorText(e), "err");
    }
  }, [route, kind, toast]);

  useEffect(() => {
    void load();
    const unsub = onEvent("logs-changed", () => void load());
    const timer = setInterval(() => void load(), 4000);
    return () => {
      clearInterval(timer);
      void unsub.then((u) => u());
    };
  }, [load]);

  const chip = (on: boolean) => `rounded-full px-3 py-1 text-[11px] font-semibold ring-1 transition ${on ? "bg-white/10 text-white ring-white/20" : "text-slate-500 ring-white/5"}`;

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-1.5">
        {(["all", "DIRECT", "PROXY"] as const).map((r) => (
          <button key={r} onClick={() => setRoute(r)} className={chip(route === r)}>
            {r === "all" ? t("logAll") : r === "DIRECT" ? t("direct") : t("proxy")}
          </button>
        ))}
        <span className="mx-1 h-4 w-px bg-white/10" />
        {(["all", "connection", "system"] as const).map((k) => (
          <button key={k} onClick={() => setKind(k)} className={chip(kind === k)}>
            {k === "all" ? t("logAll") : k === "connection" ? t("logConnections") : t("logSystem")}
          </button>
        ))}
        <button onClick={async () => { await api.clearLogs(); await load(); }} className="ms-auto rounded-full bg-rose-500/10 px-3 py-1 text-[11px] text-rose-300 ring-1 ring-rose-500/20">
          {t("logClear")}
        </button>
      </div>

      {entries.length === 0 ? (
        <p className="py-10 text-center text-xs text-slate-500">{t("logEmpty")}</p>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {entries.map((e) => (
            <li key={e.id} className="rounded-xl bg-white/[0.03] px-3 py-2 ring-1 ring-white/5">
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="tabular-nums text-slate-500">{formatTime(e.ts)}</span>
                <div className="flex items-center gap-1.5">
                  {e.route && <span className={e.route === "DIRECT" ? "text-sky-300" : "text-emerald-300"}>{e.route}</span>}
                  <span className={e.status === "error" ? "text-rose-300" : "text-slate-500"}>{e.status}</span>
                </div>
              </div>
              <div className="mt-1 truncate font-mono text-xs text-slate-200" dir="ltr" title={e.host || e.message}>{e.host || e.message}</div>
              {(e.protocol || e.durationMs != null) && (
                <div className="mt-0.5 flex justify-between text-[10px] text-slate-500">
                  <span>{e.protocol}</span>
                  {e.durationMs != null && <span>{(e.durationMs / 1000).toFixed(1)} s</span>}
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
