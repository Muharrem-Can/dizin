import { memo, type CSSProperties, type MouseEvent } from "react";
import type { Hit } from "../lib/ipc-contract";
import { basename, dirname } from "../lib/text";
import { formatBytes, formatDate, type Lang } from "../lib/format";
import { FileIcon } from "./FileIcon";
import { LabelBadge } from "./LabelBadge";
import { cx } from "./ui";

export const ROW_HEIGHT = 56;
/** Dokunmatik (dar ekran) satır yüksekliği. */
export const ROW_HEIGHT_TOUCH = 66;

export interface ResultRowProps {
  hit: Hit;
  lang: Lang;
  selected: boolean;
  onSelect: (id: number) => void;
  onOpen: (hit: Hit) => void;
  onContextMenu?: (e: MouseEvent, hit: Hit) => void;
  style?: CSSProperties;
  showRanks?: boolean;
  rankTitles?: { fts: string; vec: string };
}

/** Sonuç / klasör satırı. Sabit 56 px; sanal listede ve klasör görünümünde aynı bileşen. */
export const ResultRow = memo(function ResultRow({ hit, lang, selected, onSelect, onOpen, onContextMenu, style, showRanks, rankTitles }: ResultRowProps) {
  const f = hit.file;
  const dir = dirname(f.rel_path);
  const folder = `${basename(f.root_path)}${dir ? "/" + dir : ""}`;
  const title = hit.title && hit.title !== f.name ? hit.title : null;

  return (
    <div
      role="option"
      aria-selected={selected}
      data-id={f.id}
      style={style}
      onMouseDown={(e) => { if (e.button === 0) onSelect(f.id); }}
      onDoubleClick={() => onOpen(hit)}
      onContextMenu={(e) => { onSelect(f.id); onContextMenu?.(e, hit); }}
      className={cx(
        "mx-2 grid cursor-default grid-cols-[24px_minmax(0,1fr)_auto] items-center gap-3 rounded-[10px] px-2.5 transition-colors duration-150 narrow:mx-1.5 narrow:grid-cols-[28px_minmax(0,1fr)_auto] narrow:px-3",
        selected ? "bg-selection" : "hover:bg-hover",
      )}
    >
      <FileIcon kind={f.kind} size={20} className="narrow:h-6 narrow:w-6" />
      <div className="min-w-0">
        <div className="flex min-w-0 items-baseline gap-1.5">
          <span className="truncate text-[13px] font-medium text-ink narrow:text-[15px]">{f.name}</span>
          {title && <span className="hidden min-w-0 truncate text-[12px] text-ink-2 md:inline">· {title}</span>}
        </div>
        <div className="mt-[1px] flex min-w-0 items-center gap-1 text-[11.5px] tabular-nums text-ink-3 narrow:text-[12.5px]">
          <span className="truncate">{folder}</span>
          <span aria-hidden>·</span>
          <span className="shrink-0">{formatDate(f.mtime_ms, lang)}</span>
          <span aria-hidden>·</span>
          <span className="shrink-0">{formatBytes(f.size, lang)}</span>
          {f.ext && (
            <>
              <span aria-hidden>·</span>
              <span className="shrink-0 uppercase">{f.ext}</span>
            </>
          )}
        </div>
      </div>
      <div className="flex shrink-0 flex-col items-end gap-[3px]">
        {hit.label && <LabelBadge label={hit.label} />}
        {showRanks && (hit.rank_fts != null || hit.rank_vec != null) && (
          <span className="flex gap-1.5 font-mono text-[10px] leading-none text-ink-3">
            {hit.rank_fts != null && <span title={rankTitles?.fts}>fts {hit.rank_fts}</span>}
            {hit.rank_vec != null && <span title={rankTitles?.vec} className="text-ai/80">vec {hit.rank_vec}</span>}
          </span>
        )}
      </div>
    </div>
  );
});
