import { useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowDownWideNarrow, ArrowUpNarrowWide, ChevronRight, CornerLeftUp, LayoutGrid, List, PanelRight, Sparkles } from "lucide-react";
import type { FolderListing, Hit } from "../lib/ipc-contract";
import { call, errorText } from "../lib/ipc";
import { basename } from "../lib/text";
import { formatInt, modKey } from "../lib/format";
import { categoryName, useT } from "../i18n";
import { useIsNarrow } from "../lib/responsive";
import { useAppStore } from "../stores/app";
import { useUiStore, type FolderSortKey } from "../stores/ui";
import { FolderTable } from "../components/FolderTable";
import { FolderGrid } from "../components/FolderGrid";
import { PreviewPane } from "../components/PreviewPane";
import { FolderIcon } from "../components/FileIcon";
import { Button, IconButton, Select, Spinner, cx } from "../components/ui";

const SORT_KEYS: FolderSortKey[] = ["name", "mtime", "size", "kind", "label"];

/**
 * Klasör görünümü: kök › alt klasörler (breadcrumb); liste (sütunlu, başlığa tıklayarak sıralama) veya
 * ızgara (kartlar + görsel küçük resmi). Görünüm ve sıralama `ui` store'unda kalıcı. Sıralama istemci tarafında.
 */
