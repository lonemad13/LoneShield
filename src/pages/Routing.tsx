import { useState } from "react";
import { api, errorText, type CustomRule, type RuleKind, type RouteAction } from "../api";
import type { PageProps } from "../types";
import { Badge, Button, Card, Field, Input, Notice, Select, Textarea, Toggle, formatDate } from "../components/ui";

const KIND_LABEL: Record<RuleKind, string> = {
  domain: "Domain",
  domain_suffix: "Domain suffix",
  ip: "IP address",
  cidr: "CIDR range",
};

function newRule(): CustomRule {
  return { id: "", kind: "domain_suffix", value: "", action: "DIRECT", enabled: true };
}

export function Routing({ snap, reload, toast }: PageProps) {
  const [draft, setDraft] = useState<CustomRule[]>(snap.rules);
  const [dirty, setDirty] = useState(false);
  const [importText, setImportText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lastRules, setLastRules] = useState(snap.rules);
  // Keep the draft in sync with the saved rules when nothing is being edited.
  if (!dirty && snap.rules !== lastRules) {
    setLastRules(snap.rules);
    setDraft(snap.rules);
  }
  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";

  function update(i: number, patch: Partial<CustomRule>) {
    setDraft((d) => d.map((r, idx) => (idx === i ? { ...r, ...patch } : r)));
    setDirty(true);
  }

  async function save() {
    setBusy(true);
    setError(null);
    try {
      await api.saveRules(draft);
      setDirty(false);
      toast("Rules saved. They apply on the next connect.");
      await reload();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function exportRules() {
    try {
      const json = await api.exportRules();
      const url = URL.createObjectURL(new Blob([json], { type: "application/json" }));
      const a = document.createElement("a");
      a.href = url;
      a.download = "smartroute-rules.json";
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  async function doImport() {
    setBusy(true);
    setError(null);
    try {
      const n = await api.importRules(importText);
      setImportText("");
      toast(`Imported ${n} rule(s)`);
      await reload();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function runUpdate() {
    setBusy(true);
    try {
      await api.updateDatasets();
      toast("Iranian rule-sets updated");
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
      await reload();
    }
  }

  async function setPriority(v: "after_iran" | "before_iran") {
    try {
      await api.saveSettings({ ...snap.settings, rulePriority: v });
      toast("Rule priority saved");
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  const ds = snap.dataset;

  return (
    <div className="flex flex-col gap-6">
      <Card title="Evaluation order">
        <ol className="list-decimal space-y-1 pl-5 text-sm text-slate-300">
          <li>Private and local network addresses → DIRECT</li>
          <li>Iranian domains (geosite) → DIRECT</li>
          <li>Iranian IP ranges (geoip, IPv4 and IPv6) → DIRECT</li>
          <li>Your rules below, placed {snap.settings.rulePriority === "after_iran" ? "after" : "before"} the Iranian rules</li>
          <li>Everything else → PROXY</li>
        </ol>
        <div className="mt-4 max-w-xs">
          <Field label="Your rules are evaluated">
            <Select value={snap.settings.rulePriority} onChange={(e) => setPriority(e.target.value as "after_iran" | "before_iran")}>
              <option value="after_iran">After Iranian rules (default)</option>
              <option value="before_iran">Before Iranian rules</option>
            </Select>
          </Field>
        </div>
      </Card>

      <Card
        title={`Custom rules (${draft.length})`}
        actions={
          <>
            <Button variant="ghost" onClick={() => { setDraft([...draft, newRule()]); setDirty(true); }}>Add rule</Button>
            <Button variant="ghost" onClick={exportRules}>Export</Button>
            <Button variant="primary" onClick={save} disabled={!dirty || busy}>Save rules</Button>
          </>
        }
      >
        {draft.length === 0 ? (
          <p className="text-sm text-slate-500">No custom rules. Add one to force a domain, suffix, IP or range to DIRECT or PROXY.</p>
        ) : (
          <table className="w-full text-sm">
            <thead className="text-left text-xs uppercase tracking-wide text-slate-500">
              <tr>
                <th className="py-2">Type</th>
                <th>Value</th>
                <th>Action</th>
                <th>Enabled</th>
                <th className="text-right">Remove</th>
              </tr>
            </thead>
            <tbody>
              {draft.map((r, i) => (
                <tr key={i} className="border-t border-slate-800">
                  <td className="py-2 pr-2">
                    <Select value={r.kind} onChange={(e) => update(i, { kind: e.target.value as RuleKind })}>
                      {(Object.keys(KIND_LABEL) as RuleKind[]).map((k) => <option key={k} value={k}>{KIND_LABEL[k]}</option>)}
                    </Select>
                  </td>
                  <td className="pr-2">
                    <Input value={r.value} onChange={(e) => update(i, { value: e.target.value })} placeholder={r.kind === "cidr" ? "10.0.0.0/8" : "example.com"} />
                  </td>
                  <td className="pr-2">
                    <Select value={r.action} onChange={(e) => update(i, { action: e.target.value as RouteAction })}>
                      <option value="DIRECT">DIRECT</option>
                      <option value="PROXY">PROXY</option>
                    </Select>
                  </td>
                  <td><Toggle label="Enabled" checked={r.enabled} onChange={(v) => update(i, { enabled: v })} /></td>
                  <td className="text-right">
                    <Button variant="ghost" onClick={() => { setDraft(draft.filter((_, idx) => idx !== i)); setDirty(true); }}>Remove</Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {dirty && <p className="mt-3 text-xs text-amber-300">Unsaved changes.</p>}
        {running && <p className="mt-2 text-xs text-slate-500">Rules are applied when the tunnel starts. Reconnect after saving to apply them.</p>}
        {error && <div className="mt-3"><Notice tone="error">{error}</Notice></div>}
      </Card>

      <Card title="Import rules">
        <div className="flex flex-col gap-3">
          <Textarea rows={4} value={importText} onChange={(e) => setImportText(e.target.value)} placeholder='Paste a rules file: {"version":1,"rules":[...]} or an array of rules' />
          <div className="flex justify-end">
            <Button onClick={doImport} disabled={busy || !importText.trim()}>Import rules</Button>
          </div>
        </div>
      </Card>

      <Card title="Iranian rule-set" actions={<Button variant="primary" onClick={runUpdate} disabled={busy || running}>Update now</Button>}>
        <div className="grid grid-cols-1 gap-4 text-sm md:grid-cols-3">
          <div>
            <div className="text-xs uppercase text-slate-500">In use</div>
            <div className="mt-1 flex items-center gap-2">
              {ds.inUse ? <Badge tone={ds.inUse === "active" ? "green" : "amber"}>{ds.inUse}</Badge> : <Badge tone="red">none</Badge>}
            </div>
          </div>
          <div>
            <div className="text-xs uppercase text-slate-500">Last update</div>
            <div className="mt-1">{formatDate(ds.active?.updatedAt)}</div>
          </div>
          <div>
            <div className="text-xs uppercase text-slate-500">Fallback</div>
            <div className="mt-1">{ds.previous ? `previous set from ${formatDate(ds.previous.updatedAt)}` : "none yet"}</div>
          </div>
        </div>
        {!ds.inUse && <div className="mt-4"><Notice tone="warn">Connect is blocked until a rule-set is available. Click "Update now".</Notice></div>}
        {running && <p className="mt-3 text-xs text-slate-500">Updates are disabled while the tunnel runs; the new set is used on the next connect.</p>}
      </Card>
    </div>
  );
}
