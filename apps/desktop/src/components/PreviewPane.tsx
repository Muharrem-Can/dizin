import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, FolderSearch, Sparkles, X, MessageSquare } from "lucide-react";
import type { Label, Preview } from "../lib/ipc-contract";
import { CATEGORIES } from "../lib/ipc-contract";
import { call, errorText, imageSrc, isRemote } from "../lib/ipc";
import { highlightRanges, tildePath, dirname } from "../lib/text";
import { formatBytes, formatDateTime, formatPercent, modKey } from "../lib/format";
import { useT } from "../i18n";
import { useUiStore } from "../stores/ui";
import { useChatStore } from "../stores/chat";
import { useSearchStore } from "../stores/search";
import { FileIcon } from "./FileIcon";
import { LabelBadge } from "./LabelBadge";
import { Button, Eyebrow, Grabber, IconButton, Select, Spinner, cx } from "./ui";

function Highlighted({ text, terms }: { text: string; terms: string[] }) {
  const ranges = useMemo(() => highlightRanges(text, terms), [text, terms]);
  if (!ranges.length) return <>{text}</>;
  const out: React.ReactNode[] = [];
  let last = 0;
  ranges.forEach(([s, e], i) => {
    if (s > last) out.push(text.slice(last, s));
    out.push(<mark key={i}>{text.slice(s, e)}</mark>);
    last = e;
  });
  if (last < text.length) out.push(text.slice(last));
  return <>{out}</>;
}

function KV({ k, v, mono }: { k: string; v: React.ReactNode; mono?: boolean }) {
  return (
    <div className="grid grid-cols-[92px_minmax(0,1fr)] gap-2 py-[4px] text-[12px] narrow:text-[13.5px]">
      <span className="text-ink-3">{k}</span>
      <span className={cx("min-w-0 break-words text-ink", mono && "font-mono text-[11px]")}>{v}</span>
    </div>
  );
}

function SourceLine({ label }: { label: Label }) {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const text =
    label.source === "llm" ? t("label.llm", { p: formatPercent(label.confidence, lang) }) : label.source === "user" ? t("label.user") : t("label.rule");
  return (
    <div className="py-1">
      <div className="flex items-center gap-2">
        <LabelBadge label={label} size="md" />
        <span className="min-w-0 truncate text-[11.5px] text-ink-3" title={text}>{text}</span>
      </div>
      {label.source === "llm" && (
        <p className="mt-1 flex items-start gap-1 text-[11.5px] leading-snug text-ai/90">
          <Sparkles size={10} className="mt-[3px] shrink-0" aria-hidden />
          <span>{t("label.why")}</span>
        </p>
      )}
    </div>
  );
}

