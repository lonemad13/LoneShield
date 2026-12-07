import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api, errorText, onEvent, onMessage, onTunnelStatus, type Snapshot } from "./api";
import { translator, type Lang } from "./i18n";
import { Home } from "./pages/Home";
import { Servers } from "./pages/Servers";
import { Rules } from "./pages/Rules";
import { Logs } from "./pages/Logs";
import { Settings } from "./pages/Settings";

type PageId = "home" | "servers" | "rules" | "logs" | "settings";

interface Toast {
  id: number;
  message: string;
  tone: "ok" | "err";
}

const TABS: { id: PageId; key: "nav_home" | "nav_servers" | "nav_rules" | "nav_logs" | "nav_settings"; icon: ReactNode }[] = [
  { id: "home", key: "nav_home", icon: <path d="M3 11.5 12 4l9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z" /> },
  { id: "servers", key: "nav_servers", icon: <path d="M4 5h16v5H4zM4 14h16v5H4zM7 7.5h.01M7 16.5h.01" /> },
  { id: "rules", key: "nav_rules", icon: <path d="M12 3 4 6v6c0 4.5 3.4 8 8 9 4.6-1 8-4.5 8-9V6zM9 12l2 2 4-4" /> },
  { id: "logs", key: "nav_logs", icon: <path d="M6 3h9l4 4v14H6zM9 12h7M9 16h7M9 8h3" /> },
  { id: "settings", key: "nav_settings", icon: <path d="M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM4 12h2m12 0h2M12 4v2m0 12v2M6.3 6.3l1.4 1.4m8.6 8.6 1.4 1.4m0-11.4-1.4 1.4M7.7 16.3l-1.4 1.4" /> },
];

