import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { File, RefreshCw, Trash2, Undo2 } from "lucide-react";
import type { ApplyOut, Batch } from "../lib/ipc-contract";
import { call, confirmDialog, errorText } from "../lib/ipc";
import { undoBatch } from "../lib/actions";
import { basename } from "../lib/text";
import { formatDateTime, formatInt, type Lang } from "../lib/format";
import { useT } from "../i18n";
import { useUiStore } from "../stores/ui";
import { Button, IconButton, Spinner, cx } from "../components/ui";

const KIND_KEY: Record<string, "undo.kind.move" | "undo.kind.rename" | "undo.kind.mkdir" | "undo.kind.trash"> = {
  move: "undo.kind.move", rename: "undo.kind.rename", mkdir: "undo.kind.mkdir", trash: "undo.kind.trash",
};

function BatchRow({ b, lang, busy, result, onUndo }: { b: Batch; lang: Lang; busy: boolean; result: ApplyOut | null; onUndo: () => void }) {
  const t = useT();
  const fullyUndone = b.count > 0 && b.undone >= b.count;
  const partial = b.undone > 0 && !fullyUndone;
  const trashOnly = b.kinds.length > 0 && b.kinds.every(([k]) => k === "trash");
  const disabled = fullyUndone || trashOnly || busy;
  return (
    <li className={cx("rounded-[11px] border border-line bg-surface px-4 py-3 anim-fade-in", fullyUndone && "opacity-55")}>
      <div className="flex items-start gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="text-[13px] font-medium tabular-nums text-ink">{formatDateTime(b.applied_at, lang)}</span>
            <span className="text-[12px] text-ink-3">· {t("undo.actions", { n: formatInt(b.count, lang) })}</span>
            {b.kinds.map(([k, n]) => (
              <span key={k} className={cx("inline-flex items-center gap-1 rounded-full border border-line-2 bg-surface-2 px-1.5 py-[1px] text-[11px] text-ink-2", k === "trash" && "text-warn")}>
                {k === "trash" && <Trash2 size={10} aria-hidden />}{formatInt(n, lang)} {t(KIND_KEY[k] ?? "undo.kind.move")}
              </span>
            ))}
            {partial && <span className="rounded-full bg-warn/15 px-1.5 py-[1px] text-[11px] text-warn">{t("undo.partial", { u: formatInt(b.undone, lang), n: formatInt(b.count, lang) })}</span>}
            {fullyUndone && <span className="rounded-full bg-surface-2 px-1.5 py-[1px] text-[11px] text-ink-3">{t("undo.done")}</span>}
          </div>
          {b.sample.length > 0 && (
            <ul className="mt-1.5 flex flex-wrap gap-x-3 gap-y-0.5 text-[12px] text-ink-2">
              {b.sample.map((s, i) => <li key={i} className="flex min-w-0 items-center gap-1"><File size={11} className="shrink-0 text-ink-3" aria-hidden /><span className="truncate">{s}</span></li>)}
              {b.count > b.sample.length && <li className="text-ink-3">…</li>}
            </ul>
          )}
          {trashOnly && !fullyUndone && <p className="mt-1.5 text-[11.5px] text-ink-3">{t("undo.trashOnly")}</p>}
          <p className="mt-1 font-mono text-[10.5px] text-ink-3 select-text">{b.batch_id}</p>
          {result && (
            <div className={cx("mt-2 rounded-[8px] border px-3 py-2 text-[12px]", result.skipped.length ? "border-warn/40 bg-warn/10" : "border-ok/40 bg-ok/10")}>
              <p className="font-medium text-ink">{t("undo.result", { a: formatInt(result.applied, lang), s: formatInt(result.skipped.length, lang) })}</p>
              {result.skipped.length > 0 && (
                <>
                  <p className="mt-1 text-[11px] font-semibold uppercase tracking-[0.06em] text-ink-3">{t("undo.skippedTitle")}</p>
                  <ul className="mt-0.5 space-y-0.5 text-ink-2">
                    {result.skipped.map(([p, r], i) => <li key={i} className="flex min-w-0 items-center gap-1.5"><span className="truncate" title={p}>{basename(p)}</span><span className="shrink-0 text-ink-3">— {r}</span></li>)}
                  </ul>
                </>
              )}
            </div>
          )}
        </div>
        <Button onClick={onUndo} disabled={disabled} title={trashOnly ? t("undo.trashOnly") : undefined} className="shrink-0">
          {busy ? <Spinner /> : <Undo2 size={13} />}{t("undo.button")}
        </Button>
      </div>
    </li>
  );
}

/** Geri al: batch listesi (tarih, işlem sayısı ve türleri, örnekler); tek tıkla ters sırayla geri alma. */
export function UndoScreen() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const qc = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [results, setResults] = useState<Record<string, ApplyOut>>({});

  const q = useQuery<Batch[]>({ queryKey: ["undo_list"], queryFn: () => call("undo_list", { limit: 50 }), placeholderData: (prev) => prev });
  const batches = q.data ?? [];

  async function doUndo(b: Batch) {
    const pending = b.count - b.undone;
    const ok = await confirmDialog(t("undo.confirm", { n: formatInt(pending, lang) }), t("undo.button"));
    if (!ok) return;
    setBusy(b.batch_id);
    try {
      const out = await undoBatch(b.batch_id, qc);
      if (out) setResults((r) => ({ ...r, [b.batch_id]: out }));
    } finally {
      setBusy(null);
    }
  }

  return (
    <section className="flex min-w-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line-2 px-4 narrow:h-12 narrow:px-3">
        <Undo2 size={15} className="text-accent" aria-hidden />
        <h1 className="font-display text-[13.5px] font-semibold text-ink narrow:text-[16px]">{t("undo.title")}</h1>
        <span className="hidden min-w-0 truncate text-[11.5px] text-ink-3 lg:inline">· {t("undo.subtitle")}</span>
        <IconButton className="ml-auto" onClick={() => void q.refetch()} aria-label={t("undo.refresh")} title={t("undo.refresh")} disabled={q.isFetching}>
          {q.isFetching ? <Spinner /> : <RefreshCw size={14} />}
        </IconButton>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {q.isPending ? (
          <div className="flex h-full items-center justify-center"><Spinner /></div>
        ) : q.isError ? (
          <p className="p-4 text-[12px] text-err">{errorText(q.error)}</p>
        ) : batches.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-1 px-8 text-center">
            <Undo2 size={22} className="mb-1 text-ink-3" strokeWidth={1.5} aria-hidden />
            <p className="text-[13px] font-medium text-ink-2">{t("undo.empty")}</p>
            <p className="text-[12px] text-ink-3">{t("undo.emptyHint")}</p>
          </div>
        ) : (
          <ul className="mx-auto max-w-[820px] space-y-2.5 p-4">
            {batches.map((b) => <BatchRow key={b.batch_id} b={b} lang={lang} busy={busy === b.batch_id} result={results[b.batch_id] ?? null} onUndo={() => void doUndo(b)} />)}
          </ul>
        )}
      </div>
    </section>
  );
}