/** Sağ önizleme paneli: görsel / metin alıntısı (vurgulu), etiketler, kullanıcı etiketi, bilgi, eylemler. */
export function PreviewPane({ fileId, terms, onClose }: { fileId: number | null; terms: string[]; onClose: () => void }) {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const qc = useQueryClient();
  const [img, setImg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const q = useQuery<Preview>({
    queryKey: ["preview", fileId],
    queryFn: () => call("get_preview", { file_id: fileId! }),
    enabled: fileId != null,
    staleTime: 30_000,
  });
  const p = q.data;

  useEffect(() => {
    let alive = true;
    setImg(null);
    if (p?.image_src) void imageSrc(p.image_src).then((s) => { if (alive) setImg(s); });
    return () => { alive = false; };
  }, [p?.image_src]);

  const path = p ? `${p.file.root_path}/${p.file.rel_path}` : "";
  const userLabel = p?.labels.find((l) => l.source === "user") ?? null;

  async function setUserLabel(category: string | null) {
    if (!p) return;
    setBusy(true);
    setErr(null);
    try {
      await call("set_user_label", { file_id: p.file.id, category });
      await qc.invalidateQueries({ queryKey: ["preview", p.file.id] });
      await qc.invalidateQueries({ queryKey: ["label_counts"] });
      await qc.invalidateQueries({ queryKey: ["folder"] });
      useSearchStore.getState().rerun();
    } catch (e) {
      setErr(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      {/* Telefon: alttan sayfa; arkası karartılır, dokununca kapanır */}
      <button type="button" aria-label={t("preview.close")} onClick={onClose} className="hidden narrow:block fixed inset-0 z-40 bg-ink/40 anim-backdrop" />
      <aside
        className="flex h-full w-[320px] shrink-0 flex-col border-l border-line bg-surface narrow:fixed narrow:inset-x-0 narrow:bottom-0 narrow:top-[8dvh] narrow:z-40 narrow:h-auto narrow:w-full narrow:rounded-t-[20px] narrow:border-l-0 narrow:border-t narrow:shadow-sheet narrow:anim-sheet-up"
        aria-label={t("preview.info")}
      >
        <div className="hidden narrow:block"><Grabber /></div>
        <div className="flex h-9 shrink-0 items-center justify-between px-3 narrow:h-10 narrow:px-4">
          <Eyebrow>{t("preview.info")}</Eyebrow>
          <IconButton onClick={onClose} aria-label={t("preview.close")} title={`${t("preview.close")} (Esc)`}><X size={15} /></IconButton>
        </div>

      {fileId == null ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-1 px-6 text-center">
          <p className="text-[13px] text-ink-2">{t("preview.empty")}</p>
          <p className="text-[11.5px] text-ink-3">{t("preview.emptyHint", { mod: modKey })}</p>
        </div>
      ) : q.isPending ? (
        <div className="flex flex-1 items-center justify-center gap-2 text-[12px] text-ink-3"><Spinner />{t("preview.loading")}</div>
      ) : q.isError ? (
        <div className="p-4 text-[12px] text-err">{errorText(q.error)}</div>
      ) : p ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="px-4 pt-3 pb-[var(--safe-b)] anim-fade-in narrow:px-5" key={p.file.id}>
            <div className="flex items-start gap-2.5">
              <FileIcon kind={p.file.kind} size={26} className="mt-0.5 shrink-0" />
              <div className="min-w-0">
                <h2 className="font-display break-words text-[14px] font-semibold leading-tight tracking-[-0.01em] text-ink narrow:text-[17px]" title={p.file.name}>{p.file.name}</h2>
                {p.title && p.title !== p.file.name && <p className="mt-0.5 text-[12px] text-ink-2">{p.title}</p>}
                <p className="mt-0.5 truncate text-[11px] text-ink-3" title={path}>{tildePath(p.file.root_path)}{dirname(p.file.rel_path) ? "/" + dirname(p.file.rel_path) : ""}</p>
              </div>
            </div>

            <div className="mt-3 flex flex-wrap gap-1.5">
              <Button variant="primary" onClick={() => void call("open_file", { path })} title="↩"><ExternalLink size={13} />{t("preview.open")}</Button>
              {!isRemote && <Button onClick={() => void call("reveal_file", { path })} title={`${modKey}↩`}><FolderSearch size={13} />{t("preview.reveal")}</Button>}
              {p.text_excerpt && <Button onClick={() => { void useChatStore.getState().summarize(p.file.id, p.file.name); useChatStore.getState().setPreview(p.file.id); useUiStore.getState().setScreen("chat"); }} title={t("preview.summarizeHint")}><MessageSquare size={13} />{t("preview.summarize")}</Button>}
            </div>

            {img && (
              <div className="mt-4 overflow-hidden rounded-[12px] border border-line-2 bg-surface-2">
                <img src={img} alt={p.file.name} className="block max-h-[260px] w-full object-contain narrow:max-h-[38dvh]" draggable={false} />
              </div>
            )}

            {p.file.kind !== "image" && (
              <div className="mt-4">
                <h3 className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.07em] text-ink-3">{t("preview.excerpt")}</h3>
                {p.text_excerpt ? (
                  <p className="max-h-[220px] overflow-y-auto whitespace-pre-wrap rounded-[12px] border border-line-2 bg-surface-2 p-3 text-[12px] leading-relaxed text-ink-2 select-text narrow:text-[13.5px]">
                    <Highlighted text={p.text_excerpt} terms={terms} />
                  </p>
                ) : (
                  <p className="text-[12px] text-ink-3">{t("preview.noText")}</p>
                )}
              </div>
            )}

            <div className="mt-4">
              <h3 className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.07em] text-ink-3">{t("preview.labels")}</h3>
              {p.labels.length === 0 && <p className="text-[12px] text-ink-3">—</p>}
              {p.labels.map((l) => <SourceLine key={l.source + l.category} label={l} />)}
              <div className="mt-2 flex items-center gap-1.5">
                <Select
                  aria-label={t("preview.userLabel")}
                  value={userLabel?.category ?? ""}
                  disabled={busy}
                  onChange={(e) => void setUserLabel(e.target.value || null)}
                  className="flex-1 [&>select]:w-full"
                >
                  <option value="">{t("preview.chooseLabel")}</option>
                  {CATEGORIES.map((c) => <option key={c.id} value={c.id}>{c[lang]}</option>)}
                </Select>
                {userLabel && <Button size="md" disabled={busy} onClick={() => void setUserLabel(null)}>{t("preview.removeLabel")}</Button>}
              </div>
              {err && <p className="mt-1 text-[11.5px] text-err">{err}</p>}
            </div>

            <div className="mt-4 mb-4">
              <h3 className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.07em] text-ink-3">{t("preview.info")}</h3>
              <KV k={t("preview.kind")} v={`${t(`kind.${p.file.kind}`)}${p.file.ext ? ` · ${p.file.ext.toUpperCase()}` : ""}`} />
              <KV k={t("preview.size")} v={formatBytes(p.file.size, lang)} />
              <KV k={t("preview.modified")} v={formatDateTime(p.file.mtime_ms, lang)} />
              <KV k={t("preview.path")} v={tildePath(path)} mono />
              {p.lang && <KV k={t("preview.lang")} v={p.lang} />}
              {p.page_count != null && <KV k={t("preview.pages")} v={p.page_count} />}
              <KV
                k={t("preview.embedding")}
                v={p.has_embedding ? <span className="inline-flex items-center gap-1 text-ai"><Sparkles size={11} aria-hidden />{t("common.yes")}</span> : <span className="text-ink-3" title={t("preview.noEmbedding")}>{t("common.no")}</span>}
              />
              {p.exif && Object.keys(p.exif).length > 0 && (
                <>
                  <h3 className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-[0.07em] text-ink-3">{t("preview.exif")}</h3>
                  {Object.entries(p.exif).slice(0, 10).map(([k, v]) => <KV key={k} k={k} v={String(v)} />)}
                </>
              )}
            </div>
          </div>
        </div>
      ) : null}
      </aside>
    </>
  );
}
