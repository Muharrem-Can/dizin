import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp, ChevronRight } from "lucide-react";
import type { FolderEntry, Hit } from "../lib/ipc-contract";
import { call } from "../lib/ipc";
import { formatBytes, formatDateTime, formatInt, modKey, type Lang } from "../lib/format";
import { useT } from "../i18n";
import type { FolderSort, FolderSortKey } from "../stores/ui";
import { ContextMenu } from "./ContextMenu";
import { FileIcon, FolderIcon } from "./FileIcon";
import { LabelBadge } from "./LabelBadge";
import { cx } from "./ui";
import { useIsNarrow } from "../lib/responsive";

export const TABLE_ROW = 32;
const HEAD_H = 28;

export interface FolderTableProps {
  dirs: FolderEntry[];
  files: Hit[];
  lang: Lang;
  sort: FolderSort;
  onSort: (key: FolderSortKey) => void;
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  onMove: (delta: number) => void;
  onOpenDir: (rel: string) => void;
}

type Row = { kind: "dir"; dir: FolderEntry } | { kind: "file"; hit: Hit };

// Konteyner sorguları: dar alanda (önizleme açık, küçük pencere) önce Tür/Etiket, sonra Boyut gizlenir; Ad hep kalır.
const GRID = "grid-cols-[minmax(0,1fr)_150px_88px_90px_136px] @max-2xl:grid-cols-[minmax(0,1fr)_88px_136px] @max-md:grid-cols-[minmax(0,1fr)_136px]";
const COL_WIDE = "@max-2xl:hidden";
const COL_MID = "@max-md:hidden";

