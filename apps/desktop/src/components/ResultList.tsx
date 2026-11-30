import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { Hit } from "../lib/ipc-contract";
import { call } from "../lib/ipc";
import { modKey } from "../lib/format";
import { useT } from "../i18n";
import { useUiStore } from "../stores/ui";
import { useIsNarrow } from "../lib/responsive";
import { ContextMenu } from "./ContextMenu";
import { ResultRow, ROW_HEIGHT, ROW_HEIGHT_TOUCH } from "./ResultRow";

export interface ResultListProps {
  hits: Hit[];
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  onMove: (delta: number) => void;
  showRanks?: boolean;
  empty?: ReactNode;
  /** Listenin üstünde sanal olmayan içerik (ör. klasörler). */
  header?: ReactNode;
  headerHeight?: number;
}

/**
 * Sanal sonuç listesi (100k satır için hazır; satır yüksekliği sabit 56 px). Satırlar dosya id'siyle
 * anahtarlanır; hibrit sonuç gelince aynı dosyalar yerinde kalır, yalnızca konumları değişir.
 */
export function ResultList({ hits, selectedId, onSelect, onMove, showRanks, empty, header, headerHeight = 0 }: ResultListProps) {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const parentRef = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; hit: Hit } | null>(null);

  const narrow = useIsNarrow();
  const rowH = narrow ? ROW_HEIGHT_TOUCH : ROW_HEIGHT;
  const virtualizer = useVirtualizer({
    count: hits.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => rowH,
    overscan: 10,
    getItemKey: (i) => hits[i].file.id,
    paddingStart: headerHeight,
  });

  useEffect(() => { virtualizer.measure(); }, [rowH, virtualizer]);

  // Seçili satırı görünür tut
  useEffect(() => {
    if (selectedId == null) return;
    const i = hits.findIndex((h) => h.file.id === selectedId);
    if (i >= 0) virtualizer.scrollToIndex(i, { align: "auto" });
  }, [selectedId, hits, virtualizer]);

  const open = useCallback((hit: Hit) => { void call("open_file", { path: `${hit.file.root_path}/${hit.file.rel_path}` }); }, []);
  const reveal = useCallback((hit: Hit) => { void call("reveal_file", { path: `${hit.file.root_path}/${hit.file.rel_path}` }); }, []);
  const onContextMenu = useCallback((e: MouseEvent, hit: Hit) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, hit }); }, []);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const sel = hits.find((h) => h.file.id === selectedId);
    switch (e.key) {
      case "ArrowDown": e.preventDefault(); onMove(1); break;
      case "ArrowUp": e.preventDefault(); onMove(-1); break;
      case "Home": e.preventDefault(); if (hits[0]) onSelect(hits[0].file.id); break;
      case "End": e.preventDefault(); if (hits.length) onSelect(hits[hits.length - 1].file.id); break;
      case "Enter": if (sel) { e.preventDefault(); if (e.metaKey || e.ctrlKey) reveal(sel); else open(sel); } break;
    }
  }

  const items = virtualizer.getVirtualItems();
  const rankTitles = { fts: t("row.rankFts"), vec: t("row.rankVec") };

  return (
    <div
      ref={parentRef}
      role="listbox"
      aria-label={t("nav.search")}
      aria-activedescendant={selectedId != null ? `row-${selectedId}` : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain pb-2 outline-none focus-visible:shadow-[inset_0_0_0_2px_var(--accent)]"
    >
      {header && <div style={{ height: headerHeight }}>{header}</div>}
      {hits.length === 0 ? (
        empty
      ) : (
        <div style={{ height: virtualizer.getTotalSize() - headerHeight, position: "relative" }}>
          {items.map((vi) => {
            const hit = hits[vi.index];
            return (
              <div
                key={vi.key}
                id={`row-${hit.file.id}`}
                data-index={vi.index}
                className="absolute left-0 right-0 transition-transform duration-200 ease-out"
                style={{ height: rowH, transform: `translateY(${vi.start - headerHeight}px)` }}
              >
                <ResultRow
                  hit={hit}
                  lang={lang}
                  selected={hit.file.id === selectedId}
                  onSelect={onSelect}
                  onOpen={open}
                  onContextMenu={onContextMenu}
                  showRanks={showRanks}
                  rankTitles={rankTitles}
                  style={{ height: rowH }}
                />
              </div>
            );
          })}
        </div>
      )}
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
