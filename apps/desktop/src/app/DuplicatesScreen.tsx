import { useMemo } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Copy, Info, Sparkles, Trash2 } from "lucide-react";
import type { DupGroup, FileRow } from "../lib/ipc-contract";
import { confirmDialog, errorText } from "../lib/ipc";
import { afterFsChange, skippedLines } from "../lib/actions";
import { basename, dirname, tildePath } from "../lib/text";
import { formatBytes, formatDate, formatInt, type Lang } from "../lib/format";
import { useT } from "../i18n";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { useDupesStore, absPath, type KeepRule } from "../stores/dupes";
import { FileIcon } from "../components/FileIcon";
import { ProgressBar } from "../components/ProgressBar";
import { Button, Spinner, cx } from "../components/ui";

const RULES: KeepRule[] = ["newest", "largest", "shortest"];
const RULE_KEY: Record<KeepRule, "dupes.keepNewest" | "dupes.keepLargest" | "dupes.keepShortest"> = { newest: "dupes.keepNewest", largest: "dupes.keepLargest", shortest: "dupes.keepShortest" };

function QuickRules({ gi, size = "sm", className }: { gi?: number; size?: "sm"; className?: string }) {
  const t = useT();
  const applyRule = useDupesStore((s) => s.applyRule);
  return (
    <span className={cx("flex items-center gap-1", className)}>
      {RULES.map((r) => <Button key={r} size={size} variant="ghost" onClick={() => applyRule(r, gi)}>{t(RULE_KEY[r])}</Button>)}
    </span>
  );
}

function FileLine({ f, group, gi, kept, lang, newest }: { f: FileRow; group: DupGroup; gi: number; kept: boolean; lang: Lang; newest: boolean }) {
  const t = useT();
  const toggleKeep = useDupesStore((s) => s.toggleKeep);
  const inputId = `keep-${gi}-${f.id}`;
  const dir = dirname(f.rel_path);
  return (
    <li className={cx("grid grid-cols-[22px_20px_minmax(0,1fr)_auto_auto] items-center gap-2.5 rounded-[7px] px-2 py-1.5 transition-colors hover:bg-hover", !kept && "opacity-70")}>
      <input
        id={inputId}
        type={group.kind === "exact" ? "radio" : "checkbox"}
        name={`group-${gi}`}
        checked={kept}
        onChange={() => toggleKeep(gi, f.id)}
        aria-label={`${t("dupes.keep")}: ${f.name}`}
        className="h-[14px] w-[14px] accent-[var(--accent)]"
      />
      <FileIcon kind={f.kind} size={18} />
      <label htmlFor={inputId} className="min-w-0 cursor-default">
        <span className="flex min-w-0 items-center gap-1.5">
          <span className={cx("truncate text-[13px] font-medium", kept ? "text-ink" : "text-ink-2 line-through decoration-ink-3/60")}>{f.name}</span>
          {newest && <span className="shrink-0 rounded-full bg-surface-2 px-1.5 text-[10.5px] text-ink-3">{t("dupes.newest")}</span>}
        </span>
        <span className="block truncate text-[11.5px] text-ink-3" title={absPath(f)}>{tildePath(f.root_path)}{dir ? "/" + dir : ""}</span>
      </label>
      <span className="text-[11.5px] tabular-nums text-ink-3">{formatDate(f.mtime_ms, lang)}</span>
      <span className="w-[64px] text-right text-[11.5px] tabular-nums text-ink-3">{formatBytes(f.size, lang)}</span>
    </li>
  );
}

function GroupCard({ g, gi, lang }: { g: DupGroup; gi: number; lang: Lang }) {
  const t = useT();
  const keep = useDupesStore((s) => s.keep[gi] ?? []);
  const keptSet = new Set(keep);
  const newestId = g.files.reduce((a, f) => (f.mtime_ms > a.mtime_ms ? f : a), g.files[0]).id;
  return (
    <section className="rounded-[11px] border border-line bg-surface anim-fade-in" aria-label={`${t(`dupes.kind.${g.kind}` as "dupes.kind.exact")} · ${g.reason}`}>
      <header className="flex flex-wrap items-center gap-2 border-b border-line-2 px-3 py-2">
        <span className={cx("inline-flex items-center gap-1 rounded-full px-2 py-[2px] text-[11px] font-medium", g.kind === "exact" ? "bg-surface-2 text-ink-2 border border-line-2" : "bg-ai-soft text-ai")}>
          {g.kind === "near_doc" && <Sparkles size={10} aria-hidden />}
          {t(`dupes.kind.${g.kind}` as "dupes.kind.exact")}
        </span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-ink-3" title={g.reason}>{g.reason}</span>
        <span className="shrink-0 text-[11.5px] tabular-nums text-ok">{t("dupes.wasted", { bytes: formatBytes(g.wasted_bytes, lang) })}</span>
        <QuickRules gi={gi} className="shrink-0" />
      </header>
      <ul className="p-1.5">
        {g.files.map((f) => <FileLine key={f.id} f={f} group={g} gi={gi} kept={keptSet.has(f.id)} lang={lang} newest={g.files.length > 1 && f.id === newestId} />)}
      </ul>
    </section>
  );
}

