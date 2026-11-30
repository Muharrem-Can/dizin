import { checkForUpdate, installUpdate } from "./lib/updater";
import { isTauri } from "./lib/ipc";
import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { call } from "./lib/ipc";
import { useAppStore } from "./stores/app";
import { useUiStore } from "./stores/ui";
import { useSearchStore } from "./stores/search";
import { translate, useT } from "./i18n";
import { Sidebar } from "./components/Sidebar";
import { StatusBar } from "./components/StatusBar";
import { Button, Spinner } from "./components/ui";
import { ToastHost } from "./components/Toast";
import { SearchScreen } from "./app/SearchScreen";
import { ChatScreen } from "./app/ChatScreen";
import { PairScreen } from "./app/PairScreen";
import { hasRemoteToken, isRemote } from "./lib/ipc";
import { TabBar } from "./components/TabBar";
import { useIsNarrow } from "./lib/responsive";
import { FolderScreen } from "./app/FolderScreen";
import { SettingsScreen } from "./app/SettingsScreen";
import { OrganizeScreen } from "./app/OrganizeScreen";
import { DuplicatesScreen } from "./app/DuplicatesScreen";
import { UndoScreen } from "./app/UndoScreen";
import { FirstRun } from "./app/FirstRun";

const queryClient = new QueryClient({ defaultOptions: { queries: { retry: 1, refetchOnWindowFocus: false } } });

