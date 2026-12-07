import { useState } from "react";
import { api, errorText, type LatencyResult, type Profile } from "../api";
import type { PageProps } from "../types";
import { Badge, Button, Card, Field, Input, Notice, Select, Textarea, Toggle } from "../components/ui";

export function Profiles({ snap, reload, toast }: PageProps) {
  const [text, setText] = useState("");
  const [errors, setErrors] = useState<string[]>([]);
  const [editing, setEditing] = useState<Profile | null>(null);
  const [latency, setLatency] = useState<Record<string, LatencyResult>>({});
  const [busy, setBusy] = useState(false);
  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";

  async function importText() {
    setBusy(true);
    try {
      const r = await api.importProfiles(text);
      setErrors(r.errors);
      if (r.added > 0) {
        toast(`Added ${r.added} configuration(s)`);
        setText("");
      } else if (r.errors.length === 0) {
        toast("Nothing imported", "err");
      }
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
    }
  }

  async function run(fn: () => Promise<unknown>, ok?: string) {
    try {
      await fn();
      if (ok) toast(ok);
    } catch (e) {
      toast(errorText(e), "err");
    }
    await reload();
  }

  async function testAll() {
    setBusy(true);
    try {
      const results = await api.testAllProfiles();
      setLatency(Object.fromEntries(results.map((r) => [r.profileId, r])));
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
    }
  }

  async function testOne(id: string) {
    try {
      const ms = await api.testProfile(id);
      setLatency((l) => ({ ...l, [id]: { profileId: id, latencyMs: ms, error: null } }));
    } catch (e) {
      setLatency((l) => ({ ...l, [id]: { profileId: id, latencyMs: null, error: errorText(e) } }));
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <Card title="Import configurations" actions={<span className="text-xs text-slate-500">vless:// vmess:// trojan:// ss:// · V2Ray JSON · base64 lists</span>}>
        <div className="flex flex-col gap-3">
          <Textarea rows={5} value={text} onChange={(e) => setText(e.target.value)} placeholder="Paste one or more share links, a V2Ray JSON document, or a base64 subscription body" />
          <div className="flex items-center gap-3">
            <Button variant="primary" onClick={importText} disabled={busy || !text.trim()}>Import</Button>
          </div>
          {errors.length > 0 && (
            <Notice tone="error">
              <ul className="list-disc pl-5">{errors.map((e, i) => <li key={i}>{e}</li>)}</ul>
            </Notice>
          )}
        </div>
      </Card>

      <Card
        title={`Configurations (${snap.profiles.length})`}
        actions={
          <Button onClick={testAll} disabled={busy || snap.profiles.length === 0}>{busy ? "Measuring…" : "Test relay delay"}</Button>
        }
      >
        {snap.profiles.length === 0 ? (
          <p className="text-sm text-slate-500">No configurations yet. Import one above or add a subscription.</p>
        ) : (
          <table className="w-full text-sm">
            <thead className="text-left text-xs uppercase tracking-wide text-slate-500">
              <tr>
                <th className="py-2">Active</th>
                <th>Name</th>
                <th>Protocol</th>
                <th>Server</th>
                <th>Transport</th>
                <th>Relay delay</th>
                <th className="text-right">Actions</th>
              </tr>
            </thead>
            <tbody>
              {snap.profiles.map((p) => {
                const lat = latency[p.id];
                const isActive = p.id === snap.activeProfileId;
                return (
                  <tr key={p.id} className="border-t border-slate-800">
                    <td className="py-2">
                      <input
                        type="radio"
                        name="active"
                        checked={isActive}
                        disabled={running}
                        
                        onChange={() => run(() => api.setActiveProfile(p.id), `Active: ${p.name}`)}
                      />
                    </td>
                    <td className="font-medium">
                      {p.name}
                      {p.subscriptionId && <span className="ml-2"><Badge tone="sky">subscription</Badge></span>}
                    </td>
                    <td className="uppercase text-slate-400">{p.protocol}</td>
                    <td className="max-w-[14rem] break-all font-mono text-xs text-slate-400">{p.server}:{p.port}</td>
                    <td className="text-slate-400">{p.transport.kind || "tcp"}{p.tls.reality ? " · reality" : p.tls.enabled ? " · tls" : ""}</td>
                    <td>
                      {lat?.latencyMs != null ? <span className="text-emerald-300">{lat.latencyMs} ms</span> : lat?.error ? <span className="text-xs text-rose-300">{lat.error}</span> : <span className="text-slate-600">—</span>}
                    </td>
                    <td className="text-right">
                      <div className="flex justify-end gap-1">
                        <Button variant="ghost" onClick={() => testOne(p.id)}>Relay delay</Button>
                        <Button variant="ghost" onClick={() => setEditing(p)} disabled={running && isActive}>Edit</Button>
                        <Button
                          variant="ghost"
                          disabled={running && isActive}
                          onClick={() => {
                            if (window.confirm(`Delete "${p.name}"?`)) run(() => api.deleteProfile(p.id), "Deleted");
                          }}
                        >
                          Delete
                        </Button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
        {running && <p className="mt-3 text-xs text-slate-500">Disconnect to switch the active configuration or to test others.</p>}
      </Card>

      {editing && (
        <ProfileEditor
          key={editing.id}
          profile={editing}
          onCancel={() => setEditing(null)}
          onSaved={async () => {
            setEditing(null);
            toast("Saved. Reconnect to apply changes to the active configuration.");
            await reload();
          }}
          onError={(m) => toast(m, "err")}
        />
      )}
    </div>
  );
}

function ProfileEditor({ profile, onCancel, onSaved, onError }: { profile: Profile; onCancel: () => void; onSaved: () => Promise<void>; onError: (m: string) => void }) {
  const [p, setP] = useState<Profile>(profile);
  const [saving, setSaving] = useState(false);
  const set = <K extends keyof Profile>(k: K, v: Profile[K]) => setP((x) => ({ ...x, [k]: v }));
  const setT = (patch: Partial<Profile["transport"]>) => setP((x) => ({ ...x, transport: { ...x.transport, ...patch } }));
  const setTls = (patch: Partial<Profile["tls"]>) => setP((x) => ({ ...x, tls: { ...x.tls, ...patch } }));
  const hasReality = !!p.tls.reality;

  async function save() {
    setSaving(true);
    try {
      await api.updateProfile({
        ...p,
        uuid: p.uuid || null,
        password: p.password || null,
        method: p.method || null,
        flow: p.flow || null,
        transport: { ...p.transport, path: p.transport.path || null, host: p.transport.host || null, serviceName: p.transport.serviceName || null },
        tls: { ...p.tls, serverName: p.tls.serverName || null, fingerprint: p.tls.fingerprint || null },
      });
      await onSaved();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Card title={`Edit: ${profile.name}`} actions={<Button variant="ghost" onClick={onCancel}>Close</Button>}>
      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        <Field label="Name"><Input value={p.name} onChange={(e) => set("name", e.target.value)} /></Field>
        <Field label="Server"><Input value={p.server} onChange={(e) => set("server", e.target.value)} /></Field>
        <Field label="Port"><Input type="number" value={p.port} onChange={(e) => set("port", Number(e.target.value))} /></Field>
        {(p.protocol === "vless" || p.protocol === "vmess") && (
          <Field label="UUID"><Input value={p.uuid ?? ""} onChange={(e) => set("uuid", e.target.value)} /></Field>
        )}
        {p.protocol === "vless" && (
          <Field label="Flow"><Input value={p.flow ?? ""} onChange={(e) => set("flow", e.target.value)} placeholder="xtls-rprx-vision" /></Field>
        )}
        {p.protocol === "vmess" && (
          <Field label="Security"><Input value={p.method ?? ""} onChange={(e) => set("method", e.target.value)} placeholder="auto" /></Field>
        )}
        {(p.protocol === "trojan" || p.protocol === "shadowsocks") && (
          <Field label="Password"><Input type="password" value={p.password ?? ""} onChange={(e) => set("password", e.target.value)} /></Field>
        )}
        {p.protocol === "shadowsocks" && (
          <Field label="Cipher"><Input value={p.method ?? ""} onChange={(e) => set("method", e.target.value)} /></Field>
        )}
        <Field label="Transport">
          <Select value={p.transport.kind || "tcp"} onChange={(e) => setT({ kind: e.target.value })}>
            {["tcp", "ws", "grpc", "httpupgrade", "http"].map((k) => <option key={k} value={k}>{k}</option>)}
          </Select>
        </Field>
        {(p.transport.kind === "ws" || p.transport.kind === "httpupgrade" || p.transport.kind === "http") && (
          <>
            <Field label="Path"><Input value={p.transport.path ?? ""} onChange={(e) => setT({ path: e.target.value })} /></Field>
            <Field label="Host"><Input value={p.transport.host ?? ""} onChange={(e) => setT({ host: e.target.value })} /></Field>
          </>
        )}
        {p.transport.kind === "grpc" && (
          <Field label="Service name"><Input value={p.transport.serviceName ?? ""} onChange={(e) => setT({ serviceName: e.target.value })} /></Field>
        )}
        <Field label="TLS">
          <div className="flex items-center gap-3 pt-1">
            <Toggle label="TLS enabled" checked={p.tls.enabled} onChange={(v) => setTls({ enabled: v })} />
            <span className="text-sm text-slate-400">{p.tls.enabled ? "on" : "off"}</span>
          </div>
        </Field>
        {p.tls.enabled && (
          <>
            <Field label="SNI / server name"><Input value={p.tls.serverName ?? ""} onChange={(e) => setTls({ serverName: e.target.value })} /></Field>
            <Field label="Fingerprint"><Input value={p.tls.fingerprint ?? ""} onChange={(e) => setTls({ fingerprint: e.target.value })} placeholder="chrome" /></Field>
            <Field label="Allow insecure certificate">
              <div className="pt-1"><Toggle label="Allow insecure" checked={p.tls.insecure} onChange={(v) => setTls({ insecure: v })} /></div>
            </Field>
          </>
        )}
        {hasReality && (
          <>
            <Field label="REALITY public key">
              <Input value={p.tls.reality?.publicKey ?? ""} onChange={(e) => setTls({ reality: { publicKey: e.target.value, shortId: p.tls.reality?.shortId ?? null } })} />
            </Field>
            <Field label="REALITY short ID">
              <Input value={p.tls.reality?.shortId ?? ""} onChange={(e) => setTls({ reality: { publicKey: p.tls.reality?.publicKey ?? "", shortId: e.target.value || null } })} />
            </Field>
          </>
        )}
      </div>
      <div className="mt-5 flex justify-end gap-2">
        <Button onClick={onCancel}>Cancel</Button>
        <Button variant="primary" onClick={save} disabled={saving}>{saving ? "Saving…" : "Save"}</Button>
      </div>
    </Card>
  );
}
