import { useState } from "react";
import { api, errorText, type CustomRule, type RouteAction, type RuleKind } from "../api";
import type { PageProps } from "../types";
import { Input, Select, Textarea, Toggle, formatDate } from "../components/ui";

const card = "rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/5";
const btn = "rounded-lg px-3 py-1.5 text-[11px] font-semibold transition disabled:opacity-40";

function kindLabel(k: RuleKind, t: PageProps["t"]): string {
  switch (k) {
    case "domain": return t("ruleDomain");
    case "domain_suffix": return t("ruleSuffix");
    case "ip": return t("ruleIp");
    case "cidr": return t("ruleCidr");
    case "process_name": return t("ruleProgram");
  }
}

export function Rules({ snap, reload, toast, t }: PageProps) {
  const [draft, setDraft] = useState<CustomRule[]>(snap.rules);
  const [dirty, setDirty] = useState(false);
  const [adding, setAdding] = useState<{ kind: RuleKind; value: string; action: RouteAction }>({ kind: "domain_suffix", value: "", action: "DIRECT" });
  const [importText, setImportText] = useState("");
  const [busy, setBusy] = useState(false);
  const [lastSnapshot, setLastSnapshot] = useState(snap.rules);
  // Keep the draft in sync with saved rules until the user starts editing.
  if (!dirty && snap.rules !== lastSnapshot) {
    setLastSnapshot(snap.rules);
    setDraft(snap.rules);
  }
  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";
  const ds = snap.dataset;
  const priority = snap.settings.rulePriority;

  function addRow() {
    const value = adding.value.trim();
    if (!value) return;
    setDraft((d) => [...d, { id: "", kind: adding.kind, value, action: adding.action, enabled: true }]);
    setAdding({ ...adding, value: "" });
    setDirty(true);
  }

  async function save() {
    setBusy(true);
    try {
      await api.saveRules(draft);
      setDirty(false);
      toast(t("rulesApply"));
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
    }
  }

  async function doImport() {
    setBusy(true);
    try {
      const n = await api.importRules(importText);
      setImportText("");
      toast(`+${n}`);
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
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
      a.download = "routex-rules.json";
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  async function setPriority(v: "after_iran" | "before_iran") {
    try {
      await api.saveSettings({ ...snap.settings, rulePriority: v });
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  async function updateDataset() {
    setBusy(true);
    try {
      await api.updateDatasets();
      toast(t("datasetUpdate"));
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setBusy(false);
      await reload();
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <section className={card}>
        <h3 className="mb-2.5 text-sm font-semibold">{t("routingOrder")}</h3>
        <ol className="flex list-decimal flex-col gap-1.5 ps-5 text-[12px] text-slate-300">
          <li>{t("orderPrivate")}</li>
          <li>{t("orderIranDomain")}</li>
          <li>{t("orderIranIp")}</li>
          <li>{t("orderCustom")} ({priority === "after_iran" ? t("rulesAfter") : t("rulesBefore")})</li>
          <li>{t("orderRest")}</li>
        </ol>
        <div className="mt-3">
          <label className="mb-1 block text-[11px] text-slate-500">{t("priority")}</label>
          <Select value={priority} onChange={(e) => setPriority(e.target.value as "after_iran" | "before_iran")}>
            <option value="after_iran">{t("priorityAfter")}</option>
            <option value="before_iran">{t("priorityBefore")}</option>
          </Select>
        </div>
      </section>

      <section className={card}>
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-sm font-semibold">{t("customRules")} ({draft.length})</h3>
          <button onClick={exportRules} className={`${btn} bg-white/5 text-slate-300 ring-1 ring-white/10`}>{t("exportRules")}</button>
        </div>

        <div className="flex flex-col gap-2 rounded-xl bg-slate-950/60 p-3 ring-1 ring-white/5">
          <div className="grid grid-cols-2 gap-2">
            <Select value={adding.kind} onChange={(e) => setAdding({ ...adding, kind: e.target.value as RuleKind })}>
              {(["domain", "domain_suffix", "ip", "cidr", "process_name"] as RuleKind[]).map((k) => (
                <option key={k} value={k}>{kindLabel(k, t)}</option>
              ))}
            </Select>
            <Select value={adding.action} onChange={(e) => setAdding({ ...adding, action: e.target.value as RouteAction })}>
              <option value="DIRECT">{t("direct")}</option>
              <option value="PROXY">{t("proxy")}</option>
            </Select>
          </div>
          <Input dir="ltr" value={adding.value} onChange={(e) => setAdding({ ...adding, value: e.target.value })}
            placeholder={adding.kind === "process_name" ? "chrome.exe" : adding.kind === "cidr" ? "10.0.0.0/8" : "example.com"} />
          <button onClick={addRow} disabled={!adding.value.trim()} className={`${btn} self-end bg-white/10 px-4 py-2 text-slate-100`}>{t("addRule")}</button>
        </div>

        {draft.length === 0 ? (
          <p className="mt-3 text-xs text-slate-500">{t("rulesEmpty")}</p>
        ) : (
          <ul className="mt-3 flex flex-col gap-2">
            {draft.map((r, i) => (
              <li key={i} className="flex items-center gap-2 rounded-xl bg-slate-950/60 p-2.5 ring-1 ring-white/5">
                <div className="min-w-0 flex-1">
                  <div className="truncate font-mono text-xs" dir="ltr">{r.value}</div>
                  <div className="text-[10px] text-slate-500">{kindLabel(r.kind, t)} · {r.action === "DIRECT" ? t("direct") : t("proxy")}</div>
                </div>
                <Toggle label="enabled" checked={r.enabled} onChange={(v) => { setDraft(draft.map((x, idx) => (idx === i ? { ...x, enabled: v } : x))); setDirty(true); }} />
                <button onClick={() => { setDraft(draft.filter((_, idx) => idx !== i)); setDirty(true); }} className="text-[11px] text-rose-300">{t("remove")}</button>
              </li>
            ))}
          </ul>
        )}
        <div className="mt-3 flex items-center justify-between">
          <span className="text-[11px] text-amber-300">{dirty ? t("rulesUnsaved") : ""}</span>
          <button onClick={save} disabled={!dirty || busy} className={`${btn} bg-emerald-500 px-4 py-2 text-slate-950`}>{t("saveRules")}</button>
        </div>
      </section>

      <section className={card}>
        <h3 className="mb-2 text-sm font-semibold">{t("rulesImport")}</h3>
        <Textarea rows={3} value={importText} onChange={(e) => setImportText(e.target.value)} placeholder='{"version":1,"rules":[...]}' />
        <div className="mt-2 flex justify-end">
          <button onClick={doImport} disabled={busy || !importText.trim()} className={`${btn} bg-white/10 px-4 py-2 text-slate-100`}>{t("rulesImportBtn")}</button>
        </div>
      </section>

      <section className={card}>
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-sm font-semibold">{t("dataset")}</h3>
          <button onClick={updateDataset} disabled={busy || running} className={`${btn} bg-emerald-500 px-3 py-2 text-slate-950`}>{t("datasetUpdate")}</button>
        </div>
        <div className="grid grid-cols-3 gap-2 text-[11px]">
          <div><div className="text-slate-500">{t("datasetUse")}</div><div className="mt-0.5 text-slate-200">{ds.inUse ?? t("datasetNone")}</div></div>
          <div><div className="text-slate-500">{t("datasetUpdated")}</div><div className="mt-0.5 text-slate-200">{formatDate(ds.active?.updatedAt)}</div></div>
          <div><div className="text-slate-500">{t("datasetFallback")}</div><div className="mt-0.5 text-slate-200">{ds.previous ? formatDate(ds.previous.updatedAt) : t("datasetNone")}</div></div>
        </div>
        {!ds.inUse && <p className="mt-3 text-[11px] text-amber-300">{t("datasetMissing")}</p>}
      </section>
    </div>
  );
}
