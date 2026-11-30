import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Check, ChevronDown, ChevronUp, Eye, File, FolderPlus, Pencil, Play, Sparkles, X } from "lucide-react";
import type { PlanAction, PlanSummary } from "../lib/ipc-contract";
import { confirmDialog, errorText } from "../lib/ipc";
import { afterFsChange, skippedLines, undoBatch } from "../lib/actions";
import { basename, tildePath } from "../lib/text";
import { formatInt, formatPercent, type Lang } from "../lib/format";
import { useT, categoryName } from "../i18n";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { useOrganizeStore, selectionSummary, type ClusterCard } from "../stores/organize";
import { FileIcon, FolderIcon } from "../components/FileIcon";
import { Modal } from "../components/Modal";
import { ProgressBar } from "../components/ProgressBar";
import { Button, IconButton, Select, Spinner, cx } from "../components/ui";

const SAMPLE_COUNT = 4;

/** Tıklayınca metin kutusuna dönen küme adı; Enter kaydeder, Esc vazgeçer. */
function EditableName({ value, onSave, label }: { value: string; onSave: (v: string) => void; label: string }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(value);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => { if (editing) { ref.current?.focus(); ref.current?.select(); } }, [editing]);
  useEffect(() => { if (!editing) setDraft(value); }, [value, editing]);
  const commit = () => { setEditing(false); if (draft.trim() && draft.trim() !== value) onSave(draft.trim()); else setDraft(value); };
  if (editing) {
    return (
      <input
        ref={ref}
        value={draft}
        aria-label={label}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); commit(); } else if (e.key === "Escape") { e.preventDefault(); setDraft(value); setEditing(false); } e.stopPropagation(); }}
        className="h-6 w-full rounded-[6px] border border-accent/60 bg-surface px-1.5 text-[13.5px] font-semibold text-ink"
      />
    );
  }
  return (
    <button
      type="button"
      onClick={() => setEditing(true)}
      title={label}
      className="group/name flex min-w-0 max-w-full items-start gap-1 rounded-[6px] px-1 -mx-1 text-left text-[13.5px] font-semibold leading-snug tracking-[-0.01em] text-ink hover:bg-hover"
    >
      <span className="line-clamp-2 break-words">{value}</span>
      <Pencil size={11} className="mt-[3px] shrink-0 text-ink-3 opacity-0 group-hover/name:opacity-100" aria-hidden />
    </button>
  );
}

