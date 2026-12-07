import { useState } from "react";
import { api, errorText, type LatencyResult, type Profile } from "../api";
import type { PageProps } from "../types";
import { Input, Select, Textarea } from "../components/ui";

const card = "rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/5";
const btn = "rounded-lg px-3 py-1.5 text-[11px] font-semibold transition disabled:opacity-40";

export function Servers({ snap, reload, toast, t }: PageProps) {
  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";
  const [latency, setLatency] = useState<Record<string, LatencyResult>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [editing, setEditing] = useState<Profile | null>(null);

  async function run(key: string, fn: () => Promise<unknown>, ok?: string) {
    setBusy(key);
    try {
      await fn();
      if (ok) toast(ok);
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(null);
      await reload();
    }
  }

  async function testAll() {
    setBusy("testAll");
    try {
      const rs = await api.testAllProfiles();
      setLatency(Object.fromEntries(rs.map((r) => [r.profileId, r])));
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(null);
    }
  }

  async function testOne(id: string) {
    setBusy(id);
    try {
      const ms = await api.testProfile(id);
      setLatency((l) => ({ ...l, [id]: { profileId: id, latencyMs: ms, error: null } }));
    } catch (e) {
      setLatency((l) => ({ ...l, [id]: { profileId: id, latencyMs: null, error: errorText(e) } }));
    } finally {
      setBusy(null);
    }
  }

  async function best() {
    setBusy("best");
    try {
      const r = await api.selectBestProfile();
      setLatency((l) => ({ ...l, [r.profileId]: r }));
      toast(t("bestServerDone"));
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-2 gap-2.5">
        <button onClick={best} disabled={running || busy !== null || snap.profiles.length === 0}
          className={`${btn} bg-gradient-to-r from-emerald-400 to-teal-500 py-2.5 text-slate-950`}>
          {busy === "best" ? t("testing") : t("bestServer")}
        </button>
        <button onClick={testAll} disabled={busy !== null || snap.profiles.length === 0}
          className={`${btn} bg-white/5 py-2.5 text-slate-200 ring-1 ring-white/10`}>
          {busy === "testAll" ? t("testing") : t("testAll")}
        </button>
      </div>
      {running && <p className="text-[11px] text-slate-500">{t("switchLocked")}</p>}

      {snap.profiles.length === 0 && <p className="text-center text-xs text-slate-500">{t("noServers")}</p>}

      <ul className="flex flex-col gap-2.5">
        {snap.profiles.map((p) => {
          const lat = latency[p.id];
          const isActive = p.id === snap.activeProfileId;
          return (
            <li key={p.id} className={`${card} ${isActive ? "ring-emerald-400/40" : ""}`}>
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-sm font-semibold">{p.name}</span>
                    {isActive && <span className="shrink-0 rounded-full bg-emerald-400/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-300">{t("active")}</span>}
                  </div>
                  <div className="mt-1 truncate font-mono text-[11px] text-slate-500">{p.protocol} · {p.server}:{p.port}</div>
                </div>
                <div className="shrink-0 text-end">
                  <div className="text-[10px] text-slate-500">{t("relayDelay")}</div>
                  <div className="text-sm font-semibold tabular-nums">
                    {lat?.latencyMs != null ? <span className="text-emerald-300">{lat.latencyMs} ms</span> : lat?.error ? <span className="text-[11px] text-rose-300">{lat.error}</span> : <span className="text-slate-600">—</span>}
                  </div>
                </div>
              </div>
              <div className="mt-3 flex flex-wrap gap-1.5">
                <button onClick={() => run(p.id, () => api.setActiveProfile(p.id))} disabled={running || isActive}
                  className={`${btn} bg-emerald-500/15 text-emerald-300 ring-1 ring-emerald-500/25`}>{t("activate")}</button>
                <button onClick={() => testOne(p.id)} disabled={busy !== null}
                  className={`${btn} bg-white/5 text-slate-300 ring-1 ring-white/10`}>{busy === p.id ? "…" : t("test")}</button>
                <button onClick={() => setEditing(p)} disabled={running && isActive}
                  className={`${btn} bg-white/5 text-slate-300 ring-1 ring-white/10`}>{t("edit")}</button>
                <button onClick={() => { if (window.confirm(t("deleteConfirm"))) void run(p.id, () => api.deleteProfile(p.id)); }} disabled={running && isActive}
                  className={`${btn} bg-rose-500/10 text-rose-300 ring-1 ring-rose-500/20`}>{t("delete")}</button>
              </div>
            </li>
          );
        })}
      </ul>

      {editing && (
        <Editor
          key={editing.id}
          profile={editing}
          t={t}
          onClose={() => setEditing(null)}
          onSave={async (p) => {
            await api.updateProfile(p);
            setEditing(null);
            toast(t("settingsSaved"));
            await reload();
          }}
          onError={(m) => toast(m, "err")}
        />
      )}

      <Import t={t} onDone={reload} toast={toast} />
      <Subscriptions snap={snap} reload={reload} toast={toast} t={t} running={running} />
    </div>
  );
}

function Import({ t, onDone, toast }: { t: PageProps["t"]; onDone: () => Promise<void>; toast: PageProps["toast"] }) {
  const [text, setText] = useState("");
  const [errors, setErrors] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  async function go() {
    setBusy(true);
    try {
      const r = await api.importProfiles(text);
      setErrors(r.errors);
      if (r.added > 0) {
        setText("");
        toast(`+${r.added}`);
      }
      await onDone();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
    }
  }
  return (
    <details className={card}>
      <summary className="cursor-pointer text-sm font-semibold">{t("importTitle")}</summary>
      <div className="mt-3 flex flex-col gap-2.5">
        <Textarea rows={4} value={text} onChange={(e) => setText(e.target.value)} placeholder={t("importPlaceholder")} />
        <button onClick={go} disabled={busy || !text.trim()} className={`${btn} self-end bg-emerald-500 py-2 text-slate-950`}>{t("importBtn")}</button>
        {errors.length > 0 && (
          <ul className="list-disc space-y-1 ps-5 text-[11px] text-rose-300">{errors.map((e, i) => <li key={i}>{e}</li>)}</ul>
        )}
      </div>
    </details>
  );
}

function Subscriptions({ snap, reload, toast, t, running }: PageProps & { running: boolean }) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  async function add() {
    setBusy("add");
    try {
      const r = await api.addSubscription(name, url);
      if (r.added > 0) {
        toast(`+${r.added}`);
        setName("");
        setUrl("");
      } else {
        toast(r.errors[0] ?? "—", "err");
      }
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(null);
    }
  }

  async function refresh(id: string) {
    setBusy(id);
    try {
      const r = await api.refreshSubscription(id);
      toast(r.added > 0 ? `${t("subUpdated")}: ${r.added}` : (r.errors[0] ?? "—"), r.added > 0 ? "ok" : "err");
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(null);
      await reload();
    }
  }

  return (
    <section className={card}>
      <h3 className="mb-3 text-sm font-semibold">{t("subscriptions")}</h3>
      <div className="flex flex-col gap-2">
        <Input value={name} onChange={(e) => setName(e.target.value)} placeholder={t("subName")} />
        <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder={t("subUrl")} dir="ltr" />
        <button onClick={add} disabled={busy !== null || !name.trim() || !url.trim()} className={`${btn} self-end bg-white/10 py-2 text-slate-100`}>
          {busy === "add" ? t("subAdding") : t("subAdd")}
        </button>
      </div>
      <p className="mt-2 text-[11px] text-slate-500">{t("subAuto")}</p>
      {snap.subscriptions.length === 0 ? (
        <p className="mt-3 text-xs text-slate-500">{t("subEmpty")}</p>
      ) : (
        <ul className="mt-3 flex flex-col gap-2">
          {snap.subscriptions.map((s) => (
            <li key={s.id} className="flex items-center justify-between gap-2 rounded-xl bg-slate-950/60 p-3 ring-1 ring-white/5">
              <div className="min-w-0">
                <div className="truncate text-sm font-medium">{s.name}</div>
                <div className={`truncate text-[11px] ${s.lastError ? "text-rose-300" : "text-slate-500"}`}>
                  {s.profileCount} · {s.lastError ?? (s.lastUpdated ? new Date(s.lastUpdated).toLocaleString() : t("subNever"))}
                </div>
              </div>
              <div className="flex shrink-0 gap-1.5">
                <button onClick={() => refresh(s.id)} disabled={busy !== null || running} className={`${btn} bg-white/5 text-slate-200 ring-1 ring-white/10`}>{busy === s.id ? "…" : t("subRefresh")}</button>
                <button onClick={async () => { if (window.confirm(s.name)) { await api.removeSubscription(s.id); await reload(); } }} disabled={running}
                  className={`${btn} bg-rose-500/10 text-rose-300 ring-1 ring-rose-500/20`}>{t("subRemove")}</button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function Editor({ profile, t, onClose, onSave, onError }: { profile: Profile; t: PageProps["t"]; onClose: () => void; onSave: (p: Profile) => Promise<void>; onError: (m: string) => void }) {
  const [p, setP] = useState<Profile>(profile);
  const [saving, setSaving] = useState(false);
  const set = <K extends keyof Profile>(k: K, v: Profile[K]) => setP((x) => ({ ...x, [k]: v }));
  const setT = (patch: Partial<Profile["transport"]>) => setP((x) => ({ ...x, transport: { ...x.transport, ...patch } }));
  const setTls = (patch: Partial<Profile["tls"]>) => setP((x) => ({ ...x, tls: { ...x.tls, ...patch } }));
  const secretIsUuid = p.protocol === "vless" || p.protocol === "vmess";

  async function save() {
    setSaving(true);
    try {
      await onSave({
        ...p,
        uuid: p.uuid || null,
        password: p.password || null,
        method: p.method || null,
        flow: p.flow || null,
        transport: { ...p.transport, path: p.transport.path || null, host: p.transport.host || null, serviceName: p.transport.serviceName || null },
        tls: { ...p.tls, serverName: p.tls.serverName || null, fingerprint: p.tls.fingerprint || null },
      });
    } catch (e) {
      onError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="rounded-2xl bg-slate-900 p-4 ring-1 ring-emerald-400/30">
      <div className="mb-3 flex items-center justify-between">
        <h3 className="text-sm font-semibold">{t("edit")}: {profile.name}</h3>
        <button onClick={onClose} className="text-xs text-slate-400">✕</button>
      </div>
      <div className="grid grid-cols-2 gap-2.5">
        <div className="col-span-2"><Input value={p.name} onChange={(e) => set("name", e.target.value)} placeholder={t("subName")} /></div>
        <Input value={p.server} onChange={(e) => set("server", e.target.value)} placeholder="server" dir="ltr" />
        <Input type="number" value={p.port} onChange={(e) => set("port", Number(e.target.value))} placeholder="port" dir="ltr" />
        {secretIsUuid ? (
          <div className="col-span-2"><Input value={p.uuid ?? ""} onChange={(e) => set("uuid", e.target.value)} placeholder="UUID" dir="ltr" /></div>
        ) : (
          <div className="col-span-2"><Input type="password" value={p.password ?? ""} onChange={(e) => set("password", e.target.value)} placeholder={t("subName") === "نام" ? "رمز عبور" : "password"} dir="ltr" /></div>
        )}
        <Select value={p.transport.kind || "tcp"} onChange={(e) => setT({ kind: e.target.value })}>
          {["tcp", "ws", "grpc", "httpupgrade", "http"].map((k) => <option key={k} value={k}>{k}</option>)}
        </Select>
        <Input value={p.transport.path ?? p.transport.serviceName ?? ""} placeholder={p.transport.kind === "grpc" ? "service" : "path"} dir="ltr"
          onChange={(e) => (p.transport.kind === "grpc" ? setT({ serviceName: e.target.value }) : setT({ path: e.target.value }))} />
        <div className="col-span-2 flex items-center justify-between rounded-xl bg-slate-950 px-3 py-2 text-xs">
          <span className="text-slate-300">TLS</span>
          <input type="checkbox" checked={p.tls.enabled} onChange={(e) => setTls({ enabled: e.target.checked })} className="accent-emerald-400" />
        </div>
        {p.tls.enabled && (
          <div className="col-span-2"><Input value={p.tls.serverName ?? ""} onChange={(e) => setTls({ serverName: e.target.value })} placeholder="SNI" dir="ltr" /></div>
        )}
      </div>
      <div className="mt-3 flex justify-end gap-2">
        <button onClick={onClose} className={`${btn} bg-white/5 px-4 py-2 text-slate-300`}>✕</button>
        <button onClick={save} disabled={saving} className={`${btn} bg-emerald-500 px-4 py-2 text-slate-950`}>{t("saveBtn")}</button>
      </div>
    </section>
  );
}
