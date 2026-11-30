import { useEffect, useState } from "react";
import { Smartphone, X } from "lucide-react";
import type { RemoteStatus } from "../lib/ipc-contract";
import { call, errorText, on } from "../lib/ipc";
import { formatDateTime } from "../lib/format";
import { useT } from "../i18n";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { Button, IconButton, Section, Switch, cx } from "./ui";

/** QR üretimi: `qrcode` paketi (canvas → data URL). QR yalnızca adresi taşır; eşleşme ekrandaki 6 haneli kodla. */
async function qrDataUrl(text: string): Promise<string> {
  const QR = await import("qrcode");
  return QR.toDataURL(text, { margin: 1, width: 220, errorCorrectionLevel: "M" });
}

/** Ayarlar › Telefondan bağlan: servis anahtarı, QR, süren eşleşme kodu, eşleşmiş cihazlar. */
export function RemoteSection() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const settings = useAppStore((s) => s.state?.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [qr, setQr] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [left, setLeft] = useState(0);

  const refresh = async () => {
    try {
      const st = await call("remote_status", {});
      setStatus(st);
      setQr(st.url && st.enabled ? await qrDataUrl(st.url) : null);
      setLeft(st.pair_code?.expires_in ?? 0);
      setErr(null);
    } catch (e) {
      setErr(errorText(e));
    }
  };
  useEffect(() => { void refresh(); }, [settings?.remote_enabled, settings?.remote_port]);
  useEffect(() => {
    if (!settings?.remote_enabled) return;
    const id = setTimeout(() => void refresh(), 800);
    return () => clearTimeout(id);
  }, [settings?.remote_enabled]);
  // Eşleşme isteği ve cihaz değişiklikleri anında yansısın
  useEffect(() => {
    const offs: Array<() => void> = [];
    void on("remote-pair", () => void refresh()).then((u) => offs.push(u));
    void on("remote-devices-changed", () => void refresh()).then((u) => offs.push(u));
    return () => offs.forEach((f) => f());
  }, []);
  useEffect(() => {
    if (left <= 0) return;
    const id = setInterval(() => setLeft((v) => (v <= 1 ? 0 : v - 1)), 1000);
    return () => clearInterval(id);
  }, [left > 0]);

  if (!settings) return null;
  const code = status?.pair_code && left > 0 ? status.pair_code : null;
  return (
    <Section title={t("settings.remote")} desc={t("settings.remote.desc")}>
      <Switch label={t("settings.remote.enable")} hint={t("settings.remote.enableHint")} checked={settings.remote_enabled} onChange={(v) => void updateSettings({ remote_enabled: v })} />
      {settings.remote_enabled && (
        <>
          {code && (
            <div className="my-2 rounded-[10px] border border-accent/40 bg-accent-soft px-4 py-3" role="status" aria-live="polite">
              <div className="text-[12px] text-ink-2">{t("settings.remote.pairPrompt", { name: code.name })}</div>
              <div className="mt-1 font-mono text-[34px] font-semibold tracking-[0.3em] text-ink">{code.code.slice(0, 3)} {code.code.slice(3)}</div>
              <div className="text-[11.5px] text-ink-3">{t("settings.remote.pairExpires", { s: left })}</div>
            </div>
          )}
          <div className="flex flex-col gap-3 py-2 sm:flex-row sm:items-start">
            <div className={cx("flex h-[236px] w-[236px] shrink-0 items-center justify-center rounded-[10px] border border-line bg-white", !qr && "text-[12px] text-ink-3")}>
              {qr ? <img src={qr} alt={t("settings.remote.qrAlt")} width={220} height={220} /> : status?.running ? t("settings.remote.noIp") : t("settings.remote.starting")}
            </div>
            <div className="min-w-0 flex-1 text-[12.5px] text-ink-2">
              <ol className="list-decimal space-y-1 pl-4">
                <li>{t("settings.remote.step1")}</li>
                <li>{t("settings.remote.step2")}</li>
                <li>{t("settings.remote.step3")}</li>
                <li>{t("settings.remote.step4")}</li>
              </ol>
              {status?.url && <p className="mt-3 break-all font-mono text-[11.5px] text-ink-3">{status.url}</p>}
              {status && status.ips.length > 1 && <p className="mt-1 text-[11px] text-ink-3">{t("settings.remote.otherIps", { ips: status.ips.slice(1).join(", ") })}</p>}
              <p className="mt-2 inline-flex items-center gap-1 text-[11.5px] text-ink-3"><Smartphone size={12} />{status?.running ? t("settings.remote.running", { port: status.port }) : t("settings.remote.stopped")}</p>
              <p className="mt-3 text-[11px] text-warn">{t("settings.remote.securityNote")}</p>
              {err && <p className="mt-2 text-[11.5px] text-err">{err}</p>}
            </div>
          </div>
          <div className="py-2">
            <div className="mb-1 flex items-center justify-between">
              <span className="text-[13px] text-ink">{t("settings.remote.devices")}</span>
              {!!status?.devices.length && <Button size="sm" variant="ghost" onClick={async () => { try { setStatus(await call("remote_revoke_device", { device_id: null })); } catch (e) { setErr(errorText(e)); } }}>{t("settings.remote.revokeAll")}</Button>}
            </div>
            {!status?.devices.length && <p className="text-[12px] text-ink-3">{t("settings.remote.noDevices")}</p>}
            {status?.devices.map((d) => (
              <div key={d.id} className="flex items-center gap-2 border-t border-line-2 py-1.5 text-[12.5px]">
                <Smartphone size={13} className="text-ink-3" />
                <span className="min-w-0 flex-1 truncate text-ink">{d.name}</span>
                <span className="text-[11px] text-ink-3">{formatDateTime(d.created_at, lang)}</span>
                <IconButton aria-label={t("settings.remote.revoke")} title={t("settings.remote.revoke")} className="hover:text-err" onClick={async () => { try { setStatus(await call("remote_revoke_device", { device_id: d.id })); } catch (e) { setErr(errorText(e)); } }}><X size={13} /></IconButton>
              </div>
            ))}
          </div>
        </>
      )}
    </Section>
  );
}