export default function App() {
  const [page, setPage] = useState<PageId>("home");
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [splash, setSplash] = useState(true);

  useEffect(() => {
    const timer = setTimeout(() => setSplash(false), 1900);
    return () => clearTimeout(timer);
  }, []);

  const toast = useCallback((message: string, tone: "ok" | "err" = "ok") => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t, { id, message, tone }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), tone === "err" ? 6000 : 2800);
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
    const unsubs: Promise<() => void>[] = [
      onTunnelStatus((tunnel) => setSnap((s) => (s ? { ...s, tunnel } : s))),
      onEvent("dataset-changed", () => void reload()),
      onEvent("profiles-changed", () => void reload()),
      onMessage("settings-effect", (m) => toast(m, "err")),
    ];
    const timer = setInterval(() => void reload(), 15000);
    return () => {
      clearInterval(timer);
      unsubs.forEach((p) => void p.then((u) => u()));
    };
  }, [reload, toast]);

  if (splash) {
    return (
      <div className="splash-out fixed inset-0 z-50 flex flex-col items-center justify-center bg-[#070b14]">
        <img src="/logo.png" alt="" className="anim-pop h-24 w-24 rounded-[28px] shadow-2xl shadow-emerald-900/40" />
        <div className="anim-fade-up mt-5 text-xl font-black tracking-tight" style={{ animationDelay: "0.3s" }}>RouteX</div>
        <div className="anim-fade-up mt-1 text-xs text-slate-500" style={{ animationDelay: "0.5s" }}>Smart route manager</div>
      </div>
    );
  }

  if (!snap) {
    return (
      <div className="flex h-full items-center justify-center bg-[#070b14] p-8 text-sm text-slate-400">
        {loadError ? <span className="text-center text-rose-300">{loadError}</span> : "…"}
      </div>
    );
  }

  const lang: Lang = snap.settings.language === "fa" ? "fa" : "en";
  const t = translator(lang);
  const props = { snap, reload, toast, t };
  const state = snap.tunnel.state;
  const dot =
    state === "connected" ? "bg-emerald-400 shadow-[0_0_12px_rgba(52,211,153,0.8)]" :
    state === "starting" || state === "stopping" ? "bg-amber-400 animate-pulse" :
    state === "error" ? "bg-rose-500" : "bg-slate-600";
  const stateKey = state === "connected" ? "connected" : state === "starting" ? "starting" : state === "stopping" ? "stopping" : state === "error" ? "error" : "disconnected";

  return (
    <div dir={lang === "fa" ? "rtl" : "ltr"} className="flex h-full flex-col overflow-hidden bg-[#070b14] text-slate-100">
      <header className="flex items-center justify-between px-5 pb-2 pt-4">
        <div className="flex items-center gap-2.5">
          <img src="/logo.png" alt="" className="h-8 w-8 rounded-xl" />
          <span className="text-base font-bold tracking-tight">{t("appName")}</span>
        </div>
        <div className="flex items-center gap-2 rounded-full bg-white/5 px-3 py-1 text-xs text-slate-300 ring-1 ring-white/10">
          <span className={`h-2 w-2 rounded-full ${dot}`} />
          {t(stateKey)}
        </div>
      </header>

      {!snap.elevated && (
        <div className="mx-4 mb-2 rounded-xl bg-amber-500/10 px-3 py-2 text-xs text-amber-200 ring-1 ring-amber-500/25">{t("adminNo")}</div>
      )}

      <main className="no-scrollbar flex-1 overflow-y-auto px-4 pb-28 pt-2">
        <div key={page} className="page-enter">
        {page === "home" && <Home {...props} />}
        {page === "servers" && <Servers {...props} />}
        {page === "rules" && <Rules {...props} />}
        {page === "logs" && <Logs {...props} />}
        {page === "settings" && <Settings {...props} />}
        </div>
      </main>

      <nav className="fixed inset-x-3 bottom-3 flex justify-around rounded-2xl border border-white/10 bg-slate-900/90 px-2 py-2 shadow-2xl shadow-black/50 backdrop-blur-xl">
        {TABS.map((tab) => {
          const on = page === tab.id;
          return (
            <button
              key={tab.id}
              onClick={() => setPage(tab.id)}
              className={`flex flex-1 flex-col items-center gap-1 rounded-xl py-1.5 text-[11px] transition ${on ? "text-emerald-300" : "text-slate-500 hover:text-slate-300"}`}
            >
              <svg viewBox="0 0 24 24" className="h-5 w-5 fill-none stroke-current stroke-[1.8]" strokeLinecap="round" strokeLinejoin="round">
                {tab.icon}
              </svg>
              <span className={on ? "font-semibold" : ""}>{t(tab.key)}</span>
            </button>
          );
        })}
      </nav>

      <div className="pointer-events-none fixed inset-x-3 top-14 z-40 flex flex-col gap-2">
        {toasts.map((x) => (
          <div
            key={x.id}
            className="toast-in pointer-events-auto overflow-hidden rounded-2xl bg-slate-900/95 shadow-2xl shadow-black/60 ring-1 ring-white/10 backdrop-blur-xl"
          >
            <div className="flex items-start gap-3 px-3.5 py-3">
              <span
                className={`mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs font-bold ${
                  x.tone === "err" ? "bg-rose-500/20 text-rose-300" : "bg-emerald-500/20 text-emerald-300"
                }`}
              >
                {x.tone === "err" ? "!" : "✓"}
              </span>
              <p className="min-w-0 flex-1 break-words text-[12.5px] leading-relaxed text-slate-100">{x.message}</p>
              <button
                onClick={() => setToasts((t) => t.filter((y) => y.id !== x.id))}
                className="shrink-0 rounded-md px-1 text-slate-500 transition hover:text-slate-200"
                aria-label="Dismiss"
              >
                ✕
              </button>
            </div>
            <div className="h-0.5 w-full bg-white/5">
              <div
                className={`toast-bar h-full ${x.tone === "err" ? "bg-rose-400" : "bg-emerald-400"}`}
                style={{ animationDuration: `${x.tone === "err" ? 6 : 2.8}s` }}
              />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
