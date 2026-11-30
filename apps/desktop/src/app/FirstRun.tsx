import { useState } from "react";
import { Check, Download, FolderPlus, ShieldCheck, Sparkles, Trash2 } from "lucide-react";
import { call, errorText, pickDirectory } from "../lib/ipc";
import { basename, tildePath } from "../lib/text";
import { formatBytes } from "../lib/format";
import { useT } from "../i18n";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { Button, IconButton, Spinner, cx } from "../components/ui";
import { ProgressBar } from "../components/ProgressBar";

/** İlk kurulum: (1) klasör seç → (2) AI modelleri (indir / atla) → (3) macOS izin notu → Başla. */
export function FirstRun() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const setFirstRunActive = useUiStore((s) => s.setFirstRunActive);
  const focusSearch = useUiStore((s) => s.focusSearch);
  const state = useAppStore((s) => s.state);
  const refresh = useAppStore((s) => s.refresh);
  const downloadModels = useAppStore((s) => s.downloadModels);
  const modelsProgress = useAppStore((s) => s.modelsProgress);
  const modelsDownloading = useAppStore((s) => s.modelsDownloading);
  const [step, setStep] = useState(0);
  const [busy, setBusy] = useState(false);
  const [skipped, setSkipped] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const roots = state?.roots ?? [];
  const models = state?.models ?? [];
  const totalBytes = models.reduce((a, m) => a + m.size_mb, 0) * 1024 * 1024;
  const profile = state ? (state.profile === "klasik" ? "lite" : state.profile) : "lite";
  const ready = state?.models_ready ?? false;
  const downloaded = Object.values(modelsProgress).reduce((a, p) => a + p.downloaded, 0);
  const overall = modelsDownloading ? Math.min(1, downloaded / totalBytes) : null;

  const steps = [t("firstRun.step1.title"), t("firstRun.step2.title"), t("firstRun.step3.title")];

  async function addRoot() {
    setBusy(true);
    setErr(null);
    try {
      const path = await pickDirectory(t("firstRun.step1.add"));
      if (path) { await call("add_root", { path }); await refresh(); }
    } catch (e) { setErr(errorText(e)); } finally { setBusy(false); }
  }
  async function removeRoot(id: number) {
    setBusy(true);
    try { await call("remove_root", { root_id: id }); await refresh(); } catch (e) { setErr(errorText(e)); } finally { setBusy(false); }
  }
  function finish() {
    setFirstRunActive(false);
    void refresh();
    focusSearch();
  }

  const canNext = step === 0 ? roots.length > 0 : step === 1 ? ready || skipped : true;

  return (
    <div className="flex h-full items-center justify-center bg-bg p-6">
      <div className="w-full max-w-[560px] anim-fade-in">
        <div className="mb-6 text-center">
          <div className="mx-auto mb-3 flex h-12 w-12 items-center justify-center rounded-[14px] bg-accent text-accent-fg shadow-pop"><Sparkles size={22} /></div>
          <h1 className="text-[22px] font-semibold tracking-[-0.02em] text-ink">{t("firstRun.welcome")}</h1>
          <p className="mt-1 text-[13px] text-ink-2">{t("firstRun.tagline")}</p>
        </div>

        <ol className="mb-4 flex items-center gap-2" aria-label={t("firstRun.stepOf", { i: step + 1, n: 3 })}>
          {steps.map((label, i) => (
            <li key={label} className="flex flex-1 items-center gap-2">
              <span className={cx("flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold", i < step ? "bg-ok text-white" : i === step ? "bg-accent text-accent-fg" : "bg-line text-ink-3")} aria-current={i === step ? "step" : undefined}>
                {i < step ? <Check size={12} strokeWidth={3} /> : i + 1}
              </span>
              <span className={cx("truncate text-[12px]", i === step ? "font-medium text-ink" : "text-ink-3")}>{label}</span>
              {i < steps.length - 1 && <span className="h-px flex-1 bg-line" aria-hidden />}
            </li>
          ))}
        </ol>

        <div className="rounded-[12px] border border-line bg-surface p-5 shadow-[0_1px_2px_rgba(0,0,0,0.04)]">
          {step === 0 && (
            <>
              <h2 className="text-[15px] font-semibold text-ink">{t("firstRun.step1.title")}</h2>
              <p className="mt-1 text-[12.5px] text-ink-2">{t("firstRun.step1.desc")}</p>
              <ul className="mt-3 divide-y divide-line-2 rounded-[8px] border border-line-2 bg-surface-2">
                {roots.length === 0 && <li className="px-3 py-3 text-[12.5px] text-ink-3">{t("sidebar.noRoots")}</li>}
                {roots.map((r) => (
                  <li key={r.id} className="flex items-center justify-between gap-3 px-3 py-2">
                    <span className="min-w-0">
                      <span className="block truncate text-[13px] text-ink">{basename(r.path)}</span>
                      <span className="block truncate text-[11px] text-ink-3">{tildePath(r.path)}</span>
                    </span>
                    <IconButton onClick={() => void removeRoot(r.id)} disabled={busy} aria-label={t("common.remove")} title={t("common.remove")}><Trash2 size={13} /></IconButton>
                  </li>
                ))}
              </ul>
              <Button className="mt-3" onClick={addRoot} disabled={busy}>{busy ? <Spinner /> : <FolderPlus size={14} />}{t("firstRun.step1.add")}</Button>
            </>
          )}

          {step === 1 && (
            <>
              <h2 className="text-[15px] font-semibold text-ink">{t("firstRun.step2.title")}</h2>
              <p className="mt-1 text-[12.5px] text-ink-2">{t("firstRun.step2.desc")}</p>
              <div className="mt-3 rounded-[8px] border border-line-2 bg-surface-2 px-3 py-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[13px] font-medium text-ink">{t(`profile.${profile}` as "profile.lite")} <span className="font-normal text-ink-3">· {formatBytes(totalBytes, lang)}</span></span>
                  {ready ? (
                    <span className="inline-flex items-center gap-1 text-[12px] text-ok"><Check size={13} />{t("firstRun.step2.ready")}</span>
                  ) : !skipped && (
                    <span className="flex gap-1.5">
                      <Button size="sm" onClick={() => setSkipped(true)} disabled={modelsDownloading}>{t("firstRun.step2.skip")}</Button>
                      <Button size="sm" variant="primary" onClick={() => void downloadModels()} disabled={modelsDownloading}>
                        {modelsDownloading ? <Spinner className="text-accent-fg" /> : <Download size={12} />}{t("firstRun.step2.download")}
                      </Button>
                    </span>
                  )}
                </div>
                <ul className="mt-2 space-y-1.5">
                  {models.map((m) => {
                    const mp = modelsProgress[m.id];
                    const v = mp ? (mp.total ? mp.downloaded / mp.total : null) : m.status === "Ok" ? 1 : 0;
                    return (
                      <li key={m.id} className="text-[11.5px]">
                        <div className="flex justify-between text-ink-2"><span className="font-mono">{m.id}</span><span className="tabular-nums text-ink-3">{mp && !mp.done ? `${formatBytes(mp.downloaded, lang)} / ` : ""}{formatBytes(m.size_mb * 1024 * 1024, lang)}</span></div>
                        <ProgressBar value={v} className="mt-1" height={3} />
                      </li>
                    );
                  })}
                </ul>
                {overall != null && <p className="mt-2 text-right text-[11px] tabular-nums text-ink-3">{Math.round(overall * 100)}%</p>}
              </div>
              {skipped && !ready && (
                <div className="mt-3 rounded-[8px] border border-warn/30 bg-warn/10 px-3 py-2.5 text-[12px] text-ink-2">
                  <span className="font-medium text-ink">{t("firstRun.step2.classic")}</span> — {t("firstRun.step2.classicDesc")}
                </div>
              )}
            </>
          )}

          {step === 2 && (
            <>
              <h2 className="text-[15px] font-semibold text-ink">{t("firstRun.step3.title")}</h2>
              <p className="mt-1 text-[12.5px] text-ink-2">{t("firstRun.step3.desc")}</p>
              <div className="mt-3 flex items-start gap-2.5 rounded-[8px] border border-line-2 bg-surface-2 px-3 py-2.5 text-[12px] text-ink-2">
                <ShieldCheck size={16} className="mt-0.5 shrink-0 text-ok" />
                <span>{t("firstRun.step3.note")}</span>
              </div>
            </>
          )}

          {err && <p className="mt-3 text-[12px] text-err">{err}</p>}

          <div className="mt-5 flex items-center justify-between">
            <span className="text-[11.5px] text-ink-3">{t("firstRun.stepOf", { i: step + 1, n: 3 })}</span>
            <span className="flex gap-1.5">
              {step > 0 && <Button onClick={() => setStep(step - 1)}>{t("firstRun.back")}</Button>}
              {step < 2 ? (
                <Button variant="primary" onClick={() => setStep(step + 1)} disabled={!canNext}>{t("firstRun.next")}</Button>
              ) : (
                <Button variant="primary" onClick={finish}>{t("firstRun.start")}</Button>
              )}
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}