export function FolderScreen() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const rootId = useUiStore((s) => s.folderRootId);
  const prefix = useUiStore((s) => s.folderPrefix);
  const setPrefix = useUiStore((s) => s.setFolderPrefix);
  const openFolder = useUiStore((s) => s.openFolder);
  const openOrganize = useUiStore((s) => s.openOrganize);
  const previewOpen = useUiStore((s) => s.previewOpen);
  const setPreviewOpen = useUiStore((s) => s.setPreviewOpen);
  const narrow = useIsNarrow();
  // Telefonda satıra dokunmak önizlemeyi (tam ekran) açar
  const selectRow = (id: number | null) => { setSelectedId(id); if (narrow && id != null) setPreviewOpen(true); };
  const view = useUiStore((s) => s.folderView);
  const setView = useUiStore((s) => s.setFolderView);
  const sort = useUiStore((s) => s.folderSort);
  const setSort = useUiStore((s) => s.setFolderSort);
  const roots = useAppStore((s) => s.state?.roots ?? []);
  const stats = useAppStore((s) => s.stats);
  const [selectedId, setSelectedId] = useState<number | null>(null);

  const q = useQuery<FolderListing>({
    queryKey: ["folder", rootId, prefix, stats?.files_total, stats?.labels],
    queryFn: () => call("list_folder", { root_id: rootId!, prefix }),
    enabled: rootId != null,
    placeholderData: (prev) => prev,
  });
  const rawFiles = q.data?.files ?? [];
  const rawDirs = q.data?.dirs ?? [];

  const collator = useMemo(() => new Intl.Collator(lang, { numeric: true, sensitivity: "base" }), [lang]);
  const files = useMemo(() => {
    const dir = sort.dir === "asc" ? 1 : -1;
    const labelOf = (h: Hit) => (h.label ? categoryName(h.label.category, lang) : "￿"); // etiketsizler sona
    const kindOf = (h: Hit) => t(`kind.${h.file.kind}`);
    const cmp = (a: Hit, b: Hit): number => {
      switch (sort.key) {
        case "kind": return collator.compare(kindOf(a), kindOf(b)) || collator.compare(a.file.ext ?? "", b.file.ext ?? "");
        case "size": return a.file.size - b.file.size;
        case "mtime": return a.file.mtime_ms - b.file.mtime_ms;
        case "label": return collator.compare(labelOf(a), labelOf(b));
        default: return 0;
      }
    };
    return [...rawFiles].sort((a, b) => {
      const c = cmp(a, b);
      return c ? dir * c : (sort.key === "name" ? dir : 1) * collator.compare(a.file.name, b.file.name);
    });
  }, [rawFiles, sort, collator, lang, t]);
  const dirs = useMemo(() => {
    const dir = sort.dir === "asc" ? 1 : -1;
    return [...rawDirs].sort((a, b) =>
      sort.key === "size" ? dir * (a.file_count - b.file_count) || collator.compare(a.name, b.name) : (sort.key === "name" ? dir : 1) * collator.compare(a.name, b.name),
    );
  }, [rawDirs, sort, collator]);

  useEffect(() => {
    if (selectedId != null && !files.some((h) => h.file.id === selectedId)) setSelectedId(files[0]?.file.id ?? null);
    else if (selectedId == null && files.length) setSelectedId(files[0].file.id);
  }, [files, selectedId]);

  const segments = useMemo(() => (prefix ? prefix.split("/").filter(Boolean) : []), [prefix]);
  const goUp = () => setPrefix(segments.slice(0, -1).join("/"));
  const move = (d: number) => {
    if (!files.length) return;
    const i = files.findIndex((h) => h.file.id === selectedId);
    const n = Math.max(0, Math.min(files.length - 1, (i < 0 ? -1 : i) + d));
    setSelectedId(files[n].file.id);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const tag = (e.target as HTMLElement).tagName;
    if (tag === "INPUT" || tag === "SELECT") return;
    if (e.key === "Backspace" || (e.key === "ArrowUp" && e.metaKey)) { if (segments.length) { e.preventDefault(); goUp(); } }
  };

  if (rootId == null) {
    return (
      <section className="flex min-w-0 flex-1 flex-col items-center justify-center gap-3 px-8 text-center">
        <p className="text-[13px] font-medium text-ink-2">{t("folder.chooseRoot")}</p>
        <p className="-mt-2 text-[12px] text-ink-3">{t("folder.chooseRootHint")}</p>
        <div className="flex flex-wrap justify-center gap-1.5">
          {roots.map((r) => <Button key={r.id} onClick={() => openFolder(r.id)}><FolderIcon size={14} />{basename(r.path)}</Button>)}
        </div>
      </section>
    );
  }

  const root = roots.find((r) => r.id === rootId);
  const sortDirLabel = sort.dir === "asc" ? t("folder.sortAsc") : t("folder.sortDesc");
  const empty = dirs.length === 0 && files.length === 0;

  return (
    <>
      <section className="flex min-w-0 flex-1 flex-col" onKeyDown={onKeyDown}>
        <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-1 border-b border-line-2 px-3 py-1 narrow:gap-y-1.5 narrow:py-2">
          <IconButton onClick={goUp} disabled={!segments.length} aria-label={t("folder.up")} title={`${t("folder.up")} (⌫)`}><CornerLeftUp size={14} /></IconButton>
          <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-0.5 text-[13px] narrow:text-[15px]">
            <button type="button" onClick={() => setPrefix("")} className={cx("flex items-center gap-1.5 rounded-[6px] px-1.5 py-0.5 hover:bg-hover", !segments.length ? "font-semibold text-ink" : "text-ink-2")}>
              <FolderIcon size={15} />{root ? basename(root.path) : "…"}
            </button>
            {segments.map((seg, i) => (
              <span key={i} className="flex min-w-0 items-center gap-0.5">
                <ChevronRight size={12} className="shrink-0 text-ink-3" aria-hidden />
                <button
                  type="button"
                  onClick={() => setPrefix(segments.slice(0, i + 1).join("/"))}
                  aria-current={i === segments.length - 1 ? "location" : undefined}
                  className={cx("truncate rounded-[6px] px-1.5 py-0.5 hover:bg-hover", i === segments.length - 1 ? "font-semibold text-ink" : "text-ink-2")}
                >
                  {seg}
                </button>
              </span>
            ))}
          </nav>
          <span className="ml-auto text-[11.5px] tabular-nums text-ink-3">
            {q.isFetching ? <Spinner /> : q.data ? t("folder.items", { n: formatInt(dirs.length + files.length, lang) }) : ""}
          </span>
          {view === "grid" && (
            <span className="ml-1 flex items-center gap-0.5">
              <Select aria-label={t("folder.sort")} value={sort.key} onChange={(e) => setSort(e.target.value as FolderSortKey, sort.dir)}>
                {SORT_KEYS.map((k) => <option key={k} value={k}>{t(`folder.col.${k}`)}</option>)}
              </Select>
              <IconButton onClick={() => setSort(sort.key)} aria-label={sortDirLabel} title={`${t("folder.sort")}: ${sortDirLabel}`}>
                {sort.dir === "asc" ? <ArrowUpNarrowWide size={14} /> : <ArrowDownWideNarrow size={14} />}
              </IconButton>
            </span>
          )}
          <span role="group" aria-label={t("folder.view")} className="ml-1 flex items-center gap-[1px] rounded-[9px] border border-line p-[2px]">
            <IconButton onClick={() => setView("list")} aria-pressed={view === "list"} aria-label={t("folder.view.list")} title={t("folder.view.list")} className={cx("h-6 w-7 rounded-[7px] narrow:h-7 narrow:w-8", view === "list" && "bg-selection text-ink")}><List size={13} /></IconButton>
            <IconButton onClick={() => setView("grid")} aria-pressed={view === "grid"} aria-label={t("folder.view.grid")} title={t("folder.view.grid")} className={cx("h-6 w-7 rounded-[7px] narrow:h-7 narrow:w-8", view === "grid" && "bg-selection text-ink")}><LayoutGrid size={13} /></IconButton>
          </span>
          <Button size="sm" variant="ghost" onClick={() => openOrganize(rootId, prefix)} title={`${t("folder.organizeHere")} (${modKey}4)`}>
            <Sparkles size={13} className="text-ai" /><span className="narrow:hidden">{t("folder.organizeHere")}</span>
          </Button>
          <IconButton onClick={() => setPreviewOpen(!previewOpen)} aria-pressed={previewOpen} aria-label={t("search.togglePreview")} title={t("search.togglePreview")}>
            <PanelRight size={14} />
          </IconButton>
        </div>
        {q.isError ? (
          <div className="p-4 text-[12px] text-err">{errorText(q.error)}</div>
        ) : empty ? (
          <div className="flex h-40 items-center justify-center text-[12px] text-ink-3">{q.isPending ? <Spinner /> : t("folder.empty")}</div>
        ) : view === "list" ? (
          <FolderTable dirs={dirs} files={files} lang={lang} sort={sort} onSort={(k) => setSort(k)} selectedId={selectedId} onSelect={selectRow} onMove={move} onOpenDir={setPrefix} />
        ) : (
          <FolderGrid dirs={dirs} files={files} lang={lang} selectedId={selectedId} onSelect={selectRow} onOpenDir={setPrefix} />
        )}
      </section>
      {previewOpen && <PreviewPane fileId={selectedId} terms={[]} onClose={() => setPreviewOpen(false)} />}
    </>
  );
}
