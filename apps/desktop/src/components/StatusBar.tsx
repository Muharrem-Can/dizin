import { useT } from "../i18n";
import { formatInt } from "../lib/format";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { Dot, cx } from "./ui";

/**
 * Alt durum çubuğu: her zaman ne olduğunu söyler (spec §11 "İlerleme ve şeffaflık").
 * "● İndeksleniyor 3.412 / 10.220 · embedding kuyruğu 1.803 · Lite profil · AI hazır"
 */
export function StatusBar({ compact = false }: { compact?: boolean } = {}) {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const state = useAppStore((s) => s.state);
  const ai = useAppStore((s) => s.ai);
  const indexing = useAppStore((s) => s.indexing);
  const indexError = useAppStore((s) => s.indexError);
  const idleNote = useAppStore((s) => s.idleNote);
  const stats = useAppStore((s) => s.stats);
  const queue = useAppStore((s) => s.queue);
  const appError = useAppStore((s) => s.error);
  const organize = useAppStore((s) => s.organizeProgress);
  const indexingPaused = useAppStore((s) => s.indexingPaused);
  const pauseIndexing = useAppStore((s) => s.pauseIndexing);
  const resumeIndexing = useAppStore((s) => s.resumeIndexing);

  const profile = state?.profile ?? ai.profile;
  // Sidecar henüz başlamadıysa ama AI açık ve modeller hazırsa "kapalı" değil "beklemede": gerekince kendiliğinden başlar
  const aiIdle = (ai.state === "off" || ai.state === "stopped") && !!state?.settings.ai_enabled && !!state?.models_ready && state.profile !== "klasik";
  const aiTone = ai.state === "ready" ? "ok" : ai.state === "starting" ? "warn" : ai.state === "error" ? "err" : "muted";
  const aiKey = (aiIdle ? "status.ai.idle" : `status.ai.${ai.state}`) as "status.ai.ready";

  // Faz 4 uzun işi (kullanıcı başlattı) indekslemenin önüne geçer
  const active = organize ?? indexing;
  const pct = active && active.total > 0 ? active.done / active.total : null;
  const phase = indexing ? t(`status.phase.${indexing.phase}` as "status.phase.scan") : "";

  // Telefon: yalnızca bir şey olurken (indeksleme, duraklatma, hata) sekme çubuğunun üstünde ince şerit
  if (compact && !active && !indexingPaused && !indexError && !appError) return null;

  return (
    <footer className={cx("relative flex shrink-0 items-center justify-between gap-4 px-3 text-[11.5px] tabular-nums text-ink-2", compact ? "h-[30px] border-t border-line bg-surface-2 text-[12px]" : "h-[28px] px-4")} role="status" aria-live="polite">
      {active && (
        <div className="absolute left-0 top-0 h-[2px] w-full overflow-hidden" aria-hidden>
          {pct == null ? (
            <div className={cx("h-full w-1/3", organize ? "bg-ai" : "bg-accent")} style={{ animation: "indeterminate 1.4s ease-in-out infinite" }} />
          ) : (
            <div className={cx("h-full transition-[width] duration-300", organize ? "bg-ai" : "bg-accent")} style={{ width: `${Math.round(pct * 100)}%` }} />
          )}
        </div>
      )}
      <div className="flex min-w-0 items-center gap-2 truncate">
        {indexError || appError ? (
          <>
            <Dot tone="err" />
            <span className="truncate text-err">{t("status.error")} · {indexError ?? appError}</span>
          </>
        ) : organize ? (
          <>
            <Dot tone="accent" pulse className="bg-ai" />
            <span className="truncate">
              {t(`organize.phase.${organize.phase}` as "organize.phase.cluster")}… {formatInt(organize.done, lang)}{organize.total > 0 ? ` / ${formatInt(organize.total, lang)}` : ""}
            </span>
          </>
        ) : indexingPaused ? (
          <>
            <Dot tone="warn" />
            <span className="truncate">{t("status.paused")}</span>
            <button type="button" onClick={() => void resumeIndexing()} className="shrink-0 rounded-[5px] px-1.5 py-[1px] text-[11px] font-medium text-accent hover:bg-hover">{t("status.resume")}</button>
          </>
        ) : indexing ? (
          <>
            <Dot tone="accent" pulse />
            <span className="truncate">
              {t("status.indexing")} · {phase} {formatInt(indexing.done, lang)}{indexing.total > 0 && indexing.phase !== "scan" ? ` / ${formatInt(indexing.total, lang)}` : ""}
              {queue.embed > 0 && ` · ${t("status.embedQueue", { n: formatInt(queue.embed, lang) })}`}
              {queue.label > 0 && ` · ${t("status.labelQueue", { n: formatInt(queue.label, lang) })}`}
              {indexing.message && ` · ${indexing.message}`}
            </span>
            {indexing.phase !== "remove" && (
              <button type="button" onClick={() => void pauseIndexing()} title={t("status.pauseHint")} className="shrink-0 rounded-[5px] px-1.5 py-[1px] text-[11px] font-medium text-ink-2 hover:bg-hover hover:text-ink">{t("status.pause")}</button>
            )}
          </>
        ) : (
          <>
            <span className="text-ok" aria-hidden>✓</span>
            <span className="truncate">
              {state && state.roots.length === 0 ? t("status.noRoots") : `${t("status.upToDate")} · ${t("status.files", { n: formatInt(stats?.files_total ?? 0, lang) })}`}
              {queue.embed > 0 && ` · ${t("status.embedQueue", { n: formatInt(queue.embed, lang) })}`}
              {idleNote && ` · ${idleNote}`}
            </span>
          </>
        )}
      </div>
      <div className={cx("flex shrink-0 items-center gap-3", compact && "hidden")}>
        <span>{t("status.profile", { p: t(`profile.${profile}` as "profile.lite") })}</span>
        <span className={cx("inline-flex items-center gap-1.5", ai.state === "error" && "text-err")} title={ai.message ?? undefined}>
          <Dot tone={aiTone} pulse={ai.state === "starting"} />
          {t(aiKey)}
        </span>
      </div>
    </footer>
  );
}
