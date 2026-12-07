import { useEffect, useState, useCallback } from "react";
import { api, errorText, onEvent, type LogEntry } from "../api";
import type { PageProps } from "../types";
import { Badge, Button, Card, formatTime } from "../components/ui";

type RouteFilter = "all" | "DIRECT" | "PROXY";

export function Logs({ toast }: PageProps) {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const [route, setRoute] = useState<RouteFilter>("all");
  const [kind, setKind] = useState<"all" | "connection" | "system">("all");

  const load = useCallback(async () => {
    try {
      setEntries(
        await api.getLogs(route === "all" ? undefined : route, kind === "all" ? undefined : kind, 500),
      );
    } catch (e) {
      toast(errorText(e), "err");
    }
  }, [route, kind, toast]);

  useEffect(() => {
    void load();
    const unsub = onEvent("logs-changed", () => void load());
    const timer = setInterval(() => void load(), 3000);
    return () => {
      clearInterval(timer);
      void unsub.then((u) => u());
    };
  }, [load]);

  async function clear() {
    await api.clearLogs();
    await load();
  }

  return (
    <Card
      title="Connection logs"
      actions={
        <>
          <Seg value={route} options={[["all", "All"], ["DIRECT", "Direct"], ["PROXY", "Proxy"]]} onChange={(v) => setRoute(v as RouteFilter)} />
          <Seg value={kind} options={[["all", "Everything"], ["connection", "Connections"], ["system", "System"]]} onChange={(v) => setKind(v as typeof kind)} />
          <Button variant="ghost" onClick={clear}>Clear</Button>
        </>
      }
    >
      {entries.length === 0 ? (
        <p className="text-sm text-slate-500">No entries yet. Connection entries appear while the tunnel is running.</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="text-left text-xs uppercase tracking-wide text-slate-500">
              <tr>
                <th className="py-2">Time</th>
                <th>Destination</th>
                <th>Route</th>
                <th>Protocol</th>
                <th>Status</th>
                <th>Duration</th>
                <th>Note</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((e) => (
                <tr key={e.id} className="border-t border-slate-800">
                  <td className="py-1.5 tabular-nums text-slate-400">{formatTime(e.ts)}</td>
                  <td className="max-w-xs truncate font-mono text-xs">{e.host}</td>
                  <td>{e.route && <Badge tone={e.route === "DIRECT" ? "sky" : "green"}>{e.route}</Badge>}</td>
                  <td className="text-slate-400">{e.protocol}</td>
                  <td>
                    <Badge tone={e.status === "error" ? "red" : e.status === "active" ? "green" : "slate"}>{e.status}</Badge>
                  </td>
                  <td className="tabular-nums text-slate-400">{e.durationMs != null ? `${(e.durationMs / 1000).toFixed(1)} s` : ""}</td>
                  <td className="max-w-md truncate text-xs text-slate-400">{e.message}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  );
}

function Seg({ value, options, onChange }: { value: string; options: [string, string][]; onChange: (v: string) => void }) {
  return (
    <div className="flex rounded-lg bg-slate-950 p-0.5">
      {options.map(([v, label]) => (
        <button
          key={v}
          onClick={() => onChange(v)}
          className={`rounded-md px-3 py-1 text-xs font-medium ${value === v ? "bg-slate-700 text-white" : "text-slate-400 hover:text-slate-200"}`}
        >
          {label}
        </button>
      ))}
    </div>
  );
}
