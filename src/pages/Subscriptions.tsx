import { useState } from "react";
import { api, errorText } from "../api";
import type { PageProps } from "../types";
import { Button, Card, Field, Input, Notice, formatDate } from "../components/ui";

export function Subscriptions({ snap, reload, toast }: PageProps) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [errors, setErrors] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);

  async function add() {
    setBusy("add");
    try {
      const r = await api.addSubscription(name, url);
      setErrors(r.errors);
      if (r.added > 0) {
        toast(`Subscription added with ${r.added} configuration(s)`);
        setName("");
        setUrl("");
      } else {
        toast("Subscription was not added", "err");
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
      setErrors(r.errors);
      toast(r.added > 0 ? `Updated: ${r.added} configuration(s)` : "Refresh failed; existing configurations kept", r.added > 0 ? "ok" : "err");
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(null);
      await reload();
    }
  }

  async function remove(id: string, label: string) {
    if (!window.confirm(`Remove subscription "${label}" and its configurations?`)) return;
    try {
      await api.removeSubscription(id);
      toast("Subscription removed");
    } catch (e) {
      toast(errorText(e), "err");
    }
    await reload();
  }

  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";

  return (
    <div className="flex flex-col gap-6">
      <Card title="Add subscription">
        <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
          <Field label="Name"><Input value={name} onChange={(e) => setName(e.target.value)} placeholder="My provider" /></Field>
          <div className="md:col-span-2">
            <Field label="Subscription URL" hint="http or https. The body may be base64, plain links, or V2Ray JSON.">
              <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://example.com/sub" />
            </Field>
          </div>
        </div>
        <div className="mt-4 flex justify-end">
          <Button variant="primary" onClick={add} disabled={busy !== null || !name.trim() || !url.trim()}>
            {busy === "add" ? "Downloading…" : "Add subscription"}
          </Button>
        </div>
        {errors.length > 0 && (
          <div className="mt-4">
            <Notice tone="error">
              <ul className="list-disc pl-5">{errors.map((e, i) => <li key={i}>{e}</li>)}</ul>
            </Notice>
          </div>
        )}
      </Card>

      <Card title={`Subscriptions (${snap.subscriptions.length})`}>
        {snap.subscriptions.length === 0 ? (
          <p className="text-sm text-slate-500">No subscriptions yet.</p>
        ) : (
          <table className="w-full text-sm">
            <thead className="text-left text-xs uppercase tracking-wide text-slate-500">
              <tr>
                <th className="py-2">Name</th>
                <th>Configurations</th>
                <th>Last updated</th>
                <th>Status</th>
                <th className="text-right">Actions</th>
              </tr>
            </thead>
            <tbody>
              {snap.subscriptions.map((s) => (
                <tr key={s.id} className="border-t border-slate-800">
                  <td className="py-2 font-medium">{s.name}</td>
                  <td>{s.profileCount}</td>
                  <td className="text-slate-400">{formatDate(s.lastUpdated)}</td>
                  <td className={s.lastError ? "text-xs text-rose-300" : "text-xs text-emerald-300"}>{s.lastError ?? "OK"}</td>
                  <td className="text-right">
                    <div className="flex justify-end gap-1">
                      <Button variant="ghost" onClick={() => refresh(s.id)} disabled={busy !== null || running}
                        title={running ? "Disconnect before refreshing" : undefined}>
                        {busy === s.id ? "Updating…" : "Refresh"}
                      </Button>
                      <Button variant="ghost" onClick={() => remove(s.id, s.name)} disabled={running}>Remove</Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
    </div>
  );
}