function ClusterCardView({ card, lang, rootName, expanded, onToggle }: { card: ClusterCard; lang: Lang; rootName: string; expanded: boolean; onToggle: () => void }) {
  const t = useT();
  const setCardState = useOrganizeStore((s) => s.setCardState);
  const rename = useOrganizeStore((s) => s.rename);
  const setFolder = useOrganizeStore((s) => s.setFolder);
  const removeMember = useOrganizeStore((s) => s.removeMember);
  const [folderDraft, setFolderDraft] = useState(card.folder);
  useEffect(() => setFolderDraft(card.folder), [card.folder]);

  const accepted = card.state === "accepted";
  const dismissed = card.state === "dismissed";
  const years = card.year_min != null && card.year_max != null ? (card.year_min === card.year_max ? String(card.year_min) : `${card.year_min}–${card.year_max}`) : null;
  const samples = card.reps.slice(0, SAMPLE_COUNT);
  const allReps = card.reps.map((r) => r.name).join("\n");
  const namedTip = card.named_by ? t(`organize.namedBy.${card.named_by}` as "organize.namedBy.llm") : undefined;

  const commitFolder = () => { const f = folderDraft.trim().replace(/^\/+|\/+$/g, ""); if (f && f !== card.folder) void setFolder(card.id, f); else setFolderDraft(card.folder); };
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter" && !card.noise) { e.preventDefault(); void setCardState(card.id, accepted ? "proposed" : "accepted"); }
    if (e.key === "Delete" || e.key === "Backspace") { if (!card.noise) { e.preventDefault(); void setCardState(card.id, dismissed ? "proposed" : "dismissed"); } }
  };

  return (
    <article
      tabIndex={0}
      aria-label={`${card.name} · ${t("organize.files", { n: formatInt(card.size, lang) })}`}
      aria-pressed={card.noise ? undefined : accepted}
      onKeyDown={onKeyDown}
      className={cx(
        "flex flex-col rounded-[11px] border bg-surface p-3.5 shadow-[0_1px_1px_rgba(0,0,0,0.03)] transition-[opacity,border-color,background-color] anim-fade-in",
        accepted ? "border-accent/70 bg-accent-soft/40" : "border-line",
        dismissed && "opacity-55",
        card.noise && "border-dashed",
      )}
    >
      <header className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 items-center gap-1.5">
          {card.named_by === "llm" && <Sparkles size={13} className="shrink-0 text-ai" aria-label={t("organize.ai")} />}
          <span className="min-w-0" title={namedTip}>
            {card.noise ? <span className="text-[13.5px] font-semibold text-ink-2">{card.name}</span> : <EditableName value={card.name} onSave={(v) => void rename(card.id, v)} label={t("organize.editName")} />}
          </span>
        </div>
        <span className="shrink-0 rounded-full bg-surface-2 px-2 py-0.5 text-[11px] font-medium tabular-nums text-ink-2">{t("organize.files", { n: formatInt(card.size, lang) })}</span>
      </header>

      {(card.dominant_category || years) && (
        <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11px]">
          {card.dominant_category && (
            <span className="inline-flex items-center gap-1 rounded-full border border-line-2 bg-surface-2 px-1.5 py-[1px] text-ink-2" title={`${t("organize.category")} · ${formatPercent(card.dominant_share, lang)}`}>
              {categoryName(card.dominant_category, lang)} <span className="text-ink-3">{formatPercent(card.dominant_share, lang)}</span>
            </span>
          )}
          {years && <span className="rounded-full border border-line-2 bg-surface-2 px-1.5 py-[1px] tabular-nums text-ink-2">{years}</span>}
        </div>
      )}

      <ul className="mt-2.5 space-y-[3px]" title={allReps} aria-label={t("organize.reps")}>
        {samples.map((f) => (
          <li key={f.id} className="flex min-w-0 items-center gap-1.5 text-[12px] text-ink-2">
            <FileIcon kind={f.kind} size={14} className="shrink-0" />
            <span className="truncate">{f.name}</span>
          </li>
        ))}
        {card.reps.length > SAMPLE_COUNT && !expanded && <li className="text-[11px] text-ink-3">+{card.reps.length - SAMPLE_COUNT}…</li>}
      </ul>

      {card.noise ? (
        <p className="mt-3 rounded-[7px] bg-surface-2 px-2.5 py-1.5 text-[11.5px] text-ink-3">{t("organize.noiseInfo", { n: formatInt(card.size, lang) })}</p>
      ) : (
        <div className="mt-3">
          <label className="mb-1 block text-[11px] font-semibold uppercase tracking-[0.06em] text-ink-3" htmlFor={`folder-${card.id}`}>{t("organize.target")}</label>
          <div className="flex items-center gap-1 rounded-[7px] border border-line bg-surface-2 px-2 focus-within:border-accent/60">
            <FolderIcon size={13} className="shrink-0" />
            <span className="shrink-0 text-[11.5px] text-ink-3">{rootName}/</span>
            <input
              id={`folder-${card.id}`}
              value={folderDraft}
              onChange={(e) => setFolderDraft(e.target.value)}
              onBlur={commitFolder}
              onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); (e.target as HTMLInputElement).blur(); } e.stopPropagation(); }}
              spellCheck={false}
              title={t("organize.targetHint")}
              className="h-6 min-w-0 flex-1 bg-transparent text-[12px] text-ink"
            />
          </div>
        </div>
      )}

      {card.reason && <p className="mt-2 text-[11.5px] leading-snug text-ink-3" title={namedTip}>{card.reason}</p>}

      {expanded && (
        <div className="mt-2.5 border-t border-line-2 pt-2">
          <p className="mb-1 text-[11px] text-ink-3">{t("organize.membersNote", { n: formatInt(card.size, lang), m: card.reps.length })}</p>
          <ul className="max-h-[220px] space-y-[2px] overflow-y-auto">
            {card.reps.map((f) => (
              <li key={f.id} className="group/m flex items-center gap-1.5 rounded-[6px] px-1 py-[2px] text-[12px] text-ink-2 hover:bg-hover">
                <FileIcon kind={f.kind} size={14} className="shrink-0" />
                <span className="min-w-0 flex-1 truncate" title={f.rel_path}>{f.name}</span>
                {!card.noise && (
                  <IconButton className="h-5 w-5 opacity-0 group-hover/m:opacity-100 focus-visible:opacity-100" aria-label={`${t("organize.removeMember")}: ${f.name}`} title={t("organize.removeMember")} onClick={() => void removeMember(card.id, f.id)}>
                    <X size={12} />
                  </IconButton>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}

      <footer className="mt-3 flex items-center gap-1.5">
        {!card.noise && (
          <>
            <Button
              size="sm"
              variant={accepted ? "primary" : "default"}
              onClick={() => void setCardState(card.id, accepted ? "proposed" : "accepted")}
              title={accepted ? t("organize.unaccept") : t("organize.accept")}
              aria-pressed={accepted}
            >
              <Check size={12} />{accepted ? t("organize.accepted") : t("organize.accept")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => void setCardState(card.id, dismissed ? "proposed" : "dismissed")}>
              {dismissed ? t("organize.restore") : t("organize.dismiss")}
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" className="ml-auto" onClick={onToggle} aria-expanded={expanded}>
          {expanded ? <ChevronUp size={12} /> : <ChevronDown size={12} />}{expanded ? t("organize.collapse") : t("organize.expand")}
        </Button>
      </footer>
    </article>
  );
}

// ---- Önizleme (önce / sonra ağacı) ----

interface TreeDir { dir: string; isNew: boolean; files: Array<{ name: string; renamed: string | null }> }

function buildTrees(plan: PlanSummary): { before: TreeDir[]; after: TreeDir[] } {
  const rel = (p: string) => (p.startsWith(plan.root + "/") ? p.slice(plan.root.length + 1) : p);
  const dirOf = (p: string) => { const r = rel(p); const i = r.lastIndexOf("/"); return i >= 0 ? r.slice(0, i) : ""; };
  const mkdirs = new Set(plan.actions.filter((a) => a.kind === "mkdir").map((a) => rel(a.src)));
  const before = new Map<string, TreeDir>();
  const after = new Map<string, TreeDir>();
  const push = (m: Map<string, TreeDir>, dir: string, f: TreeDir["files"][number]) => {
    if (!m.has(dir)) m.set(dir, { dir, isNew: mkdirs.has(dir), files: [] });
    m.get(dir)!.files.push(f);
  };
  for (const d of mkdirs) if (!after.has(d)) after.set(d, { dir: d, isNew: true, files: [] });
  for (const a of plan.actions as PlanAction[]) {
    if (a.kind !== "move" && a.kind !== "rename") continue;
    const src = basename(a.src);
    const dst = a.dst ? basename(a.dst) : src;
    push(before, dirOf(a.src), { name: src, renamed: null });
    push(after, a.dst ? dirOf(a.dst) : dirOf(a.src), { name: dst, renamed: dst !== src ? dst : null });
  }
  const sort = (m: Map<string, TreeDir>) => Array.from(m.values()).sort((x, y) => x.dir.localeCompare(y.dir, "tr"));
  return { before: sort(before), after: sort(after) };
}

function Tree({ dirs, rootName, lang }: { dirs: TreeDir[]; rootName: string; lang: Lang }) {
  const t = useT();
  const MAX = 40;
  return (
    <div className="space-y-2">
      {dirs.map((d) => (
        <div key={d.dir}>
          <div className={cx("flex items-center gap-1.5 text-[12.5px] font-medium", d.isNew ? "text-ok" : "text-ink")}>
            {d.isNew ? <FolderPlus size={14} className="shrink-0" aria-hidden /> : <FolderIcon size={14} className="shrink-0" />}
            <span className="truncate">{rootName}{d.dir ? "/" + d.dir : ""}</span>
            {d.isNew && <span className="rounded-full bg-ok/15 px-1.5 text-[10.5px] text-ok">{t("plan.newFolder")}</span>}
            <span className="ml-auto shrink-0 text-[11px] tabular-nums text-ink-3">{d.files.length ? t("organize.files", { n: formatInt(d.files.length, lang) }) : ""}</span>
          </div>
          <ul className="ml-2 mt-0.5 border-l border-line-2 pl-3">
            {d.files.slice(0, MAX).map((f, i) => (
              <li key={i} className={cx("flex items-center gap-1.5 py-[1px] text-[12px]", f.renamed ? "text-warn" : "text-ink-2")} title={f.renamed ? t("plan.renamed", { name: f.renamed }) : undefined}>
                <File size={12} className="shrink-0 text-ink-3" aria-hidden />
                <span className="truncate">{f.name}</span>
              </li>
            ))}
            {d.files.length > MAX && <li className="py-[1px] text-[11px] text-ink-3">{t("plan.moreFiles", { n: formatInt(d.files.length - MAX, lang) })}</li>}
          </ul>
        </div>
      ))}
    </div>
  );
}

function PlanModal({ plan, loading, error, rootName, lang, onClose, onApply, applying }: {
  plan: PlanSummary | null; loading: boolean; error: string | null; rootName: string; lang: Lang; onClose: () => void; onApply: () => void; applying: boolean;
}) {
  const t = useT();
  const trees = useMemo(() => (plan ? buildTrees(plan) : null), [plan]);
  return (
    <Modal
      title={t("plan.title")}
      desc={plan ? `${t("plan.desc")} · ${t("plan.summary", { moves: formatInt(plan.moves, lang), mkdirs: formatInt(plan.mkdirs, lang), skipped: formatInt(plan.skipped.length, lang) })}` : t("plan.desc")}
      onClose={onClose}
      width={880}
      footer={
        <>
          <Button onClick={onClose}>{t("common.close")}</Button>
          <Button variant="primary" onClick={onApply} disabled={!plan || applying || plan.moves === 0}>{applying ? <Spinner className="text-accent-fg" /> : <Play size={12} />}{t("organize.apply")}</Button>
        </>
      }
    >
      {loading ? (
        <div className="flex h-48 items-center justify-center gap-2 text-[12px] text-ink-3"><Spinner />{t("plan.loading")}</div>
      ) : error ? (
        <p className="p-5 text-[12px] text-err">{error}</p>
      ) : plan && trees ? (
        <div className="px-5 py-4">
          <div className="grid grid-cols-2 gap-5">
            <section>
              <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-[0.06em] text-ink-3">{t("plan.before")}</h3>
              <Tree dirs={trees.before} rootName={rootName} lang={lang} />
            </section>
            <section>
              <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-[0.06em] text-ink-3">{t("plan.after")}</h3>
              <Tree dirs={trees.after} rootName={rootName} lang={lang} />
            </section>
          </div>
          {plan.skipped.length > 0 && (
            <section className="mt-4 rounded-[9px] border border-warn/40 bg-warn/10 px-3.5 py-2.5">
              <h3 className="text-[12px] font-semibold text-warn">{t("plan.skipped")} · {plan.skipped.length}</h3>
              <p className="mb-1 text-[11.5px] text-ink-3">{t("plan.skippedHint")}</p>
              <ul className="space-y-0.5 text-[12px] text-ink-2">
                {plan.skipped.map(([p, r], i) => (
                  <li key={i} className="flex min-w-0 items-center gap-1.5">
                    <File size={12} className="shrink-0 text-warn" aria-hidden />
                    <span className="truncate" title={p}>{basename(p)}</span>
                    <span className="shrink-0 text-ink-3">— {r}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      ) : null}
    </Modal>
  );
}

/** Düzenle (Kümeler): kapsam → ilerleme → küme kartları → önizleme → uygula (her adım onaylı; model dosyalara dokunmaz). */
export function OrganizeScreen() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const pushToast = useUiStore((s) => s.pushToast);
  const roots = useAppStore((s) => s.state?.roots ?? []);
  const stats = useAppStore((s) => s.stats);
  const progress = useAppStore((s) => s.organizeProgress);
  const rootId = useOrganizeStore((s) => s.rootId);
  const prefix = useOrganizeStore((s) => s.prefix);
  const cards = useOrganizeStore((s) => s.cards);
  const loaded = useOrganizeStore((s) => s.loaded);
  const running = useOrganizeStore((s) => s.running);
  const applying = useOrganizeStore((s) => s.applying);
  const error = useOrganizeStore((s) => s.error);
  const setScope = useOrganizeStore((s) => s.setScope);
  const load = useOrganizeStore((s) => s.load);
  const propose = useOrganizeStore((s) => s.propose);
  const planFn = useOrganizeStore((s) => s.plan);
  const apply = useOrganizeStore((s) => s.apply);
  const qc = useQueryClient();

  const [prefixInput, setPrefixInput] = useState(prefix);
  const [expanded, setExpanded] = useState<Set<number>>(() => new Set());
  const [planOpen, setPlanOpen] = useState(false);
  const [plan, setPlan] = useState<PlanSummary | null>(null);
  const [planLoading, setPlanLoading] = useState(false);
  const [planError, setPlanError] = useState<string | null>(null);

  useEffect(() => { if (rootId == null && roots[0]) setScope(roots[0].id, ""); }, [rootId, roots, setScope]);
  useEffect(() => { if (rootId != null && !loaded && !running) void load(); }, [rootId, prefix, loaded, running, load]);
  useEffect(() => setPrefixInput(prefix), [prefix]);
  // Kartlar değişince (yeni öneri / uygula) önizleme planı bayatlar
  useEffect(() => setPlan(null), [cards]);

  const root = roots.find((r) => r.id === rootId) ?? null;
  const rootName = root ? basename(root.path) : "…";
  const embeddingsOk = (stats?.embeddings ?? 0) > 0;
  const canRun = rootId != null && embeddingsOk && !running && !applying;
  const summary = selectionSummary(cards);
  const phaseText = progress ? `${t(`organize.phase.${progress.phase}` as "organize.phase.cluster")}… ${formatInt(progress.done, lang)}${progress.total ? ` / ${formatInt(progress.total, lang)}` : ""}` : t("organize.running");

  const commitPrefix = () => { if (rootId != null) setScope(rootId, prefixInput); };
  const toggleExpanded = (id: number) => setExpanded((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; });

  async function openPreview() {
    setPlanOpen(true);
    setPlanError(null);
    if (plan) return;
    setPlanLoading(true);
    try { setPlan(await planFn()); } catch (e) { setPlanError(errorText(e)); } finally { setPlanLoading(false); }
  }

  async function doApply() {
    let p = plan;
    if (!p) {
      try { p = await planFn(); setPlan(p); } catch (e) { pushToast({ tone: "err", text: errorText(e) }); return; }
    }
    const ok = await confirmDialog(t("organize.confirmApply", { m: formatInt(p.moves, lang), k: summary.clusters, d: p.mkdirs }), t("organize.apply"));
    if (!ok) return;
    setPlanOpen(false);
    const mkdirs = p.mkdirs;
    try {
      const out = await apply();
      // ApplyOut.applied mkdir'leri de sayar; taşınan dosya ≈ applied − planlanan klasörler
      const moved = Math.max(0, out.applied - mkdirs);
      pushToast({
        tone: out.skipped.length ? "warn" : "ok",
        text: t("organize.applied", { n: formatInt(moved, lang) }) + (out.skipped.length ? ` · ${t("organize.appliedSkipped", { n: out.skipped.length })}` : ""),
        details: skippedLines(out.skipped),
        action: { label: t("organize.undoAction"), onClick: () => void undoBatch(out.batch_id, qc) },
      });
      afterFsChange(qc);
    } catch (e) {
      pushToast({ tone: "err", text: errorText(e) });
    }
  }

  const sortedCards = useMemo(() => {
    // Sıra: onaylı → önerilen → atlanan; "Diğer" en sonda
    const rank = (c: ClusterCard) => (c.noise ? 3 : c.state === "accepted" ? 0 : c.state === "dismissed" ? 2 : 1);
    return [...cards].sort((a, b) => rank(a) - rank(b) || b.size - a.size);
  }, [cards]);

  let body: React.ReactNode;
  if (roots.length === 0) {
    body = <Empty title={t("organize.noRoots")} hint={t("organize.noRootsHint")} />;
  } else if (!embeddingsOk && cards.length === 0) {
    body = <Empty title={t("organize.needEmbeddings")} hint={t("organize.needEmbeddingsHint")} />;
  } else if (running) {
    body = (
      <div className="flex h-full flex-col items-center justify-center gap-3 px-8 text-center">
        <Sparkles size={22} className="text-ai anim-pulse" strokeWidth={1.5} aria-hidden />
        <p className="text-[13px] font-medium text-ink-2">{phaseText}</p>
        <ProgressBar tone="ai" value={progress && progress.total > 0 ? progress.done / progress.total : null} className="w-[320px]" />
        <p className="text-[12px] text-ink-3">{t("organize.subtitle")}</p>
      </div>
    );
  } else if (!loaded) {
    body = <div className="flex h-full items-center justify-center"><Spinner /></div>;
  } else if (cards.length === 0) {
    body = <Empty title={t("organize.empty")} hint={t("organize.emptyHint")} icon={<Sparkles size={22} className="mb-1 text-ai" strokeWidth={1.5} aria-hidden />} />;
  } else {
    body = (
      <div className="grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-3 p-4">
        {sortedCards.map((c) => (
          <ClusterCardView key={c.id} card={c} lang={lang} rootName={rootName} expanded={expanded.has(c.id)} onToggle={() => toggleExpanded(c.id)} />
        ))}
      </div>
    );
  }

  return (
    <>
      <section className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line-2 px-4 narrow:h-12 narrow:px-3">
          <Sparkles size={15} className="text-ai" aria-hidden />
          <h1 className="font-display text-[13.5px] font-semibold text-ink narrow:text-[16px]">{t("organize.title")}</h1>
          <span className="hidden min-w-0 truncate text-[11.5px] text-ink-3 lg:inline">· {t("organize.subtitle")}</span>
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line-2 bg-surface-2/60 px-4 py-2 narrow:px-3">
          <span className="text-[11px] font-semibold uppercase tracking-[0.06em] text-ink-3">{t("organize.scope")}</span>
          <Select value={rootId ?? ""} onChange={(e) => setScope(Number(e.target.value), "")} aria-label={t("organize.root")} disabled={running || !roots.length}>
            {roots.map((r) => <option key={r.id} value={r.id}>{basename(r.path)}</option>)}
          </Select>
          <span className="text-ink-3">/</span>
          <input
            value={prefixInput}
            onChange={(e) => setPrefixInput(e.target.value)}
            onBlur={commitPrefix}
            onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); commitPrefix(); } }}
            placeholder={t("organize.subfolderPlaceholder")}
            aria-label={t("organize.subfolder")}
            disabled={running}
            spellCheck={false}
            className="h-8 w-[220px] rounded-[9px] border border-line bg-surface px-3 text-[13px] text-ink placeholder:text-ink-3 focus:border-accent/60 narrow:h-10 narrow:w-full narrow:text-[14px]"
          />
          <Button variant="primary" onClick={() => void propose()} disabled={!canRun} title={!embeddingsOk ? t("organize.needEmbeddings") : undefined}>
            {running ? <Spinner className="text-accent-fg" /> : <Sparkles size={13} />}
            {running ? t("organize.running") : t("organize.run")}
          </Button>
          {running && (
            <span className="ml-1 flex min-w-0 items-center gap-2 text-[11.5px] tabular-nums text-ink-3">
              <ProgressBar tone="ai" value={progress && progress.total > 0 ? progress.done / progress.total : null} className="w-[140px]" />
              <span className="truncate">{phaseText}</span>
            </span>
          )}
          {root && <span className="ml-auto hidden truncate text-[11.5px] text-ink-3 md:inline" title={root.path}>{tildePath(root.path)}{prefix ? "/" + prefix : ""}</span>}
        </div>

        {error && <p className="mx-4 mt-3 rounded-[8px] border border-err/30 bg-err/10 px-3 py-2 text-[12px] text-err">{error}</p>}

        <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>

        <div className="flex min-h-12 shrink-0 flex-wrap items-center justify-between gap-2 border-t border-line bg-surface-2/80 px-4 py-2 backdrop-blur narrow:px-3">
          <span className={cx("text-[12.5px] tabular-nums", summary.clusters ? "text-ink" : "text-ink-3")}>
            {summary.clusters ? t("organize.selected", { k: formatInt(summary.clusters, lang), m: formatInt(summary.files, lang) }) : t("organize.noneSelected")}
          </span>
          <span className="flex items-center gap-1.5">
            <Button onClick={() => void openPreview()} disabled={!summary.clusters || applying || running}><Eye size={13} />{t("organize.preview")}</Button>
            <Button variant="primary" onClick={() => void doApply()} disabled={!summary.clusters || applying || running}>
              {applying ? <Spinner className="text-accent-fg" /> : <Play size={12} />}{applying ? t("organize.applying") : t("organize.apply")}
            </Button>
          </span>
        </div>
      </section>

      {planOpen && (
        <PlanModal plan={plan} loading={planLoading} error={planError} rootName={rootName} lang={lang} onClose={() => setPlanOpen(false)} onApply={() => void doApply()} applying={applying} />
      )}
    </>
  );
}

function Empty({ title, hint, icon }: { title: string; hint: string; icon?: React.ReactNode }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-1 px-8 text-center">
      {icon}
      <p className="text-[13px] font-medium text-ink-2">{title}</p>
      <p className="max-w-[52ch] text-[12px] text-ink-3">{hint}</p>
    </div>
  );
}
