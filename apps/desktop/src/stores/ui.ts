/** Arayüz durumu: aktif ekran, dil, önizleme paneli, klasör görünümü konumu, ilk kurulum akışı, toast'lar. */
import { create } from "zustand";
import type { Lang } from "../lib/format";
import { useOrganizeStore } from "./organize";

export type Screen = "search" | "folder" | "settings" | "organize" | "duplicates" | "undo" | "chat";
export type FolderView = "list" | "grid";
export type FolderSortKey = "name" | "kind" | "size" | "mtime" | "label";
export interface FolderSort { key: FolderSortKey; dir: "asc" | "desc" }

export type ToastTone = "ok" | "warn" | "err" | "info";
export interface Toast {
  id: number;
  text: string;
  tone: ToastTone;
  /** Küçük satırlar (ör. atlanan dosyalar); ilk 5'i gösterilir. */
  details?: string[];
  /** Eylem düğmesi (ör. "Geri al"); tıklanınca toast kapanır. */
  action?: { label: string; onClick: () => void | Promise<void> };
  /** ms; 0 = elle kapatılır. */
  timeout: number;
}
export type ToastInput = { text: string; tone?: ToastTone; details?: string[]; action?: Toast["action"]; timeout?: number };

interface UiState {
  screen: Screen;
  lang: Lang;
  previewOpen: boolean;
  /** Dar ekranda (telefon) kenar çubuğu çekmecesi açık mı. */
  sidebarOpen: boolean;
  setSidebarOpen: (v: boolean) => void;
  folderRootId: number | null;
  folderPrefix: string;
  /** Klasör görünümü: liste (sütunlu, sıralanabilir) veya grid (kartlar). Kalıcı. */
  folderView: FolderView;
  folderSort: FolderSort;
  /** İlk kurulum akışı görünüyor mu (null: henüz karar verilmedi — app state bekleniyor). */
  firstRunActive: boolean | null;
  /** Arama kutusuna odak isteği (⌘K); artan sayaç. */
  focusSearchTick: number;
  toasts: Toast[];

  setScreen: (s: Screen) => void;
  setLang: (l: Lang) => void;
  setPreviewOpen: (open: boolean) => void;
  togglePreview: () => void;
  openFolder: (rootId: number, prefix?: string) => void;
  setFolderPrefix: (prefix: string) => void;
  setFolderView: (v: FolderView) => void;
  /** Aynı anahtara tıklanınca yön değişir; farklı anahtarda ad için artan, diğerleri için azalan başlar. */
  setFolderSort: (key: FolderSortKey, dir?: "asc" | "desc") => void;
  setFirstRunActive: (v: boolean) => void;
  focusSearch: () => void;
  /** Düzenle ekranını aç; kapsam verilirse (klasör görünümünden "Bu klasörü düzenle") ayarlanır. */
  openOrganize: (rootId?: number | null, prefix?: string) => void;
  pushToast: (t: ToastInput) => number;
  dismissToast: (id: number) => void;
}

const storedLang = ((): Lang => {
  try {
    const v = localStorage.getItem("dizin.lang");
    return v === "en" ? "en" : "tr";
  } catch {
    return "tr";
  }
})();
if (typeof document !== "undefined") document.documentElement.lang = storedLang;

const storedFolderView = ((): FolderView => {
  try { return localStorage.getItem("dizin.folderView") === "grid" ? "grid" : "list"; } catch { return "list"; }
})();
const storedFolderSort = ((): FolderSort => {
  try {
    const v = JSON.parse(localStorage.getItem("dizin.folderSort") ?? "null") as FolderSort | null;
    if (v && ["name", "kind", "size", "mtime", "label"].includes(v.key) && (v.dir === "asc" || v.dir === "desc")) return v;
  } catch { /* yok say */ }
  return { key: "name", dir: "asc" };
})();

let nextToastId = 1;

export const useUiStore = create<UiState>((set) => ({
  screen: "search",
  lang: storedLang,
  previewOpen: true,
  sidebarOpen: false,
  setSidebarOpen: (sidebarOpen) => set({ sidebarOpen }),
  folderRootId: null,
  folderPrefix: "",
  folderView: storedFolderView,
  folderSort: storedFolderSort,
  firstRunActive: null,
  focusSearchTick: 0,
  toasts: [],

  setScreen: (screen) => set({ screen, sidebarOpen: false }),
  setLang: (lang) => {
    try { localStorage.setItem("dizin.lang", lang); } catch { /* yok say */ }
    document.documentElement.lang = lang;
    set({ lang });
  },
  setPreviewOpen: (previewOpen) => set({ previewOpen }),
  togglePreview: () => set((s) => ({ previewOpen: !s.previewOpen })),
  openFolder: (folderRootId, folderPrefix = "") => set({ screen: "folder", folderRootId, folderPrefix }),
  setFolderPrefix: (folderPrefix) => set({ folderPrefix }),
  setFolderView: (folderView) => {
    try { localStorage.setItem("dizin.folderView", folderView); } catch { /* yok say */ }
    set({ folderView });
  },
  setFolderSort: (key, dir) =>
    set((st) => {
      const next: FolderSort = dir ? { key, dir } : st.folderSort.key === key ? { key, dir: st.folderSort.dir === "asc" ? "desc" : "asc" } : { key, dir: key === "name" ? "asc" : "desc" };
      try { localStorage.setItem("dizin.folderSort", JSON.stringify(next)); } catch { /* yok say */ }
      return { folderSort: next };
    }),
  setFirstRunActive: (firstRunActive) => set({ firstRunActive }),
  focusSearch: () => set((s) => ({ screen: "search", focusSearchTick: s.focusSearchTick + 1 })),
  openOrganize: (rootId, prefix = "") => {
    if (rootId != null) useOrganizeStore.getState().setScope(rootId, prefix);
    set({ screen: "organize" });
  },
  pushToast: (t) => {
    const id = nextToastId++;
    const toast: Toast = { id, text: t.text, tone: t.tone ?? "info", details: t.details, action: t.action, timeout: t.timeout ?? (t.action ? 12_000 : 6_000) };
    set((s) => ({ toasts: [...s.toasts.slice(-3), toast] }));
    return id;
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })),
}));
