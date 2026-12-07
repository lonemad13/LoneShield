import { useState } from "react";
import { api, errorText, type Settings } from "../api";
import type { PageProps } from "../types";
import { Button, Card, Field, Input, Select, Toggle } from "../components/ui";

export function DnsSettings({ snap, reload, toast }: PageProps) {
  const [s, setS] = useState<Settings>(snap.settings);
  const [saving, setSaving] = useState(false);
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setS((x) => ({ ...x, [k]: v }));
  const dirty = JSON.stringify(s) !== JSON.stringify(snap.settings);

  async function save() {
    setSaving(true);
    try {
      await api.saveSettings(s);
      toast("DNS settings saved. They apply on the next connect.");
      await reload();
    } catch (e) {
      toast(errorText(e), "err");
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <Card title="How DNS is routed">
        <ul className="list-disc space-y-1 pl-5 text-sm text-slate-300">
          <li>Iranian domains are resolved by the <b>direct</b> resolver, over your normal connection.</li>
          <li>All other domains are resolved by the <b>proxy</b> resolver, through the tunnel, so queries do not leak to your ISP.</li>
          <li>While connected, all port 53 traffic is captured by the tunnel, so the system resolver cannot bypass it.</li>
          <li>Resolver addresses must be IP literals. A hostname would need a bootstrap resolver, which would itself leak.</li>
        </ul>
      </Card>

      <Card title="Resolvers" actions={<Button variant="primary" onClick={save} disabled={!dirty || saving}>{saving ? "Saving…" : "Save"}</Button>}>
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          <Field label="Direct resolver (Iranian domains)" hint="Plain UDP to this IP, sent on the physical network.">
            <Input value={s.directDns} onChange={(e) => set("directDns", e.target.value)} placeholder="223.5.5.5" />
          </Field>
          <Field label="Proxy resolver (other domains)" hint="Reached through the proxy. Use a public resolver IP.">
            <Input value={s.proxyDns} onChange={(e) => set("proxyDns", e.target.value)} placeholder="1.1.1.1" />
          </Field>
          <Field label="Proxy resolver transport">
            <Select value={s.proxyDnsType} onChange={(e) => set("proxyDnsType", e.target.value as Settings["proxyDnsType"])}>
              <option value="tls">DNS-over-TLS (port 853)</option>
              <option value="udp">Plain UDP (port 53)</option>
            </Select>
          </Field>
          <Field label="IPv6">
            <div className="flex items-center gap-3 pt-1">
              <Toggle label="IPv6 enabled" checked={s.ipv6} onChange={(v) => set("ipv6", v)} />
              <span className="text-sm text-slate-400">{s.ipv6 ? "IPv4 and IPv6" : "IPv4 only (IPv6 is not tunnelled)"}</span>
            </div>
          </Field>
        </div>
        <p className="mt-4 text-xs text-slate-500">DNS answers are cached by sing-box in its cache file, so they survive a reconnect.</p>
      </Card>
    </div>
  );
}
