import { useEffect, type KeyboardEvent, type RefObject } from "react";
import { Calendar, FileType, FolderTree, HardDrive, Search, Shapes, Sparkles, Tag, X } from "lucide-react";
import type { Chip, ChipKind } from "../lib/ipc-contract";
import { modKey } from "../lib/format";
import { categoryName, useT } from "../i18n";
import { useSearchStore } from "../stores/search";
import { useUiStore } from "../stores/ui";
import { Kbd } from "./Kbd";
import { Spinner, cx } from "./ui";

const CHIP_ICON: Record<ChipKind, typeof Tag> = { ext: FileType, kind: Shapes, date: Calendar, size: HardDrive, path: FolderTree, category: Tag };

function ChipButton({ chip, onRemove, title, label }: { chip: Chip; onRemove: () => void; title?: string; label?: string }) {
  const t = useT();
  const Icon = CHIP_ICON[chip.kind] ?? Tag;
  const tip = title ?? t("search.chipRemove", { source: chip.source });
  return (
    <button
      type="button"
      onClick={onRemove}
      title={tip}
      aria-label={tip}
      className="group inline-flex h-[24px] items-center gap-1 rounded-full bg-accent-soft pl-2 pr-1.5 text-[11.5px] font-medium text-accent transition-colors hover:bg-accent hover:text-accent-fg narrow:h-[30px] narrow:text-[13px]"
    >
      <Icon size={11} strokeWidth={2.2} aria-hidden />
      <span>{label ?? chip.label}</span>
      <X size={11} strokeWidth={2.4} className="opacity-60 group-hover:opacity-100" aria-hidden />
    </button>
  );
}

/**
 * Arama kutusu + çipler. ↑/↓ seçim, Enter aç, ⌘/Ctrl+Enter konumu göster, Esc temizle/önizlemeyi kapat.
 * Odak isteği (⌘K) `ui.focusSearchTick` ile gelir.
 */
export function SearchBox({
  inputRef, onOpen, onReveal,
}: { inputRef: RefObject<HTMLInputElement | null>; onOpen: () => void; onReveal: () => void }) {
  const t = useT();
  const query = useSearchStore((s) => s.query);
  const chips = useSearchStore((s) => s.chips);
  const mode = useSearchStore((s) => s.mode);
  const loading = useSearchStore((s) => s.loading);
  const aiPending = useSearchStore((s) => s.aiPending);
  const setQuery = useSearchStore((s) => s.setQuery);
  const clear = useSearchStore((s) => s.clear);
  const removeChip = useSearchStore((s) => s.removeChip);
  const category = useSearchStore((s) => s.category);
  const setCategory = useSearchStore((s) => s.setCategory);
  const lang = useUiStore((s) => s.lang);
  const moveSelection = useSearchStore((s) => s.moveSelection);
  const focusTick = useUiStore((s) => s.focusSearchTick);
  const previewOpen = useUiStore((s) => s.previewOpen);
  const setPreviewOpen = useUiStore((s) => s.setPreviewOpen);

  useEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    el.focus();
    el.select();
  }, [focusTick, inputRef]);

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    switch (e.key) {
      case "ArrowDown": e.preventDefault(); moveSelection(1); break;
      case "ArrowUp": e.preventDefault(); moveSelection(-1); break;
      case "Enter": e.preventDefault(); if (e.metaKey || e.ctrlKey) onReveal(); else onOpen(); break;
      case "Escape":
        e.preventDefault();
        if (query) clear();
        else if (previewOpen) setPreviewOpen(false);
        break;
    }
  }

  const modeLabel = mode === "hybrid" ? t("search.mode.hybrid") : mode === "fts" ? t("search.mode.fts") : mode === "list" ? t("search.mode.list") : null;

  return (
    <div className="px-4 pt-3 pb-2 narrow:px-3 narrow:pt-3">
      <div
        className={cx(
          "flex h-10 items-center gap-2.5 rounded-[12px] border border-line bg-surface-2 px-3 transition-[box-shadow,border-color,background-color] narrow:h-12 narrow:rounded-[14px] narrow:px-3.5",
          "focus-within:border-accent/50 focus-within:bg-surface focus-within:shadow-[0_0_0_4px_var(--accent-soft)]",
        )}
      >
        <Search size={17} className="shrink-0 text-ink-3" aria-hidden />
        <input
          ref={inputRef}
          type="search"
          role="searchbox"
          aria-label={t("nav.search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          placeholder={t("search.placeholder")}
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          className="min-w-0 flex-1 bg-transparent text-[14px] text-ink placeholder:text-ink-3 narrow:text-[16px] [&::-webkit-search-cancel-button]:hidden"
        />
        {loading && <Spinner />}
        {modeLabel && query && (
          <span
            title={aiPending ? t("search.aiPending") : undefined}
            className={cx(
              "hidden shrink-0 items-center gap-1 rounded-full px-1.5 py-[2px] text-[10.5px] font-medium sm:inline-flex",
              mode === "hybrid" ? "bg-ai-soft text-ai" : "bg-surface-2 text-ink-3",
            )}
          >
            {mode === "hybrid" && <Sparkles size={10} strokeWidth={2.4} aria-hidden />}
            {modeLabel}
          </span>
        )}
        {query ? (
          <button type="button" onClick={clear} aria-label={t("search.clear")} title={`${t("search.clear")} (Esc)`} className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-line text-ink-2 hover:bg-ink-3 hover:text-surface narrow:h-6 narrow:w-6">
            <X size={12} strokeWidth={2.4} />
          </button>
        ) : (
          <span className="hidden shrink-0 items-center gap-0.5 sm:inline-flex" aria-hidden>
            <Kbd>{modKey}</Kbd>
            <Kbd>K</Kbd>
          </span>
        )}
      </div>
      {(chips.length > 0 || category) && (
        <div className="mt-2 flex flex-wrap items-center gap-1.5 anim-fade-in" role="list" aria-label="Filtreler">
          {category && (
            <span role="listitem">
              <ChipButton
                chip={{ kind: "category", label: category, source: "" }}
                label={`${t("search.labelChip")}: ${categoryName(category, lang)}`}
                title={t("search.labelChipRemove")}
                onRemove={() => { setCategory(null); inputRef.current?.focus(); }}
              />
            </span>
          )}
          {chips.map((c, i) => (
            <span key={`${c.kind}:${c.source}:${i}`} role="listitem">
              <ChipButton chip={c} label={c.kind === "category" ? categoryName(c.label, lang) : undefined} onRemove={() => { removeChip(i); inputRef.current?.focus(); }} />
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
