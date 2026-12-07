import { useState } from "react";
import { api, errorText, type Settings as SettingsT, type UpdateInfo } from "../api";
import type { PageProps } from "../types";
import { Input, Select, Toggle, formatDate } from "../components/ui";

const card = "rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/5";
const btn = "rounded-lg px-3 py-1.5 text-[11px] font-semibold transition disabled:opacity-40";

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 py-2.5">
      <div className="min-w-0">
        <div className="text-sm text-slate-200">{label}</div>
        {hint && <div className="text-[11px] leading-relaxed text-slate-500">{hint}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export function Settings({ snap, reload, toast, t }: PageProps) {
  const [s, setS] = useState<SettingsT>(snap.settings);
  const [saving, setSaving] = useState(false);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const [version, setVersion] = useState<string | null>(null);
  const running = snap.tunnel.state === "connected" || snap.tunnel.state === "starting";
  const set = <K extends keyof SettingsT>(k: K, v: SettingsT[K]) => setS((x) => ({ ...x, [k]: v }));
  const dirty = JSON.stringify(s) !== JSON.stringify(snap.settings);

  async function save(next: SettingsT = s) {
    setSaving(true);
    try {
      await api.saveSettings(next);
      toast(t("settingsSaved"));
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
      setS(snap.settings);
    } finally {
      setSaving(false);
    }
  }

  // Toggles save immediately so the feature takes effect without a separate Save step.
  async function instantToggle(key: "killSwitch" | "autostart", value: boolean) {
    const next: SettingsT = { ...snap.settings, [key]: value };
    setS(next);
    await save(next);
  }

  async function checkUpdate() {
    setChecking(true);
    try {
      setUpdate(await api.checkUpdate());
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setChecking(false);
    }
  }

  async function checkBin() {
    try {
      await save();
      setVersion(await api.checkSingbox());
    } catch (e) {
      toast(errorText(e), "err");
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <section className={card}>
        <h3 className="text-[11px] font-semibold uppercase tracking-widest text-slate-500">{t("section_general")}</h3>
        <div className="divide-y divide-white/5">
          <Row label={t("killSwitch")} hint={t("killSwitchHint")}>
            <Toggle label={t("killSwitch")} checked={snap.settings.killSwitch} onChange={(v) => instantToggle("killSwitch", v)} />
          </Row>
          {(snap.killSwitchActive || snap.settings.killSwitch || snap.tunnel.killSwitchError) && (
            <div className={`-mt-1 mb-2 rounded-xl px-3 py-2 text-[11px] ring-1 ${
              snap.tunnel.killSwitchError ? "bg-rose-500/10 text-rose-200 ring-rose-500/25"
              : snap.killSwitchActive ? "bg-emerald-500/10 text-emerald-200 ring-emerald-500/25"
              : "bg-amber-500/10 text-amber-200 ring-amber-500/25"}`}>
              {snap.tunnel.killSwitchError ? `${t("ksFailed")} ${snap.tunnel.killSwitchError}` : snap.killSwitchActive ? t("ksActive") : t("ksArmed")}
            </div>
          )}
          <Row label={t("autostart")} hint={t("autostartHint")}>
            <Toggle label={t("autostart")} checked={snap.autostart} onChange={(v) => instantToggle("autostart", v)} />
          </Row>
          <Row label={t("language")}>
            <div className="flex rounded-xl bg-slate-950 p-1 ring-1 ring-white/10">
              {(["en", "fa"] as const).map((l) => {
                const on = snap.settings.language === l;
                return (
                  <button
                    key={l}
                    onClick={() => !on && void save({ ...snap.settings, language: l })}
                    className={`rounded-lg px-3 py-1.5 text-xs font-semibold transition ${on ? "bg-emerald-500 text-slate-950 shadow-lg shadow-emerald-900/40" : "text-slate-400 hover:text-slate-200"}`}
                  >
                    {l === "en" ? t("langEn") : t("langFa")}
                  </button>
                );
              })}
            </div>
          </Row>
        </div>
        {snap.killSwitchActive && (
          <div className="mt-2 flex items-center justify-between rounded-xl bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
            <span>{t("killSwitchLocked")}</span>
            <button onClick={async () => { try { await api.unlockNetwork(); toast(t("unlocked")); await reload(); } catch (e) { toast(errorText(e), "err"); } }}
              className={`${btn} bg-rose-500 px-3 py-1.5 text-white`}>{t("unlockNetwork")}</button>
          </div>
        )}
      </section>

      <section className={card}>
        <h3 className="mb-1 text-[11px] font-semibold uppercase tracking-widest text-slate-500">{t("settingsDns")}</h3>
        <div className="flex flex-col gap-2.5 pt-2">
          <label className="text-[11px] text-slate-500">{t("directDns")}</label>
          <Input dir="ltr" value={s.directDns} onChange={(e) => set("directDns", e.target.value)} placeholder="223.5.5.5" />
          <label className="text-[11px] text-slate-500">{t("proxyDns")}</label>
          <Input dir="ltr" value={s.proxyDns} onChange={(e) => set("proxyDns", e.target.value)} placeholder="1.1.1.1" />
          <label className="text-[11px] text-slate-500">{t("proxyDnsType")}</label>
          <Select value={s.proxyDnsType} onChange={(e) => set("proxyDnsType", e.target.value as SettingsT["proxyDnsType"])}>
            <option value="tls">DNS-over-TLS (853)</option>
            <option value="udp">UDP (53)</option>
          </Select>
          <Row label={t("ipv6")} hint={s.ipv6 ? t("ipv6On") : t("ipv6Off")}>
            <Toggle label={t("ipv6")} checked={s.ipv6} onChange={(v) => set("ipv6", v)} />
          </Row>
          <p className="text-[11px] text-slate-500">{t("dnsNote")}</p>
        </div>
      </section>

      <section className={card}>
        <h3 className="mb-1 text-[11px] font-semibold uppercase tracking-widest text-slate-500">sing-box</h3>
        <div className="flex flex-col gap-2.5 pt-2">
          <label className="text-[11px] text-slate-500">{t("singboxPath")}</label>
          <div className="flex gap-2">
            <Input dir="ltr" value={s.singboxPath} onChange={(e) => set("singboxPath", e.target.value)} placeholder="C:\\…\\sing-box.exe" />
            <button onClick={checkBin} className={`${btn} shrink-0 bg-white/10 px-3 text-slate-100`}>{t("checkBtn")}</button>
          </div>
          <p className="text-[11px] text-slate-500">{t("singboxHint")}</p>
          {version && <p className="text-[11px] text-emerald-300" dir="ltr">{version}</p>}
          <div className="grid grid-cols-2 gap-2.5">
            <div>
              <label className="mb-1 block text-[11px] text-slate-500">{t("logLevel")}</label>
              <Select value={s.logLevel} onChange={(e) => set("logLevel", e.target.value)}>
                {["trace", "debug", "info", "warn", "error"].map((l) => <option key={l} value={l}>{l}</option>)}
              </Select>
            </div>
            <div>
              <label className="mb-1 block text-[11px] text-slate-500">{t("mtu")}</label>
              <Input type="number" dir="ltr" value={s.mtu} onChange={(e) => set("mtu", Number(e.target.value))} />
            </div>
          </div>
        </div>
      </section>

      <section className={card}>
        <h3 className="mb-1 text-[11px] font-semibold uppercase tracking-widest text-slate-500">{t("datasetUrls")}</h3>
        <div className="flex flex-col gap-2.5 pt-2">
          <Input dir="ltr" value={s.geoipUrl} onChange={(e) => set("geoipUrl", e.target.value)} placeholder={t("geoipUrl")} />
          <Input dir="ltr" value={s.geositeUrl} onChange={(e) => set("geositeUrl", e.target.value)} placeholder={t("geositeUrl")} />
          <Row label={t("autoDataset")} hint={formatDate(snap.dataset.active?.updatedAt)}>
            <Toggle label={t("autoDataset")} checked={s.autoUpdateDatasets} onChange={(v) => set("autoUpdateDatasets", v)} />
          </Row>
        </div>
      </section>

      {dirty && (
        <button onClick={() => save()} disabled={saving || running} className={`${btn} w-full bg-emerald-500 py-3 text-sm text-slate-950`}>{t("saveBtn")}</button>
      )}

      <section className={card}>
        <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-widest text-slate-500">{t("section_update")}</h3>
        <div className="flex items-center justify-between gap-3">
          <div className="text-xs text-slate-400">
            {t("version")}: <span className="font-mono text-slate-200" dir="ltr">{snap.appVersion}</span>
            {update && (
              <div className={`mt-1 text-[11px] ${update.updateAvailable ? "text-amber-300" : "text-emerald-300"}`}>
                {update.updateAvailable ? `${t("updateAvailable")}: ${update.latest}` : t("upToDate")}
              </div>
            )}
          </div>
          <button onClick={checkUpdate} disabled={checking} className={`${btn} bg-white/10 px-3 py-2 text-slate-100`}>{checking ? "…" : t("checkUpdate")}</button>
        </div>
        {update?.updateAvailable && (
          <a href={update.url} target="_blank" rel="noreferrer" className="mt-3 block text-center text-xs text-emerald-300 underline">{t("openRelease")}</a>
        )}
        <p className="mt-3 text-[11px] text-slate-500">{snap.elevated ? t("adminYes") : t("adminNo")}</p>
      </section>
    </div>
  );
}
