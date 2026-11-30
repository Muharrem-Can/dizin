import { useState, type MouseEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { Copy, FolderOpen, MessageSquare, Plus, Search, Settings, Sparkles, Tag, Undo2, Upload, X } from "lucide-react";
import { call, confirmDialog, errorText, isRemote, pickDirectory, uploadFile } from "../lib/ipc";
import { basename } from "../lib/text";
import { formatInt, modKey } from "../lib/format";
import { useT, categoryName } from "../i18n";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { useSearchStore } from "../stores/search";
import { ContextMenu, type MenuItem } from "./ContextMenu";
import { Kbd } from "./Kbd";
import { Eyebrow, IconButton, Spinner, cx } from "./ui";

function SectionTitle({ children, action }: { children: string; action?: React.ReactNode }) {
  return (
    <div className="mt-5 mb-1 flex h-5 items-center justify-between px-2.5">
      <Eyebrow>{children}</Eyebrow>
      {action}
    </div>
  );
}

/** Gezinti ögesi; etkin olanda solda "dizin sekmesi" çentiği. */
function Item({
  icon, label, active, onClick, onContextMenu, trailing, disabled, title, kbd,
}: {
  icon: React.ReactNode; label: string; active?: boolean; onClick?: () => void; onContextMenu?: (e: MouseEvent) => void;
  trailing?: React.ReactNode; disabled?: boolean; title?: string; kbd?: string;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      title={title}
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      onContextMenu={onContextMenu}
      className={cx(
        "group relative flex h-[30px] w-full items-center gap-2.5 rounded-[9px] px-2.5 text-left text-[13px] transition-colors narrow:h-[42px] narrow:text-[15px]",
        active ? "bg-accent-soft font-medium text-ink" : "text-ink-2 hover:bg-hover hover:text-ink",
        disabled && "cursor-default opacity-50 hover:bg-transparent",
      )}
    >
      <span aria-hidden className={cx("absolute left-0 top-1/2 h-4 w-[3px] -translate-y-1/2 rounded-r-full bg-accent transition-opacity", active ? "opacity-100" : "opacity-0")} />
      <span className={cx("flex w-4 shrink-0 items-center justify-center", active ? "text-accent" : "text-ink-3 group-hover:text-ink-2")}>{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {trailing}
      {kbd && <Kbd className="opacity-0 group-hover:opacity-100 narrow:hidden">{kbd}</Kbd>}
    </button>
  );
}

/** Kenar çubuğu: Arama · Kökler · Etiketler · Araçlar · Ayarlar. */
export function Sidebar({ onClose }: { onClose?: () => void } = {}) {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const screen = useUiStore((s) => s.screen);
  const folderRootId = useUiStore((s) => s.folderRootId);
  const openFolder = useUiStore((s) => s.openFolder);
  const setScreen = useUiStore((s) => s.setScreen);
  const openOrganize = useUiStore((s) => s.openOrganize);
  const focusSearch = useUiStore((s) => s.focusSearch);
  const state = useAppStore((s) => s.state);
  const indexing = useAppStore((s) => s.indexing);
  const refresh = useAppStore((s) => s.refresh);
  const removeRoot = useAppStore((s) => s.removeRoot);
  const removingRootIds = useAppStore((s) => s.removingRootIds);
  const activeCategory = useSearchStore((s) => s.category);
  const toggleCategory = useSearchStore((s) => s.toggleCategory);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [adding, setAdding] = useState(false);
  const [uploading, setUploading] = useState(false);
  const pushToast = useUiStore((s) => s.pushToast);
  const [err, setErr] = useState<string | null>(null);

  const stats = useAppStore((s) => s.stats);
  // stats-changed ile (etiket sayısı değişince) yeniden çekilir
  const labels = useQuery({ queryKey: ["label_counts", stats?.labels, stats?.files_total], queryFn: () => call("label_counts", {}), placeholderData: (prev) => prev });
  const roots = state?.roots ?? [];

  async function addRoot() {
    setAdding(true);
    setErr(null);
    try {
      const path = await pickDirectory(t("sidebar.addRoot"));
      if (path) await call("add_root", { path });
      await refresh();
    } catch (e) {
      setErr(errorText(e));
    } finally {
      setAdding(false);
    }
  }

  function rootMenu(e: MouseEvent, id: number, path: string) {
    e.preventDefault();
    setMenu({
      x: e.clientX, y: e.clientY,
      items: [
        { label: t("sidebar.browse"), onSelect: () => openFolder(id) },
        { label: t("row.reveal"), onSelect: () => void call("reveal_file", { path }) },
        { label: t("sidebar.rescan"), onSelect: () => void call("rescan", { root_id: id }) },
        {
          label: t("sidebar.remove"), danger: true,
          onSelect: () => {
            void confirmDialog(t("common.confirmRemoveRoot", { name: basename(path) }), t("sidebar.remove")).then((ok) => {
              if (ok) void removeRoot(id);
            });
          },
        },
      ],
    });
  }

  return (
    <aside className="flex h-full w-[228px] shrink-0 flex-col bg-sidebar narrow:w-[min(86vw,320px)] narrow:bg-surface" aria-label={t("app.name")}>
      {onClose ? (
        <div className="flex h-12 shrink-0 items-center justify-between pl-4 pr-2 pt-[var(--safe-t)]">
          <span className="font-display text-[17px] font-semibold tracking-[-0.01em] text-ink">{t("app.name")}</span>
          <IconButton onClick={onClose} aria-label={t("common.close")}><X size={18} /></IconButton>
        </div>
      ) : (
        <div className="flex h-10 shrink-0 items-center px-4 pt-1">
          <span className="font-display text-[15px] font-semibold tracking-[-0.01em] text-ink">{t("app.name")}</span>
        </div>
      )}
      <div className="flex-1 overflow-y-auto px-2 pb-2 pt-1">
        <Item icon={<Search size={15} />} label={t("nav.search")} active={screen === "search"} onClick={() => focusSearch()} kbd={`${modKey}1`} />

        <SectionTitle
          action={
            <button
              type="button"
              aria-label={t("sidebar.addRoot")}
              title={t("sidebar.addRoot")}
              disabled={adding || isRemote}
              onClick={addRoot}
              className="flex h-6 w-6 items-center justify-center rounded-[6px] text-ink-3 hover:bg-hover hover:text-ink narrow:h-8 narrow:w-8"
            >
              {adding ? <Spinner /> : <Plus size={14} />}
            </button>
          }
        >
          {t("sidebar.roots")}
        </SectionTitle>
        {isRemote && (
          <label className="mx-0.5 my-1 flex cursor-pointer items-center gap-2.5 rounded-[9px] px-2.5 py-1.5 text-[13px] font-medium text-accent hover:bg-hover narrow:py-2.5 narrow:text-[15px]">
            <Upload size={14} />
            <span>{uploading ? t("common.loading") : t("remote.upload")}</span>
            <input
              type="file"
              accept="image/*,application/pdf,.doc,.docx,.xls,.xlsx,.ppt,.pptx,.txt"
              className="hidden"
              disabled={uploading}
              onChange={async (e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (!f) return;
                setUploading(true);
                try {
                  const r = await uploadFile(f);
                  pushToast({ text: t("remote.uploaded", { name: basename(r.path) }), tone: "ok" });
                } catch (err2) {
                  pushToast({ text: t("remote.uploadFailed", { e: errorText(err2) }), tone: "err" });
                } finally {
                  setUploading(false);
                }
              }}
            />
          </label>
        )}
        {roots.length === 0 && <p className="px-2.5 py-1 text-[12px] text-ink-3">{t("sidebar.noRoots")}</p>}
        {roots.map((r) => (
          <Item
            key={r.id}
            icon={<FolderOpen size={15} />}
            label={basename(r.path)}
            title={removingRootIds.includes(r.id) ? t("sidebar.removing") : r.path}
            active={screen === "folder" && folderRootId === r.id}
            disabled={removingRootIds.includes(r.id)}
            onClick={() => openFolder(r.id)}
            onContextMenu={(e) => { if (!removingRootIds.includes(r.id)) rootMenu(e, r.id, r.path); }}
            trailing={
              removingRootIds.includes(r.id) ? (
                <span className="flex items-center gap-1 text-[10.5px] text-ink-3"><Spinner className="h-3 w-3" />{t("sidebar.removing")}</span>
              ) : indexing && (indexing.root_id === r.id || indexing.root_id == null) ? (
                <Spinner className="h-3 w-3" />
              ) : undefined
            }
          />
        ))}
        {err && <p className="px-2 py-1 text-[11.5px] text-err">{err}</p>}

        <SectionTitle>{t("sidebar.labels")}</SectionTitle>
        {labels.data && labels.data.length === 0 && <p className="px-2 py-1 text-[12px] text-ink-3">{t("sidebar.noLabels")}</p>}
        {(labels.data ?? []).map(([cat, n]) => (
          <Item
            key={cat}
            icon={<Tag size={14} />}
            label={categoryName(cat, lang)}
            active={screen === "search" && activeCategory === cat}
            title={t(activeCategory === cat ? "sidebar.labelFilterOff" : "sidebar.labelFilter", { name: categoryName(cat, lang) })}
            onClick={() => { toggleCategory(cat); if (screen !== "search") focusSearch(); }}
            trailing={<span className="text-[11px] tabular-nums text-ink-3">{formatInt(n, lang)}</span>}
          />
        ))}

        <SectionTitle>{t("sidebar.tools")}</SectionTitle>
        <Item icon={<MessageSquare size={15} />} label={t("nav.chat")} active={screen === "chat"} onClick={() => setScreen("chat")} kbd={`${modKey}7`} />
        <Item icon={<Sparkles size={15} />} label={t("sidebar.organize")} active={screen === "organize"} onClick={() => openOrganize()} kbd={`${modKey}4`} />
        <Item icon={<Copy size={15} />} label={t("sidebar.duplicates")} active={screen === "duplicates"} onClick={() => setScreen("duplicates")} kbd={`${modKey}5`} />
        <Item icon={<Undo2 size={15} />} label={t("sidebar.undo")} active={screen === "undo"} onClick={() => setScreen("undo")} kbd={`${modKey}6`} />
      </div>

      <div className="px-2 pb-[max(8px,var(--safe-b))] pt-1">
        <Item icon={<Settings size={15} />} label={t("nav.settings")} active={screen === "settings"} onClick={() => setScreen("settings")} kbd={`${modKey}3`} />
      </div>

      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </aside>
  );
}