/** Global kısayollar: ⌘/Ctrl+K arama, ⌘/Ctrl+1…6 ekranlar (Arama · Klasör · Ayarlar · Düzenle · Yinelenenler · Geri al). Esc ve ok tuşları ekranların kendi işi. */
function useGlobalShortcuts() {
  // Açılıştan 20 sn sonra sessiz güncelleme denetimi (yalnızca Tauri); bulursa toast + tek tık kurulum
  useEffect(() => {
    if (!isTauri) return;
    const t = setTimeout(() => {
      void checkForUpdate().then((st) => {
        if (st.kind === "available") {
          useUiStore.getState().pushToast({
            text: translate(useUiStore.getState().lang, "update.available", { v: st.version }),
            tone: "info",
            timeout: 0,
            action: { label: translate(useUiStore.getState().lang, "update.install"), onClick: () => installUpdate() },
          });
        }
      });
    }, 20_000);
    return () => clearTimeout(t);
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      const ui = useUiStore.getState();
      const target = e.target as HTMLElement | null;
      const inControl = !!target?.closest("input, textarea, select, button, [role=listbox], [role=menu], [contenteditable]");
      // Odak gövdedeyken (ör. çip kaldırıldıktan sonra) arama ekranında ↑/↓/Enter yine çalışsın
      if (!mod && !inControl && ui.screen === "search" && !ui.firstRunActive) {
        const search = useSearchStore.getState();
        if (e.key === "ArrowDown") { e.preventDefault(); search.moveSelection(1); return; }
        if (e.key === "ArrowUp") { e.preventDefault(); search.moveSelection(-1); return; }
        if (e.key === "Escape") { e.preventDefault(); if (search.query) search.clear(); else ui.setPreviewOpen(false); return; }
      }
      if (e.key === "Enter" && !inControl && ui.screen === "search" && !ui.firstRunActive) {
        const h = useSearchStore.getState().selectedHit();
        if (h) {
          e.preventDefault();
          void call(mod ? "reveal_file" : "open_file", { path: `${h.file.root_path}/${h.file.rel_path}` });
        }
        return;
      }
      if (!mod) return;
      switch (e.key) {
        case "k": case "K": e.preventDefault(); ui.focusSearch(); break;
        case "1": e.preventDefault(); ui.focusSearch(); break;
        case "2": {
          e.preventDefault();
          const roots = useAppStore.getState().state?.roots ?? [];
          const id = ui.folderRootId ?? roots[0]?.id;
          if (id != null) ui.openFolder(id, ui.folderRootId === id ? ui.folderPrefix : "");
          else ui.setScreen("folder");
          break;
        }
        case "3": e.preventDefault(); ui.setScreen("settings"); break;
        case "4": e.preventDefault(); ui.openOrganize(); break;
        case "5": e.preventDefault(); ui.setScreen("duplicates"); break;
        case "6": e.preventDefault(); ui.setScreen("undo"); break;
        case "7": e.preventDefault(); ui.setScreen("chat"); break;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

function Shell() {
  const screen = useUiStore((s) => s.screen);
  const narrow = useIsNarrow();
  const sidebarOpen = useUiStore((s) => s.sidebarOpen);
  const setSidebarOpen = useUiStore((s) => s.setSidebarOpen);
  const t = useT();
  // Telefonda önizleme varsayılan kapalı (alttan sayfa olarak açılır); satıra dokununca açılır
  useEffect(() => { if (narrow) useUiStore.getState().setPreviewOpen(false); }, [narrow]);
  // Telefonda ekran değişince açık önizleme sayfası kapanır (boş "Bir dosya seçin" sayfası kalmasın)
  useEffect(() => { if (narrow) useUiStore.getState().setPreviewOpen(false); }, [narrow, screen]);
  const screens = (
    <>
      {screen === "search" && <SearchScreen />}
      {screen === "folder" && <FolderScreen />}
      {screen === "settings" && <SettingsScreen />}
      {screen === "organize" && <OrganizeScreen />}
      {screen === "duplicates" && <DuplicatesScreen />}
      {screen === "undo" && <UndoScreen />}
      {screen === "chat" && <ChatScreen />}
    </>
  );

  if (narrow) {
    return (
      <div className="flex h-full flex-col bg-bg pt-[var(--safe-t)]">
        <main className="relative flex min-h-0 min-w-0 flex-1 bg-surface">{screens}</main>
        <StatusBar compact />
        <TabBar onMore={() => setSidebarOpen(true)} />
        {sidebarOpen && (
          <div className="fixed inset-0 z-50 flex">
            <div className="h-full shadow-sheet anim-drawer-in"><Sidebar onClose={() => setSidebarOpen(false)} /></div>
            <button type="button" aria-label={t("common.close")} onClick={() => setSidebarOpen(false)} className="flex-1 bg-ink/40 anim-backdrop" />
          </div>
        )}
        <ToastHost />
      </div>
    );
  }

  // Masaüstü: kanvas üstünde kenar rayı + gömme içerik kartı (önizleme kartın içinde sağ sütun)
  return (
    <div className="flex h-full flex-col bg-bg">
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <main className="mr-2 mt-2 flex min-h-0 min-w-0 flex-1 overflow-hidden rounded-[14px] border border-line bg-surface shadow-[0_1px_2px_rgba(20,22,58,0.04),0_8px_24px_rgba(20,22,58,0.05)]">
          {screens}
        </main>
      </div>
      <StatusBar />
      <ToastHost />
    </div>
  );
}

function Root() {
  const t = useT();
  const init = useAppStore((s) => s.init);
  const refresh = useAppStore((s) => s.refresh);
  const state = useAppStore((s) => s.state);
  const loading = useAppStore((s) => s.loading);
  const error = useAppStore((s) => s.error);
  const aiState = useAppStore((s) => s.ai.state);
  const firstRunActive = useUiStore((s) => s.firstRunActive);
  const setFirstRunActive = useUiStore((s) => s.setFirstRunActive);
  useGlobalShortcuts();
  // Telefon: eşleşme anahtarı yoksa hiçbir komut çağrılmaz (401 → yeniden yükleme döngüsü olmasın); önce 6 haneli kod ekranı
  const needPair = isRemote && !hasRemoteToken();

  useEffect(() => { if (!needPair) void init(); }, [init, needPair]);

  // İlk kurulum kararı: app state ilk geldiğinde
  useEffect(() => {
    if (state && firstRunActive === null) setFirstRunActive(state.first_run);
  }, [state, firstRunActive, setFirstRunActive]);

  // AI hazır olunca mevcut sorguyu hibritle yenile
  useEffect(() => {
    if (aiState === "ready" && useSearchStore.getState().query.trim()) useSearchStore.getState().rerun();
  }, [aiState]);

  if (needPair) return <PairScreen />;
  if (loading && !state) {
    return <div className="flex h-full items-center justify-center bg-bg"><Spinner className="h-5 w-5" /></div>;
  }
  if (!state) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-bg p-6 text-center">
        <p className="text-[13px] font-medium text-ink">{t("common.error")}</p>
        <p className="max-w-[50ch] text-[12px] text-err">{error}</p>
        <Button onClick={() => void refresh()}>{t("common.retry")}</Button>
      </div>
    );
  }
  if (firstRunActive) return <FirstRun />;
  return <Shell />;
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <Root />
    </QueryClientProvider>
  );
}
