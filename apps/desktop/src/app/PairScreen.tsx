import { useEffect, useRef, useState } from "react";
import { Smartphone } from "lucide-react";
import { errorText, pairComplete, pairStart, remoteDeviceName } from "../lib/ipc";
import { useT } from "../i18n";
import { Button, Spinner } from "../components/ui";

/**
 * Telefon eşleşme ekranı: sayfa açılınca bilgisayara eşleşme isteği gider, Mac ekranında 6 haneli kod belirir;
 * kullanıcı kodu buraya yazar. Doğruysa cihaz anahtarı saklanır ve uygulama açılır.
 */
export function PairScreen() {
  const t = useT();
  const [name, setName] = useState(remoteDeviceName());
  const [code, setCode] = useState("");
  const [state, setState] = useState<"starting" | "waiting" | "sending" | "error" | "expired">("starting");
  const [err, setErr] = useState<string | null>(null);
  const [left, setLeft] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const start = async () => {
    setState("starting");
    setErr(null);
    setCode("");
    try {
      const r = await pairStart(name);
      setLeft(r.expires_in);
      setState("waiting");
      setTimeout(() => inputRef.current?.focus(), 50);
    } catch (e) {
      setErr(errorText(e));
      setState("error");
    }
  };
  useEffect(() => { void start(); /* eslint-disable-next-line react-hooks/exhaustive-deps */ }, []);
  useEffect(() => {
    if (state !== "waiting" || left <= 0) return;
    const id = setInterval(() => setLeft((v) => { if (v <= 1) { setState("expired"); return 0; } return v - 1; }), 1000);
    return () => clearInterval(id);
  }, [state, left > 0]);

  const submit = async () => {
    const c = code.replace(/\D/g, "");
    if (c.length !== 6) return;
    setState("sending");
    setErr(null);
    try {
      await pairComplete(c, name);
      window.location.reload();
    } catch (e) {
      const msg = errorText(e);
      setErr(msg);
      setState(/süresi doldu|başlatılmadı|5 yanlış/.test(msg) ? "expired" : "waiting");
      setCode("");
      inputRef.current?.focus();
    }
  };

  return (
    <div className="flex h-full flex-col items-center justify-center bg-bg px-5 py-6 text-center">
      <div className="w-full max-w-[400px] rounded-[22px] border border-line bg-surface px-6 py-7 shadow-pop anim-sheet-up">
        <span className="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-[18px] bg-accent-soft text-accent"><Smartphone size={28} /></span>
        <h1 className="font-display text-[22px] font-semibold tracking-[-0.02em] text-ink">{t("pair.title")}</h1>
        <p className="mx-auto mt-1.5 max-w-[34ch] text-[13.5px] leading-snug text-ink-2">{t("pair.hint")}</p>
        <label className="mt-6 block text-left text-[12px] font-medium text-ink-3">
          {t("pair.deviceName")}
          <input value={name} onChange={(e) => setName(e.target.value.slice(0, 40))} className="mt-1.5 h-11 w-full rounded-[12px] border border-line bg-surface-2 px-3.5 text-[16px] text-ink outline-none focus:border-accent/50 focus:bg-surface focus:shadow-[0_0_0_4px_var(--accent-soft)]" />
        </label>
        <label className="mt-4 block text-left text-[12px] font-medium text-ink-3">
          {t("pair.code")}
          <input
            ref={inputRef}
            value={code}
            onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
            onKeyDown={(e) => { if (e.key === "Enter") void submit(); }}
            inputMode="numeric"
            autoComplete="one-time-code"
            placeholder="000000"
            disabled={state !== "waiting"}
            className="font-display mt-1.5 h-16 w-full rounded-[14px] border border-line bg-surface-2 px-3 text-center text-[34px] font-semibold tracking-[0.3em] text-ink outline-none focus:border-accent/50 focus:bg-surface focus:shadow-[0_0_0_4px_var(--accent-soft)] disabled:opacity-50"
          />
        </label>
        <div className="mt-5 flex flex-col items-center gap-2">
          {state === "starting" || state === "sending" ? (
            <span className="inline-flex h-10 items-center gap-2 text-[13.5px] text-ink-2"><Spinner /> {state === "starting" ? t("pair.starting") : t("pair.sending")}</span>
          ) : state === "expired" || state === "error" ? (
            <Button variant="primary" className="w-full" onClick={() => void start()}>{t("pair.retry")}</Button>
          ) : (
            <>
              <Button variant="primary" className="w-full" disabled={code.length !== 6} onClick={() => void submit()}>{t("pair.submit")}</Button>
              <span className="text-[12.5px] tabular-nums text-ink-3">{t("pair.expires", { s: left })}</span>
            </>
          )}
        </div>
        {err && <p className="mt-3 text-[13px] text-err">{err}</p>}
      </div>
      <p className="mt-6 max-w-[360px] text-[12px] leading-snug text-ink-3">{t("pair.privacy")}</p>
    </div>
  );
}
