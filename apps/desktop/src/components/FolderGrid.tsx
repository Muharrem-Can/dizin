import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { FolderEntry, Hit } from "../lib/ipc-contract";
import { call, imageSrc } from "../lib/ipc";
import { formatBytes, formatDate, formatInt, modKey, type Lang } from "../lib/format";
import { useT } from "../i18n";
import { ContextMenu } from "./ContextMenu";
import { FileIcon, FolderIcon } from "./FileIcon";
import { cx } from "./ui";

const CARD_W = 148;
const CARD_H = 156;
const GAP = 10;
const IMAGE_EXTS = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"]);

export interface FolderGridProps {
  dirs: FolderEntry[];
  files: Hit[];
  lang: Lang;
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  onOpenDir: (rel: string) => void;
}

type Cell = { kind: "dir"; dir: FolderEntry } | { kind: "file"; hit: Hit };

/** Görsel küçük resmi: asset protokolü (Tauri) veya mock'ta ikon. Hata/yoksa ikona düşer. */
function Thumb({ hit }: { hit: Hit }) {
  const f = hit.file;
  const isImage = f.kind === "image" && f.ext != null && IMAGE_EXTS.has(f.ext);
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let alive = true;
    if (isImage) void imageSrc(`${f.root_path}/${f.rel_path}`).then((s) => { if (alive) setSrc(s); });
    return () => { alive = false; };
  }, [isImage, f.root_path, f.rel_path]);
  if (isImage && src && !failed) {
    return <img src={src} alt="" loading="lazy" decoding="async" onError={() => setFailed(true)} className="h-full w-full rounded-[6px] object-cover" />;
  }
  return <div className="flex h-full w-full items-center justify-center"><FileIcon kind={f.kind} size={40} /></div>;
}

/** Kart ızgarası (sanal: satır başına sütun sayısı genişlikten). Klasörler önce. */
export function FolderGrid({ dirs, files, lang, selectedId, onSelect, onOpenDir }: FolderGridProps) {
  const t = useT();
  const parentRef = useRef<HTMLDivElement>(null);
  const [cols, setCols] = useState(4);
  const [menu, setMenu] = useState<{ x: number; y: number; hit: Hit } | null>(null);
  const cells: Cell[] = useMemo(() => [...dirs.map((dir) => ({ kind: "dir", dir }) as Cell), ...files.map((hit) => ({ kind: "file", hit }) as Cell)], [dirs, files]);
  const rowCount = Math.ceil(cells.length / cols);

  useLayoutEffect(() => {
    const el = parentRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setCols(Math.max(1, Math.floor((el.clientWidth - GAP) / (CARD_W + GAP)))));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const virtualizer = useVirtualizer({ count: rowCount, getScrollElement: () => parentRef.current, estimateSize: () => CARD_H + GAP, overscan: 3 });

  const open = useCallback((hit: Hit) => { void call("open_file", { path: `${hit.file.root_path}/${hit.file.rel_path}` }); }, []);
  const reveal = useCallback((hit: Hit) => { void call("reveal_file", { path: `${hit.file.root_path}/${hit.file.rel_path}` }); }, []);

  useEffect(() => {
    if (selectedId == null) return;
    const i = cells.findIndex((c) => c.kind === "file" && c.hit.file.id === selectedId);
    if (i >= 0) virtualizer.scrollToIndex(Math.floor(i / cols), { align: "auto" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedId, cols]);

  function moveBy(delta: number) {
    if (!files.length) return;
    const i = files.findIndex((h) => h.file.id === selectedId);
    const n = Math.max(0, Math.min(files.length - 1, (i < 0 ? 0 : i) + delta));
    onSelect(files[n].file.id);
  }
  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const sel = files.find((h) => h.file.id === selectedId);
    switch (e.key) {
      case "ArrowRight": e.preventDefault(); moveBy(1); break;
      case "ArrowLeft": e.preventDefault(); moveBy(-1); break;
      case "ArrowDown": e.preventDefault(); moveBy(cols); break;
      case "ArrowUp": e.preventDefault(); moveBy(-cols); break;
      case "Enter": if (sel) { e.preventDefault(); if (e.metaKey || e.ctrlKey) reveal(sel); else open(sel); } break;
    }
  }

  return (
    <div
      ref={parentRef}
      role="grid"
      tabIndex={0}
      onKeyDown={onKeyDown}
      aria-activedescendant={selectedId != null ? `card-${selectedId}` : undefined}
      className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-3 outline-none focus-visible:shadow-[inset_0_0_0_2px_var(--accent)]"
    >
      <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
        {virtualizer.getVirtualItems().map((vr) => (
          <div key={vr.key} role="row" className="absolute left-0 right-0 flex gap-[10px] px-[5px]" style={{ height: CARD_H, transform: `translateY(${vr.start + GAP}px)` }}>
            {cells.slice(vr.index * cols, vr.index * cols + cols).map((cell) => {
              if (cell.kind === "dir") {
                const d = cell.dir;
                return (
                  <button
                    key={`d:${d.rel_path}`}
                    type="button"
                    onClick={() => onOpenDir(d.rel_path)}
                    className="flex flex-col items-center gap-1.5 rounded-[10px] border border-transparent p-2 text-center hover:bg-hover focus-visible:bg-hover"
                    style={{ width: CARD_W, height: CARD_H }}
                  >
                    <div className="flex h-[88px] w-full items-center justify-center"><FolderIcon size={48} /></div>
                    <span className="line-clamp-2 w-full text-[12px] leading-tight text-ink">{d.name}</span>
                    <span className="text-[11px] tabular-nums text-ink-3">{t("folder.items", { n: formatInt(d.file_count, lang) })}</span>
                  </button>
                );
              }
              const h = cell.hit;
              const f = h.file;
              const selected = f.id === selectedId;
              return (
                <div
                  key={`f:${f.id}`}
                  id={`card-${f.id}`}
                  role="gridcell"
                  aria-selected={selected}
                  onMouseDown={(e) => { if (e.button === 0) onSelect(f.id); }}
                  onDoubleClick={() => open(h)}
                  onContextMenu={(e: MouseEvent) => { e.preventDefault(); onSelect(f.id); setMenu({ x: e.clientX, y: e.clientY, hit: h }); }}
                  title={`${f.name}\n${formatDate(f.mtime_ms, lang)} · ${formatBytes(f.size, lang)}`}
                  className={cx("flex cursor-default flex-col items-center gap-1.5 rounded-[10px] border p-2 text-center transition-colors duration-100", selected ? "border-accent/40 bg-selection" : "border-transparent hover:bg-hover")}
                  style={{ width: CARD_W, height: CARD_H }}
                >
                  <div className="h-[88px] w-full overflow-hidden rounded-[6px] bg-hover/60"><Thumb hit={h} /></div>
                  <span className="line-clamp-2 w-full text-[12px] leading-tight text-ink">{f.name}</span>
                  <span className="text-[11px] tabular-nums text-ink-3">{formatDate(f.mtime_ms, lang)} · {formatBytes(f.size, lang)}</span>
                </div>
              );
            })}
          </div>
        ))}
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
