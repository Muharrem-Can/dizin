import { FolderOpen, MessageSquare, Menu, Search } from "lucide-react";
import { useT } from "../i18n";
import { useAppStore } from "../stores/app";
import { useUiStore, type Screen } from "../stores/ui";
import { cx } from "./ui";

/**
 * Telefon alt sekme çubuğu: Arama · Klasörler · Sohbet · Daha. Etkin sekmenin üstünde "dizin sekmesi" çentiği.
 * Güvenli alan (çentikli telefonlar) `--safe-b` ile.
 */
export function TabBar({ onMore }: { onMore: () => void }) {
  const t = useT();
  const screen = useUiStore((s) => s.screen);
  const focusSearch = useUiStore((s) => s.focusSearch);
  const setScreen = useUiStore((s) => s.setScreen);
  const openFolder = useUiStore((s) => s.openFolder);
  const folderRootId = useUiStore((s) => s.folderRootId);
  const roots = useAppStore((s) => s.state?.roots ?? []);
  const moreActive = (["settings", "organize", "duplicates", "undo"] as Screen[]).includes(screen);

  const items: Array<{ key: string; label: string; icon: React.ReactNode; active: boolean; onClick: () => void }> = [
    { key: "search", label: t("nav.search"), icon: <Search size={21} strokeWidth={2} />, active: screen === "search", onClick: () => (screen === "search" ? focusSearch() : setScreen("search")) },
    { key: "folder", label: t("nav.folder"), icon: <FolderOpen size={21} strokeWidth={2} />, active: screen === "folder", onClick: () => { const id = folderRootId ?? roots[0]?.id; if (id != null) openFolder(id, folderRootId === id ? useUiStore.getState().folderPrefix : ""); else setScreen("folder"); } },
    { key: "chat", label: t("nav.chat"), icon: <MessageSquare size={21} strokeWidth={2} />, active: screen === "chat", onClick: () => setScreen("chat") },
    { key: "more", label: t("nav.more"), icon: <Menu size={21} strokeWidth={2} />, active: moreActive, onClick: onMore },
  ];

  return (
    <nav
      aria-label={t("nav.menu")}
      className="relative z-30 grid shrink-0 grid-cols-4 border-t border-line bg-surface/92 pb-[var(--safe-b)] backdrop-blur-xl"
    >
      {items.map((it) => (
        <button
          key={it.key}
          type="button"
          onClick={it.onClick}
          aria-current={it.active ? "page" : undefined}
          className={cx("relative flex h-[58px] flex-col items-center justify-center gap-[3px] text-[10.5px] font-medium transition-colors", it.active ? "text-accent" : "text-ink-3 active:text-ink")}
        >
          {/* dizin sekmesi çentiği */}
          <span aria-hidden className={cx("absolute top-0 h-[3px] w-8 rounded-b-full bg-accent transition-opacity", it.active ? "opacity-100" : "opacity-0")} />
          {it.icon}
          <span>{it.label}</span>
        </button>
      ))}
    </nav>
  );
}
