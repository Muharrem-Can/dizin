/**
 * Uygulama durumu: `get_app_state` + olay abonelikleri (index-progress, ai-status, models-progress,
 * roots-changed, stats-changed). `refresh()` tam durumu yeniden çeker.
 */
import { create } from "zustand";
import type { AiState, AppState, IndexProgress, ModelsProgress, OrganizeProgress, QueueCounts, Settings, Stats } from "../lib/ipc-contract";
import { call, errorText, on } from "../lib/ipc";
import { formatBytes, formatInt } from "../lib/format";
import { t } from "../i18n";
import { useUiStore } from "./ui";

interface AppStore {
  state: AppState | null;
  loading: boolean;
  error: string | null;
  ai: AiState;
  indexing: IndexProgress | null;
  /** Kullanıcı Durdur dedi; Sürdür'e kadar otomatik işler bekler. */
  indexingPaused: boolean;
  /** Kaldırılması istenmiş, henüz silinmemiş kökler (iyimser + sunucu). */
  removingRootIds: number[];
  /** Son indeksleme hatası (phase=error); yeni bir aşama başlayınca temizlenir (idle silmez: hata görünür kalsın). */
  indexError: string | null;
  /** Boştayken açıklama ("pil modu: AI aşamaları prize takılınca sürer" gibi). */
  idleNote: string | null;
  stats: Stats | null;
  queue: QueueCounts;
  modelsProgress: Record<string, ModelsProgress>;
  modelsDownloading: boolean;
  /** Faz 4 uzun işleri (kümeleme / karma / benzerlik); `done` gelince null. */
  organizeProgress: OrganizeProgress | null;

  init: () => Promise<void>;
  refresh: () => Promise<void>;
  updateSettings: (patch: Partial<Settings>) => Promise<void>;
  downloadModels: () => Promise<void>;
  removeRoot: (id: number) => Promise<void>;
  pauseIndexing: () => Promise<void>;
  resumeIndexing: () => Promise<void>;
  cleanupDb: () => Promise<void>;
}

let subscribed = false;

export const useAppStore = create<AppStore>((set, get) => ({
  state: null,
  loading: true,
  error: null,
  ai: { state: "off", profile: "klasik", message: null },
  indexing: null,
  indexingPaused: false,
  removingRootIds: [],
  indexError: null,
  idleNote: null,
  stats: null,
  queue: { extract: 0, embed: 0, label: 0 },
  modelsProgress: {},
  modelsDownloading: false,
  organizeProgress: null,

  async init() {
    if (!subscribed) {
      subscribed = true;
      void on("organize-progress", (p) => set({ organizeProgress: p.phase === "done" ? null : p }));
      void on("index-progress", (p) => {
        if (p.phase === "error") set({ indexing: null, indexError: p.message ?? "error" });
        else if (p.phase === "idle") set((s) => ({ indexing: null, indexingPaused: false, idleNote: p.message ?? (p.root_id == null ? null : s.idleNote), queue: { extract: 0, embed: 0, label: 0 } }));
        else if (p.phase === "paused") set({ indexing: null, indexingPaused: true, indexError: null });
        else set({ indexing: p, indexingPaused: false, indexError: null, idleNote: null });
      });
      void on("ai-status", (ai) => set({ ai }));
      void on("stats-changed", (stats) => set({ stats }));
      void on("roots-changed", () => { void get().refresh(); });
      // Telefon eşleşme kodu: bilgisayar ekranında büyük harflerle (Ayarlar açık değilse de görünsün)
      void on("remote-pair", (p) => {
        const lang = useUiStore.getState().lang;
        useUiStore.getState().pushToast({ text: t("settings.remote.pairToast", { name: p.name, code: `${p.code.slice(0, 3)} ${p.code.slice(3)}` }), tone: "info", timeout: Math.max(10_000, p.expires_in * 1000), action: { label: t("nav.settings"), onClick: () => useUiStore.getState().setScreen("settings") } });
        void lang;
      });
      void on("cleanup-done", (r) => {
        const lang = useUiStore.getState().lang;
        useUiStore.getState().pushToast({ text: t("settings.about.cleanupDone", { freed: formatBytes(Math.max(0, r.before_bytes - r.after_bytes), lang), n: formatInt(r.purged, lang) }), tone: "ok" });
        void get().refresh();
      });
      void on("models-progress", (mp) => {
        set((s) => ({ modelsProgress: { ...s.modelsProgress, [mp.id]: mp } }));
        if (mp.done || mp.error) {
          // Tüm indirmeler bitince model durumunu tazele
          const all = Object.values({ ...get().modelsProgress, [mp.id]: mp });
          if (all.every((x) => x.done || x.error)) {
            set({ modelsDownloading: false });
            setTimeout(() => void get().refresh(), 300);
          }
        }
      });
    }
    await get().refresh();
  },

  async refresh() {
    try {
      const state = await call("get_app_state", {});
      set({
        state,
        loading: false,
        error: null,
        ai: state.ai,
        indexing: state.indexing?.phase === "paused" ? null : state.indexing,
        indexingPaused: state.indexing?.phase === "paused",
        removingRootIds: Array.from(new Set([...state.removing_root_ids, ...get().removingRootIds])).filter((id) => state.roots.some((r) => r.id === id)),
        stats: state.stats,
        queue: state.queue,
      });
      const lang = state.settings.language;
      if (lang !== useUiStore.getState().lang) useUiStore.getState().setLang(lang);
    } catch (e) {
      set({ loading: false, error: errorText(e) });
    }
  },

  async updateSettings(patch) {
    const cur = get().state;
    if (!cur) return;
    const settings: Settings = { ...cur.settings, ...patch };
    // İyimser güncelleme
    set({ state: { ...cur, settings } });
    if (patch.language) useUiStore.getState().setLang(patch.language);
    try {
      await call("set_settings", { settings });
      await get().refresh();
    } catch (e) {
      set({ error: errorText(e) });
      await get().refresh();
    }
  },

  async removeRoot(id) {
    set((s) => ({ removingRootIds: s.removingRootIds.includes(id) ? s.removingRootIds : [...s.removingRootIds, id] }));
    try {
      await call("remove_root", { root_id: id });
    } catch (e) {
      set((s) => ({ error: errorText(e), removingRootIds: s.removingRootIds.filter((x) => x !== id) }));
    }
    await get().refresh();
  },

  async pauseIndexing() {
    try { await call("pause_indexing", {}); } catch (e) { set({ error: errorText(e) }); }
  },

  async cleanupDb() {
    try { await call("db_cleanup", {}); } catch (e) { set({ error: errorText(e) }); }
  },

  async resumeIndexing() {
    try { await call("resume_indexing", {}); } catch (e) { set({ error: errorText(e) }); }
  },

  async downloadModels() {
    set({ modelsDownloading: true, modelsProgress: {} });
    try {
      await call("models_download", {});
    } catch (e) {
      set({ modelsDownloading: false, error: errorText(e) });
    }
  },
}));

/** Sözleşme yardımcıları */
export function isAiReady(ai: AiState): boolean {
  return ai.state === "ready";
}
