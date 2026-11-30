import { useEffect, useMemo, useRef } from "react";
import { PanelRight, SearchX } from "lucide-react";
import { call } from "../lib/ipc";
import { queryTerms } from "../lib/text";
import { formatInt } from "../lib/format";
import { categoryName, useT } from "../i18n";
import { useIsNarrow } from "../lib/responsive";
import { useAppStore } from "../stores/app";
import { useSearchStore } from "../stores/search";
import { useUiStore } from "../stores/ui";
import { SearchBox } from "../components/SearchBox";
import { ResultList } from "../components/ResultList";
import { PreviewPane } from "../components/PreviewPane";
import { IconButton, Spinner } from "../components/ui";

/** Arama ekranı: kutu + çipler, sanal sonuç listesi, sağda önizleme. */
export function SearchScreen() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const inputRef = useRef<HTMLInputElement>(null);
  const hits = useSearchStore((s) => s.hits);
  const selectedId = useSearchStore((s) => s.selectedId);
  const select = useSearchStore((s) => s.select);
  const moveSelection = useSearchStore((s) => s.moveSelection);
  const mode = useSearchStore((s) => s.mode);
  const ms = useSearchStore((s) => s.ms);
  const text = useSearchStore((s) => s.text);
  const query = useSearchStore((s) => s.query);
  const category = useSearchStore((s) => s.category);
  const loading = useSearchStore((s) => s.loading);
  const error = useSearchStore((s) => s.error);
  const run = useSearchStore((s) => s.run);
  const previewOpen = useUiStore((s) => s.previewOpen);
  const setPreviewOpen = useUiStore((s) => s.setPreviewOpen);
  const narrow = useIsNarrow();
  const roots = useAppStore((s) => s.state?.roots ?? []);
  const terms = useMemo(() => queryTerms(text), [text]);

  useEffect(() => {
    if (mode === null) void run();
  }, [mode, run]);

  const pathOf = () => {
    const h = useSearchStore.getState().selectedHit();
    return h ? `${h.file.root_path}/${h.file.rel_path}` : null;
  };
  const open = () => { const p = pathOf(); if (p) void call("open_file", { path: p }); };
  const reveal = () => { const p = pathOf(); if (p) void call("reveal_file", { path: p }); };

  const empty = (
    <div className="flex h-full flex-col items-center justify-center gap-1 px-8 text-center">
      {mode === null && loading ? (
        <Spinner />
      ) : roots.length === 0 ? (
        <>
          <p className="font-display text-[15px] font-semibold text-ink narrow:text-[17px]">{t("search.empty")}</p>
          <p className="text-[12px] text-ink-3">{t("search.emptyHint")}</p>
        </>
      ) : (
        <>
          <SearchX size={22} className="mb-1 text-ink-3" strokeWidth={1.5} />
          <p className="font-display text-[15px] font-semibold text-ink narrow:text-[17px]">{t("search.noResults")}</p>
          <p className="text-[12px] text-ink-3">{t("search.noResultsHint")}</p>
        </>
      )}
    </div>
  );

  return (
    <>
      <section className="flex min-w-0 flex-1 flex-col">
        <SearchBox inputRef={inputRef} onOpen={open} onReveal={reveal} />
        <div className="flex h-7 items-center justify-between px-4 text-[11.5px] tabular-nums text-ink-3 narrow:px-3 narrow:text-[12.5px]">
          <span>
            {error ? <span className="text-err">{error}</span>
              : mode !== null && !query.trim() && category ? t("search.filteredList", { name: categoryName(category, lang) })
              : mode === "list" ? t("search.recent")
              : mode ? t("search.results", { n: formatInt(hits.length, lang), ms }) : ""}
            {query && mode === "list" && ""}
          </span>
          <IconButton onClick={() => setPreviewOpen(!previewOpen)} aria-pressed={previewOpen} aria-label={t("search.togglePreview")} title={t("search.togglePreview")} className="-mr-1">
            <PanelRight size={14} />
          </IconButton>
        </div>
        <ResultList hits={hits} selectedId={selectedId} onSelect={(id) => { select(id); if (narrow && id != null) setPreviewOpen(true); }} onMove={moveSelection} showRanks={mode !== "list"} empty={empty} />
      </section>
      {previewOpen && <PreviewPane fileId={selectedId} terms={terms} onClose={() => setPreviewOpen(false)} />}
    </>
  );
}