/** Sütunlu, sıralanabilir klasör listesi (Finder liste görünümü gibi; 32 px satır, sanal). Klasörler üstte. */
export function FolderTable({ dirs, files, lang, sort, onSort, selectedId, onSelect, onMove, onOpenDir }: FolderTableProps) {
  const t = useT();
  const parentRef = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; hit: Hit } | null>(null);
  const narrow = useIsNarrow();
  const rowH = narrow ? 44 : TABLE_ROW;
  const rows: Row[] = [...dirs.map((dir) => ({ kind: "dir", dir }) as Row), ...files.map((hit) => ({ kind: "file", hit }) as Row)];

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => rowH,
    overscan: 12,
    paddingStart: HEAD_H,
    getItemKey: (i) => (rows[i].kind === "dir" ? `d:${(rows[i] as { dir: FolderEntry }).dir.rel_path}` : `f:${(rows[i] as { hit: Hit }).hit.file.id}`),
  });

  useEffect(() => { virtualizer.measure(); }, [rowH, virtualizer]);

  useEffect(() => {
    if (selectedId == null) return;
    const i = rows.findIndex((r) => r.kind === "file" && r.hit.file.id === selectedId);
    if (i >= 0) virtualizer.scrollToIndex(i, { align: "auto" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedId]);

  const open = useCallback((hit: Hit) => { void call("open_file", { path: `${hit.file.root_path}/${hit.file.rel_path}` }); }, []);
  const reveal = useCallback((hit: Hit) => { void call("reveal_file", { path: `${hit.file.root_path}/${hit.file.rel_path}` }); }, []);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const sel = files.find((h) => h.file.id === selectedId);
    switch (e.key) {
      case "ArrowDown": e.preventDefault(); onMove(1); break;
      case "ArrowUp": e.preventDefault(); onMove(-1); break;
      case "Home": e.preventDefault(); if (files[0]) onSelect(files[0].file.id); break;
      case "End": e.preventDefault(); if (files.length) onSelect(files[files.length - 1].file.id); break;
      case "Enter": if (sel) { e.preventDefault(); if (e.metaKey || e.ctrlKey) reveal(sel); else open(sel); } break;
    }
  }

  const Head = ({ k, label, className }: { k: FolderSortKey; label: string; className?: string }) => {
    const active = sort.key === k;
    return (
      <button
        type="button"
        onClick={() => onSort(k)}
        aria-sort={active ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}
        title={`${t("folder.sort")}: ${label} (${active && sort.dir === "asc" ? t("folder.sortDesc") : t("folder.sortAsc")})`}
        className={cx("flex h-full items-center gap-1 truncate px-2 text-left text-[11px] font-semibold uppercase tracking-[0.05em] hover:text-ink", active ? "text-ink" : "text-ink-3", className)}
      >
        <span className="truncate">{label}</span>
        {active && (sort.dir === "asc" ? <ArrowUp size={11} aria-hidden /> : <ArrowDown size={11} aria-hidden />)}
      </button>
    );
  };

  const items = virtualizer.getVirtualItems();
  return (
    <div
      ref={parentRef}
      role="grid"
      aria-rowcount={rows.length}
      aria-activedescendant={selectedId != null ? `row-${selectedId}` : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      className="@container relative min-h-0 flex-1 overflow-y-auto overscroll-contain pb-2 outline-none focus-visible:shadow-[inset_0_0_0_2px_var(--accent)]"
    >
      <div role="row" className={cx("sticky top-0 z-10 grid border-b border-line-2 bg-bg/95 backdrop-blur", GRID)} style={{ height: HEAD_H }}>
        <Head k="name" label={t("folder.col.name")} className="pl-10" />
        <Head k="label" label={t("folder.col.label")} className={COL_WIDE} />
        <Head k="kind" label={t("folder.col.kind")} className={COL_WIDE} />
        <Head k="size" label={t("folder.col.size")} className={cx("justify-end", COL_MID)} />
        <Head k="mtime" label={t("folder.col.mtime")} className="justify-end pr-3" />
      </div>
      <div style={{ height: virtualizer.getTotalSize() - HEAD_H, position: "relative" }}>
        {items.map((vi) => {
          const row = rows[vi.index];
          const style = { height: rowH, transform: `translateY(${vi.start - HEAD_H}px)` };
          if (row.kind === "dir") {
            const d = row.dir;
            return (
              <div key={vi.key} role="row" className="absolute left-0 right-0" style={style}>
                <button
                  type="button"
                  onClick={() => onOpenDir(d.rel_path)}
                  className={cx("mx-2 grid h-full w-[calc(100%-16px)] items-center rounded-[6px] text-left text-[13px] text-ink hover:bg-hover focus-visible:bg-hover", GRID)}
                >
                  <span className="flex min-w-0 items-center gap-2.5 pl-2"><FolderIcon size={17} className="shrink-0" /><span className="truncate font-medium">{d.name}</span><ChevronRight size={12} className="shrink-0 text-ink-3" aria-hidden /></span>
                  <span className={COL_WIDE} />
                  <span className={cx("px-2 text-[12px] text-ink-3", COL_WIDE)}>{t("folder.dir")}</span>
                  <span className={cx("px-2 text-right text-[12px] tabular-nums text-ink-3", COL_MID)}>{t("folder.items", { n: formatInt(d.file_count, lang) })}</span>
                  <span />
                </button>
              </div>
            );
          }
          const h = row.hit;
          const f = h.file;
          const selected = f.id === selectedId;
          return (
            <div
              key={vi.key}
              id={`row-${f.id}`}
              role="row"
              aria-selected={selected}
              className="absolute left-0 right-0"
              style={style}
              onMouseDown={(e) => { if (e.button === 0) onSelect(f.id); }}
              onDoubleClick={() => open(h)}
              onContextMenu={(e: MouseEvent) => { e.preventDefault(); onSelect(f.id); setMenu({ x: e.clientX, y: e.clientY, hit: h }); }}
            >
              <div className={cx("mx-2 grid h-full cursor-default items-center rounded-[6px] text-[13px] transition-colors duration-100", GRID, selected ? "bg-selection" : "hover:bg-hover")}>
                <span className="flex min-w-0 items-center gap-2.5 pl-2"><FileIcon kind={f.kind} size={17} /><span className="truncate text-ink">{f.name}</span>{h.title && h.title !== f.name && <span className="hidden min-w-0 truncate text-[12px] text-ink-3 lg:inline">· {h.title}</span>}</span>
                <span className={cx("min-w-0 px-2", COL_WIDE)}>{h.label && <LabelBadge label={h.label} />}</span>
                <span className={cx("truncate px-2 text-[12px] text-ink-2", COL_WIDE)}>{t(`kind.${f.kind}`)}{f.ext ? <span className="text-ink-3"> · {f.ext.toUpperCase()}</span> : null}</span>
                <span className={cx("px-2 text-right text-[12px] tabular-nums text-ink-2", COL_MID)}>{formatBytes(f.size, lang)}</span>
                <span className="pr-3 text-right text-[12px] tabular-nums text-ink-2">{formatDateTime(f.mtime_ms, lang)}</span>
              </div>
            </div>
          );
        })}
      </div>
      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          items={[
            { label: t("row.open"), hint: "↩", onSelect: () => open(menu.hit) },
            { label: t("row.reveal"), hint: `${modKey}↩`, onSelect: () => reveal(menu.hit) },
          ]}
        />
      )}
    </div>
  );
}
