import { useState } from "react";
import { api, errorText, type Settings as SettingsT } from "../api";
import type { PageProps } from "../types";
import { Badge, Button, Card, Field, Input, Select, Toggle, formatDate } from "../components/ui";

export function Settings({ snap, reload, toast }: PageProps) {
  const [s, setS] = useState<SettingsT>(snap.settings);
  const [saving, setSaving] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [version, setVersion] = useState<string | null>(null);
  const [versionError, setVersionError] = useState<string | null>(null);
  const set = <K extends keyof SettingsT>(k: K, v: SettingsT[K]) => setS((x) => ({ ...x, [k]: v }));
  const dirty = JSON.stringify(s) !== JSON.stringify(snap.settings);
  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";

  async function save() {
    setSaving(true);
    try {
      await api.saveSettings(s);
      toast("Settings saved");
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setSaving(false);
    }
  }

  async function checkBinary() {
    setVersionError(null);
    setVersion(null);
    try {
      // Save first so the check uses the path in the form.
      await api.saveSettings(s);
      setVersion(await api.checkSingbox());
      await reload();
    } catch (e) {
      setVersionError(errorText(e));
    }
  }

  async function updateNow() {
    setUpdating(true);
    try {
      await api.updateDatasets();
      toast("Rule-sets updated");
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setUpdating(false);
      await reload();
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <Card title="System" >
        <div className="grid grid-cols-1 gap-4 text-sm md:grid-cols-2">
          <div>
            <div className="text-xs uppercase text-slate-500">Administrator</div>
            <div className="mt-1">{snap.elevated ? <Badge tone="green">yes</Badge> : <Badge tone="red">no: TUN mode unavailable</Badge>}</div>
          </div>
          <div>
            <div className="text-xs uppercase text-slate-500">sing-box</div>
            <div className="mt-1 break-all font-mono text-xs text-slate-400">{snap.singboxPath ?? "not found"}</div>
          </div>
        </div>
      </Card>

      <Card title="sing-box core" actions={<Button variant="primary" onClick={save} disabled={!dirty || saving}>{saving ? "Saving…" : "Save"}</Button>}>
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          <div className="md:col-span-2">
            <Field label="sing-box.exe path" hint="Leave empty to use the copy in the app folder or the one bundled with the installer. Version 1.14.x is expected.">
              <div className="flex gap-2">
                <Input value={s.singboxPath} onChange={(e) => set("singboxPath", e.target.value)} placeholder="C:\tools\sing-box\sing-box.exe" />
                <Button onClick={checkBinary}>Check</Button>
              </div>
            </Field>
            {version && <p className="mt-2 text-xs text-emerald-300">{version}</p>}
            {versionError && <p className="mt-2 text-xs text-rose-300">{versionError}</p>}
          </div>
          <Field label="Log level">
            <Select value={s.logLevel} onChange={(e) => set("logLevel", e.target.value)}>
              {["trace", "debug", "info", "warn", "error"].map((l) => <option key={l} value={l}>{l}</option>)}
            </Select>
          </Field>
          <Field label="TUN MTU" hint="1280 to 9000">
            <Input type="number" value={s.mtu} onChange={(e) => set("mtu", Number(e.target.value))} />
          </Field>
        </div>
      </Card>

      <Card title="Iranian rule-set source">
        <div className="flex flex-col gap-4">
          <Field label="GeoIP URL (Iran)"><Input value={s.geoipUrl} onChange={(e) => set("geoipUrl", e.target.value)} /></Field>
          <Field label="Geosite URL (Iran domains)"><Input value={s.geositeUrl} onChange={(e) => set("geositeUrl", e.target.value)} /></Field>
          <div className="flex items-center justify-between gap-4 rounded-lg border border-slate-800 p-4">
            <div>
              <div className="text-sm font-medium">Update automatically once a day</div>
              <div className="text-xs text-slate-500">Last update: {formatDate(snap.dataset.active?.updatedAt)}. A failed update keeps the current set.</div>
            </div>
            <Toggle label="Automatic dataset update" checked={s.autoUpdateDatasets} onChange={(v) => set("autoUpdateDatasets", v)} />
          </div>
          <div className="flex justify-end">
            <Button onClick={updateNow} disabled={updating || running}>{updating ? "Updating…" : "Update datasets now"}</Button>
          </div>
        </div>
      </Card>
    </div>
  );
}
