import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { MessageSquare, Send, Square, PanelRight, Plus, History, X } from "lucide-react";
import type { Hit } from "../lib/ipc-contract";
import { call } from "../lib/ipc";
import { formatDate, formatDateTime } from "../lib/format";
import { useT } from "../i18n";
import { useAppStore } from "../stores/app";
import { useChatStore, type ChatMessage } from "../stores/chat";
import { useUiStore } from "../stores/ui";
import { useIsNarrow } from "../lib/responsive";
import { PreviewPane } from "../components/PreviewPane";
import { FileIcon } from "../components/FileIcon";
import { LabelBadge } from "../components/LabelBadge";
import { Button, IconButton, Spinner, cx } from "../components/ui";

/** Yanıt metnindeki [n] kaynak numaralarını tıklanabilir yapar. */
function AnswerText({ text: raw, sources, onCite }: { text: string; sources: Hit[] | undefined; onCite: (h: Hit) => void }) {
  // Model ara sıra markdown kalın/başlık işareti koyuyor; düz metin göster
  const text = raw.replace(/\*\*/g, "").replace(/^#{1,4}\s+/gm, "");
  const parts = text.split(/(\[\d+(?:\]\[\d+)*\])/g);
  return (
    <span className="whitespace-pre-wrap break-words">
      {parts.map((p, i) => {
        const nums = p.match(/^\[(\d+(?:\]\[\d+)*)\]$/)?.[1]?.split("][").map(Number);
        if (!nums || !sources?.length) return <span key={i}>{p}</span>;
        return (
          <span key={i}>
            {nums.map((n, j) => {
              const h = sources[n - 1];
              return h ? (
                <button key={j} type="button" onClick={() => onCite(h)} title={h.file.name} className="mx-[1px] inline-flex h-[16px] min-w-[16px] items-center justify-center rounded-[4px] bg-accent-soft px-1 align-text-bottom font-mono text-[10.5px] font-semibold text-accent hover:bg-accent hover:text-accent-fg">{n}</button>
              ) : <span key={j}>[{n}]</span>;
            })}
          </span>
        );
      })}
    </span>
  );
}

function SourceCard({ hit, index, active, onClick }: { hit: Hit; index: number; active: boolean; onClick: () => void }) {
  const lang = useUiStore((s) => s.lang);
  const f = hit.file;
  return (
    <button
      type="button"
      onClick={onClick}
      onDoubleClick={() => void call("open_file", { path: `${f.root_path}/${f.rel_path}` })}
      title={`${f.root_path}/${f.rel_path}`}
      className={cx("flex w-full items-center gap-2 rounded-[8px] border px-2 py-1.5 text-left transition-colors", active ? "border-accent/40 bg-selection" : "border-line-2 bg-surface hover:bg-hover")}
    >
      <span className="flex h-[18px] min-w-[18px] items-center justify-center rounded-[4px] bg-accent-soft font-mono text-[10.5px] font-semibold text-accent">{index}</span>
      <FileIcon kind={f.kind} size={16} />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[12.5px] text-ink">{f.name}</span>
        <span className="block truncate text-[11px] text-ink-3">{hit.title && hit.title !== f.name ? `${hit.title} · ` : ""}{formatDate(f.mtime_ms, lang)}</span>
      </span>
      {hit.label && <LabelBadge label={hit.label} />}
    </button>
  );
}

function Message({ m, onCite, previewId }: { m: ChatMessage; onCite: (h: Hit) => void; previewId: number | null }) {
  const t = useT();
  const user = m.role === "user";
  return (
    <div className={cx("flex", user ? "justify-end" : "justify-start")}>
      <div className={cx("max-w-[78%] rounded-[16px] px-3.5 py-2.5 text-[13.5px] leading-relaxed narrow:max-w-[90%] narrow:text-[15px]", user ? "rounded-br-[6px] bg-accent text-accent-fg" : "rounded-bl-[6px] border border-line-2 bg-surface-2 text-ink")}>
        {user ? (
          <span className="whitespace-pre-wrap break-words">{m.text}</span>
        ) : (
          <>
            {m.error === "no_ai" ? (
              <span className="text-ink-2">{t("chat.noAi")}</span>
            ) : m.error && m.error !== "cancelled" ? (
              <span className="text-err">{t("chat.error", { e: m.error })}</span>
            ) : (
              <AnswerText text={m.text} sources={m.sources} onCite={onCite} />
            )}
            {m.streaming && <span className="ml-1 inline-block h-[13px] w-[7px] animate-pulse rounded-[2px] bg-ink-3 align-middle" aria-label={t("chat.thinking")} />}
            {m.error === "cancelled" && <span className="text-ink-3">{t("chat.cancelled")}</span>}
            {!!m.sources?.length && (
              <div className="mt-2.5 border-t border-line-2 pt-2">
                <div className="mb-1 text-[10.5px] font-semibold uppercase tracking-[0.05em] text-ink-3">{t("chat.sources")}</div>
                <div className="flex flex-col gap-1">
                  {m.sources.map((h, i) => <SourceCard key={h.file.id} hit={h} index={i + 1} active={previewId === h.file.id} onClick={() => onCite(h)} />)}
                </div>
              </div>
            )}
            {m.ms != null && !m.streaming && <div className="mt-1.5 text-[10.5px] text-ink-3">{t("chat.took", { s: (m.ms / 1000).toFixed(1) })}{m.chunks ? ` · ${t("chat.chunksRead", { n: m.chunks })}` : ""}</div>}
          </>
        )}
      </div>
    </div>
  );
}

/** Sohbet ekranı: sorular dosyalardan alıntılarla yanıtlanır; kaynak kartı → önizleme. */
export function ChatScreen() {
  const t = useT();
  const messages = useChatStore((s) => s.messages);
  const busy = useChatStore((s) => s.busy);
  const ask = useChatStore((s) => s.ask);
  const cancel = useChatStore((s) => s.cancel);
  const clear = useChatStore((s) => s.clear);
  const previewId = useChatStore((s) => s.previewId);
  const setPreview = useChatStore((s) => s.setPreview);
  const threads = useChatStore((s) => s.threads);
  const threadId = useChatStore((s) => s.threadId);
  const progress = useChatStore((s) => s.progress);
  const loadThreads = useChatStore((s) => s.loadThreads);
  const openThread = useChatStore((s) => s.openThread);
  const deleteThread = useChatStore((s) => s.deleteThread);
  const lang = useUiStore((s) => s.lang);
  const [threadsOpen, setThreadsOpen] = useState(false);
  useEffect(() => { void loadThreads(); }, [loadThreads]);
  const previewOpen = useUiStore((s) => s.previewOpen);
  const setPreviewOpen = useUiStore((s) => s.setPreviewOpen);
  const ai = useAppStore((s) => s.ai);
  const modelsReady = useAppStore((s) => s.state?.models_ready ?? false);
  const narrow = useIsNarrow();
  const [draft, setDraft] = useState("");
  const listRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => { listRef.current?.scrollTo({ top: listRef.current.scrollHeight }); }, [messages]);
  useEffect(() => { inputRef.current?.focus(); }, []);

  const send = () => {
    const q = draft.trim();
    if (!q || busy) return;
    setDraft("");
    void ask(q);
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); }
    if (e.key === "Escape" && busy) { e.preventDefault(); void cancel(); }
  };
  const cite = (h: Hit) => { setPreview(h.file.id); setPreviewOpen(true); };
  const examples = [t("chat.ex1"), t("chat.ex2"), t("chat.ex3")];

  return (
    <>
      <section className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line-2 px-4 narrow:h-12 narrow:px-3">
          <MessageSquare size={15} className="text-ai" />
          <span className="font-display text-[13.5px] font-semibold text-ink narrow:text-[16px]">{t("nav.chat")}</span>
          <span className="text-[11.5px] text-ink-3 narrow:hidden">· {t("chat.subtitle")}</span>
          <span className="ml-auto" />
          <IconButton onClick={() => setThreadsOpen((v) => !v)} aria-pressed={threadsOpen} aria-label={t("chat.history")} title={t("chat.history")}><History size={14} /></IconButton>
          {messages.length > 0 && <IconButton onClick={clear} aria-label={t("chat.new")} title={t("chat.new")}><Plus size={14} /></IconButton>}
          <IconButton onClick={() => setPreviewOpen(!previewOpen)} aria-pressed={previewOpen} aria-label={t("search.togglePreview")} title={t("search.togglePreview")}><PanelRight size={14} /></IconButton>
        </div>
        <div className="relative flex min-h-0 flex-1">
        {threadsOpen && (
          <aside className="flex w-[220px] shrink-0 flex-col border-r border-line-2 bg-surface narrow:absolute narrow:inset-y-0 narrow:left-0 narrow:z-20 narrow:w-[min(80vw,300px)] narrow:shadow-sheet narrow:anim-drawer-in">
            <div className="flex h-8 items-center px-3 text-[11px] font-semibold uppercase tracking-[0.05em] text-ink-3">{t("chat.history")}</div>
            <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-2">
              {threads.length === 0 && <p className="px-2 py-1 text-[12px] text-ink-3">{t("chat.noHistory")}</p>}
              {threads.map((th) => (
                <div key={th.id} className={cx("group flex items-center gap-1 rounded-[6px] px-2 py-1 text-[12.5px] hover:bg-hover", threadId === th.id && "bg-selection")}>
                  <button type="button" onClick={() => void openThread(th.id)} className="min-w-0 flex-1 text-left">
                    <span className="block truncate text-ink">{th.title}</span>
                    <span className="block text-[10.5px] text-ink-3">{formatDateTime(th.updated_at, lang)}</span>
                  </button>
                  <IconButton onClick={() => void deleteThread(th.id)} aria-label={t("chat.deleteThread")} title={t("chat.deleteThread")} className="h-5 w-5 opacity-0 group-hover:opacity-100 hover:text-err"><X size={12} /></IconButton>
                </div>
              ))}
            </div>
          </aside>
        )}
        <div ref={listRef} className="min-h-0 flex-1 overflow-y-auto px-5 py-4 narrow:px-3">
          {messages.length === 0 ? (
            <div className="mx-auto mt-16 max-w-[520px] text-center narrow:mt-8">
              <MessageSquare size={28} className="mx-auto mb-3 text-ink-3" />
              <p className="font-display text-[16px] font-semibold text-ink narrow:text-[19px]">{t("chat.emptyTitle")}</p>
              <p className="mt-1 text-[12.5px] text-ink-3">{t("chat.emptyHint")}</p>
              {!modelsReady && <p className="mt-3 text-[12px] text-warn">{t("chat.noAi")}</p>}
              <div className="mt-5 flex flex-wrap justify-center gap-1.5">
                {examples.map((ex) => <Button key={ex} size="sm" onClick={() => { setDraft(ex); inputRef.current?.focus(); }}>{ex}</Button>)}
              </div>
            </div>
          ) : (
            <div className="mx-auto flex max-w-[820px] flex-col gap-3">
              {messages.map((m) => <Message key={m.id} m={m} onCite={cite} previewId={previewId} />)}
            </div>
          )}
        </div>
        </div>
        <div className="shrink-0 border-t border-line-2 px-4 py-3 narrow:px-3 narrow:py-2">
          <div className="mx-auto flex max-w-[820px] items-end gap-2 rounded-[14px] border border-line bg-surface-2 px-3 py-2 focus-within:border-accent/50 focus-within:bg-surface focus-within:shadow-[0_0_0_4px_var(--accent-soft)]">
            <textarea
              ref={inputRef}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={onKey}
              rows={1}
              placeholder={narrow ? t("chat.placeholderShort") : t("chat.placeholder")}
              spellCheck={false}
              className="max-h-[140px] min-h-[24px] flex-1 resize-none bg-transparent text-[13.5px] text-ink outline-none placeholder:text-ink-3 narrow:text-[16px]"
              style={{ height: Math.min(140, 24 + (draft.split("\n").length - 1) * 20) }}
            />
            {busy ? (
              <IconButton onClick={() => void cancel()} aria-label={t("chat.stop")} title={`${t("chat.stop")} (Esc)`} className="text-err"><Square size={14} /></IconButton>
            ) : (
              <IconButton onClick={send} disabled={!draft.trim()} aria-label={t("chat.send")} title={`${t("chat.send")} (↩)`} className="text-accent"><Send size={15} /></IconButton>
            )}
          </div>
          <div className="mx-auto mt-1 max-w-[820px] text-[10.5px] text-ink-3">
            {busy ? <span className="inline-flex items-center gap-1"><Spinner /> {progress ? t("chat.reading", { step: progress.step, total: progress.total }) : t("chat.thinking")}</span> : t("chat.footer", { state: ai.state === "ready" ? t("status.ai.ready") : t("status.ai.idle") })}
          </div>
        </div>
      </section>
      {previewOpen && <PreviewPane fileId={previewId} terms={[]} onClose={() => setPreviewOpen(false)} />}
    </>
  );
}
