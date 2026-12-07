import { useCallback, useEffect, useState } from "react";
import { api, errorText, onEvent, onTunnelStatus, type Snapshot } from "./api";
import { Dashboard } from "./pages/Dashboard";
import { Profiles } from "./pages/Profiles";
import { Subscriptions } from "./pages/Subscriptions";
import { Routing } from "./pages/Routing";
import { DnsSettings } from "./pages/DnsSettings";
import { Logs } from "./pages/Logs";
import { Settings } from "./pages/Settings";
import { Notice } from "./components/ui";

type PageId = "dashboard" | "profiles" | "subscriptions" | "routing" | "dns" | "logs" | "settings";

const NAV: { id: PageId; label: string; icon: string }[] = [
  { id: "dashboard", label: "Dashboard", icon: "◉" },
  { id: "profiles", label: "Proxy Configurations", icon: "⇄" },
  { id: "subscriptions", label: "Subscription Manager", icon: "⟳" },
  { id: "routing", label: "Routing Rules", icon: "⑂" },
  { id: "dns", label: "DNS Settings", icon: "◎" },
  { id: "logs", label: "Connection Logs", icon: "≡" },
  { id: "settings", label: "Settings", icon: "⚙" },
];

interface Toast {
  id: number;
  message: string;
  tone: "ok" | "err";
}

export default function App() {
  const [page, setPage] = useState<PageId>("dashboard");
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);

  const toast = useCallback((message: string, tone: "ok" | "err" = "ok") => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t, { id, message, tone }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), tone === "err" ? 6000 : 3000);
  }, []);

  const reload = useCallback(async () => {
    try {
      setSnap(await api.getSnapshot());
      setLoadError(null);
    } catch (e) {
      setLoadError(errorText(e));
    }
  }, []);

  useEffect(() => {
    void reload();
    const unsubs: Promise<() => void>[] = [];
    unsubs.push(
      onTunnelStatus((tunnel) => {
        setSnap((s) => (s ? { ...s, tunnel } : s));
      }),
    );
    unsubs.push(onEvent("dataset-changed", () => void reload()));
    unsubs.push(onEvent("profiles-changed", () => void reload()));
    const timer = setInterval(() => void reload(), 15000);
    return () => {
      clearInterval(timer);
      unsubs.forEach((p) => void p.then((u) => u()));
    };
  }, [reload]);

  if (!snap) {
    return (
      <div className="flex h-full items-center justify-center p-8 text-slate-300">
        {loadError ? <Notice tone="error">Could not load RouteX: {loadError}</Notice> : "Loading…"}
      </div>
    );
  }

  const props = { snap, reload, toast };
  const current = NAV.find((n) => n.id === page)!;

  return (
    <div className="flex h-full bg-slate-950 text-slate-100">
      <aside className="flex w-64 shrink-0 flex-col border-r border-white/5 bg-slate-950/90 p-5">
        <div className="mb-6 flex items-center gap-2 px-2">
          <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-gradient-to-br from-emerald-400 to-emerald-600 font-black text-slate-950 shadow-lg shadow-emerald-900/40">R</div>
          <div>
            <div className="text-sm font-semibold">RouteX</div>
            <div className="text-xs text-slate-500">Smart route manager</div>
          </div>
        </div>
        <nav className="flex flex-col gap-1">
          {NAV.map((n) => (
            <button
              key={n.id}
              onClick={() => setPage(n.id)}
              className={`flex items-center gap-3 rounded-lg px-3 py-2 text-left text-sm transition ${
                page === n.id ? "bg-slate-800 text-white" : "text-slate-400 hover:bg-slate-900 hover:text-slate-200"
              }`}
            >
              <span className="w-4 text-center text-base leading-none">{n.icon}</span>
              {n.label}
            </button>
          ))}
        </nav>
        <div className="mt-auto px-2 text-xs text-slate-600">
          Tunnel: <span className="text-slate-400">{snap.tunnel.state}</span>
        </div>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center justify-between border-b border-slate-800 px-8 py-4">
          <h1 className="text-lg font-semibold">{current.label}</h1>
          {!snap.elevated && <Notice tone="warn">Not running as administrator: TUN mode is unavailable.</Notice>}
        </header>
        <div className="no-scrollbar flex-1 overflow-y-auto p-8">
          {page === "dashboard" && <Dashboard {...props} />}
          {page === "profiles" && <Profiles {...props} />}
          {page === "subscriptions" && <Subscriptions {...props} />}
          {page === "routing" && <Routing {...props} />}
          {page === "dns" && <DnsSettings {...props} />}
          {page === "logs" && <Logs {...props} />}
          {page === "settings" && <Settings {...props} />}
        </div>
      </main>

      <div className="pointer-events-none fixed bottom-6 right-6 flex flex-col gap-2">
        {toasts.map((t) => (
          <div
            key={t.id}
            className={`pointer-events-auto max-w-sm rounded-lg border px-4 py-3 text-sm shadow-lg ${
              t.tone === "err" ? "border-rose-800 bg-rose-950 text-rose-100" : "border-emerald-800 bg-slate-900 text-emerald-100"
            }`}
          >
            {t.message}
          </div>
        ))}
      </div>
    </div>
  );
}