/** Yinelenenler: kök seçici + sürüm aileleri anahtarı + Tara → gruplar (tut / çöp) → onay → çöp kutusu. */
export function DuplicatesScreen() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const pushToast = useUiStore((s) => s.pushToast);
  const roots = useAppStore((s) => s.state?.roots ?? []);
  const progress = useAppStore((s) => s.organizeProgress);
  const rootId = useDupesStore((s) => s.rootId);
  const near = useDupesStore((s) => s.near);
  const groups = useDupesStore((s) => s.groups);
  const keep = useDupesStore((s) => s.keep);
  const scanning = useDupesStore((s) => s.scanning);
  const trashing = useDupesStore((s) => s.trashing);
  const error = useDupesStore((s) => s.error);
  const setRoot = useDupesStore((s) => s.setRoot);
  const setNear = useDupesStore((s) => s.setNear);
  const scan = useDupesStore((s) => s.scan);
  const trash = useDupesStore((s) => s.trash);
  const qc = useQueryClient();

  const toTrash = useMemo(() => {
    if (!groups) return [] as FileRow[];
    const out: FileRow[] = [];
    groups.forEach((g, i) => { const k = new Set(keep[i] ?? []); if (k.size) for (const f of g.files) if (!k.has(f.id)) out.push(f); });
    return out;
  }, [groups, keep]);
  const trashBytes = toTrash.reduce((a, f) => a + f.size, 0);
  const totalWasted = (groups ?? []).reduce((a, g) => a + g.wasted_bytes, 0);
  const phaseText = progress ? `${t(`organize.phase.${progress.phase}` as "organize.phase.hash")}… ${formatInt(progress.done, lang)}${progress.total ? ` / ${formatInt(progress.total, lang)}` : ""}` : t("dupes.scanning");

  async function doTrash() {
    if (!toTrash.length) return;
    const ok = await confirmDialog(t("dupes.confirmTrash", { n: formatInt(toTrash.length, lang), bytes: formatBytes(trashBytes, lang) }), t("dupes.sendToTrash"));
    if (!ok) return;
    try {
      const out = await trash();
      pushToast({
        tone: out.skipped.length ? "warn" : "ok",
        text: t("dupes.trashed", { n: formatInt(out.applied, lang) }) + (out.skipped.length ? ` · ${t("dupes.trashSkipped", { n: out.skipped.length })}` : ""),
        details: [...skippedLines(out.skipped), t("dupes.restoreNote")],
      });
      afterFsChange(qc);
    } catch (e) {
      pushToast({ tone: "err", text: errorText(e) });
    }
  }

  let body: React.ReactNode;
  if (scanning) {
    body = (
      <div className="flex h-full flex-col items-center justify-center gap-3 px-8 text-center">
        <Copy size={22} className="text-accent anim-pulse" strokeWidth={1.5} aria-hidden />
        <p className="text-[13px] font-medium text-ink-2">{phaseText}</p>
        <ProgressBar value={progress && progress.total > 0 ? progress.done / progress.total : null} className="w-[320px]" />
      </div>
    );
  } else if (!groups) {
    body = (
      <div className="flex h-full flex-col items-center justify-center gap-1 px-8 text-center">
        <Copy size={22} className="mb-1 text-ink-3" strokeWidth={1.5} aria-hidden />
        <p className="text-[13px] font-medium text-ink-2">{roots.length ? t("dupes.empty") : t("organize.noRoots")}</p>
        <p className="max-w-[52ch] text-[12px] text-ink-3">{roots.length ? t("dupes.emptyHint") : t("organize.noRootsHint")}</p>
      </div>
    );
  } else if (groups.length === 0) {
    body = (
      <div className="flex h-full flex-col items-center justify-center gap-1 px-8 text-center">
        <p className="text-[13px] font-medium text-ink-2">{t("dupes.none")}</p>
        <p className="text-[12px] text-ink-3">{t("dupes.noneHint")}</p>
      </div>
    );
  } else {
    body = (
      <div className="space-y-3 p-4">
        <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
          <span className="font-medium text-ink">{t("dupes.summary", { n: formatInt(groups.length, lang), bytes: formatBytes(totalWasted, lang) })}</span>
          <span className="ml-auto text-[11.5px] text-ink-3">{t("dupes.allGroups")}:</span>
          <QuickRules />
        </div>
        {groups.map((g, i) => <GroupCard key={`${i}-${g.files[0]?.id}`} g={g} gi={i} lang={lang} />)}
        <p className="flex items-start gap-1.5 px-1 text-[11.5px] text-ink-3"><Info size={12} className="mt-[2px] shrink-0" aria-hidden />{t("dupes.keepAtLeastOne")} {t("dupes.restoreNote")}</p>
      </div>
    );
  }

  return (
    <section className="flex min-w-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line-2 px-4 narrow:h-12 narrow:px-3">
        <Copy size={15} className="text-accent" aria-hidden />
        <h1 className="font-display text-[13.5px] font-semibold text-ink narrow:text-[16px]">{t("dupes.title")}</h1>
        <span className="hidden min-w-0 truncate text-[11.5px] text-ink-3 lg:inline">· {t("dupes.subtitle")}</span>
      </div>

      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line-2 bg-surface-2/60 px-4 py-2 narrow:px-3">
        <span className="text-[11px] font-semibold uppercase tracking-[0.06em] text-ink-3">{t("dupes.root")}</span>
        <select
          value={rootId ?? ""}
          onChange={(e) => setRoot(e.target.value ? Number(e.target.value) : null)}
          aria-label={t("dupes.root")}
          disabled={scanning}
          className="h-8 rounded-[9px] border border-line bg-surface pl-3 pr-7 text-[13px] text-ink shadow-[0_1px_1px_rgba(20,22,58,0.04)] hover:bg-hover narrow:h-10 narrow:text-[14px]"
        >
          <option value="">{t("dupes.allRoots")}</option>
          {roots.map((r) => <option key={r.id} value={r.id}>{basename(r.path)}</option>)}
        </select>
        <label className="ml-1 flex items-center gap-1.5 text-[12.5px] text-ink" title={t("dupes.nearHint")}>
          <input type="checkbox" checked={near} onChange={(e) => setNear(e.target.checked)} disabled={scanning} className="h-[14px] w-[14px] accent-[var(--accent)]" />
          {t("dupes.near")}
          <Sparkles size={11} className="text-ai" aria-hidden />
        </label>
        <Button variant="primary" onClick={() => void scan()} disabled={scanning || !roots.length}>
          {scanning ? <Spinner className="text-accent-fg" /> : <Copy size={13} />}
          {scanning ? t("dupes.scanning") : t("dupes.scan")}
        </Button>
        {scanning && (
          <span className="ml-1 flex min-w-0 items-center gap-2 text-[11.5px] tabular-nums text-ink-3">
            <ProgressBar value={progress && progress.total > 0 ? progress.done / progress.total : null} className="w-[140px]" />
            <span className="truncate">{phaseText}</span>
          </span>
        )}
      </div>

      {error && <p className="mx-4 mt-3 rounded-[8px] border border-err/30 bg-err/10 px-3 py-2 text-[12px] text-err">{error}</p>}

      <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>

      {groups && groups.length > 0 && (
        <div className="flex min-h-12 shrink-0 flex-wrap items-center justify-between gap-2 border-t border-line bg-surface-2/80 px-4 py-2 backdrop-blur narrow:px-3">
          <span className={cx("text-[12.5px] tabular-nums", toTrash.length ? "text-ink" : "text-ink-3")}>
            {t("organize.files", { n: formatInt(toTrash.length, lang) })} · {formatBytes(trashBytes, lang)} {t("dupes.toTrash")}
          </span>
          <Button variant="danger" onClick={() => void doTrash()} disabled={!toTrash.length || trashing || scanning}>
            {trashing ? <Spinner /> : <Trash2 size={13} />}{t("dupes.sendToTrash")}{toTrash.length ? ` (${formatInt(toTrash.length, lang)})` : ""}
          </Button>
        </div>
      )}
    </section>
  );
}
