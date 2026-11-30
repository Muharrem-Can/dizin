/**
 * Arama durumu. Yazarken 150 ms debounce; önce `fts` + `typing` (anında), AI hazırsa ardından
 * `auto` (hibrit) çağrısı gelir ve liste yerinde güncellenir. Seçim dosya id'siyle tutulur; böylece
 * sıralama değişse de seçili satır aynı dosyada kalır.
 */
import { create } from "zustand";
import type { Chip, Hit, SearchResponse } from "../lib/ipc-contract";
import { call, errorText } from "../lib/ipc";
import { useAppStore } from "./app";

interface SearchStore {
  query: string;
  /** Kenar çubuğundan seçilen etiket (kategori id); sorgudan bağımsız kesin filtre. */
  category: string | null;
  /** Rust'ın filtre ifadeleri çıkarılmış anlamsal metni (vurgulama için). */
  text: string;
  chips: Chip[];
  /** Kullanıcının kaldırdığı çip indeksleri — tam ayrıştırma listesine göre. */
  excluded: number[];
  hits: Hit[];
  mode: SearchResponse["mode"] | null;
  ms: number;
  loading: boolean;
  /** İlk (fts) sonuç geldi, hibrit bekleniyor. */
  aiPending: boolean;
  error: string | null;
  selectedId: number | null;
  /** Sonuç listesinin yenilenme sayacı (satır animasyonu için). */
  version: number;

  setQuery: (q: string) => void;
  appendTerm: (term: string) => void;
  /** Etiket filtresi: aynı etikete tekrar basınca kalkar. */
  setCategory: (category: string | null) => void;
  toggleCategory: (category: string) => void;
  clear: () => void;
  run: () => Promise<void>;
  rerun: () => void;
  removeChip: (displayIndex: number) => void;
  select: (id: number | null) => void;
  moveSelection: (delta: number) => void;
  selectedHit: () => Hit | null;
}

let debounceTimer: ReturnType<typeof setTimeout> | null = null;
let generation = 0;

/** Görüntülenen j. çipin tam ayrıştırma listesindeki indeksi (kaldırılanlar atlanır, sıra korunur). */
function fullChipIndex(displayIndex: number, excluded: number[]): number {
  const ex = new Set(excluded);
  let seen = -1;
  for (let i = 0; i < 10_000; i++) {
    if (ex.has(i)) continue;
    seen++;
    if (seen === displayIndex) return i;
  }
  return displayIndex;
}

/** Seçimi koru: seçili id yeni listede yoksa ilk satır. */
function nextSelection(hits: Hit[], selectedId: number | null): number | null {
  if (selectedId != null && hits.some((h) => h.file.id === selectedId)) return selectedId;
  return hits[0]?.file.id ?? null;
}

export const useSearchStore = create<SearchStore>((set, get) => ({
  query: "",
  category: null,
  text: "",
  chips: [],
  excluded: [],
  hits: [],
  mode: null,
  ms: 0,
  loading: false,
  aiPending: false,
  error: null,
  selectedId: null,
  version: 0,

  setQuery(query) {
    const prev = get().query;
    set({ query, excluded: query.trim() === prev.trim() ? get().excluded : [] });
    if (debounceTimer) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => void get().run(), 150);
  },

  appendTerm(term) {
    const q = get().query.trim();
    const next = q ? `${q} ${term}` : term;
    set({ query: next, excluded: [] });
    if (debounceTimer) clearTimeout(debounceTimer);
    void get().run();
  },

  setCategory(category) {
    if (debounceTimer) clearTimeout(debounceTimer);
    set({ category, excluded: [] });
    void get().run();
  },

  toggleCategory(category) {
    get().setCategory(get().category === category ? null : category);
  },

  clear() {
    if (debounceTimer) clearTimeout(debounceTimer);
    set({ query: "", excluded: [], text: "", chips: [] });
    void get().run();
  },

  rerun() {
    if (debounceTimer) clearTimeout(debounceTimer);
    void get().run();
  },

  async run() {
    const gen = ++generation;
    const { query, excluded, category } = get();
    set({ loading: true, error: null });
    try {
      // 1) Anında: FTS + önek eşleşmesi
      const first = await call("search", { query, opts: { mode: "fts", typing: true, exclude_chips: excluded, category } });
      if (gen !== generation) return;
      const aiReady = useAppStore.getState().ai.state === "ready";
      const wantHybrid = aiReady && first.mode !== "list" && first.text.trim().length > 0;
      set((s) => ({
        hits: first.hits, chips: first.chips, text: first.text, mode: first.mode, ms: first.ms,
        loading: wantHybrid, aiPending: wantHybrid, selectedId: nextSelection(first.hits, s.selectedId), version: s.version + 1,
      }));
      if (!wantHybrid) return;
      // 2) AI hazırsa hibrit; aynı dosya id'li satırlar anahtarla yerinde kalır
      const second = await call("search", { query, opts: { mode: "auto", exclude_chips: excluded, category } });
      if (gen !== generation) return;
      set((s) => ({
        hits: second.hits, chips: second.chips, text: second.text, mode: second.mode, ms: second.ms,
        loading: false, aiPending: false, selectedId: nextSelection(second.hits, s.selectedId), version: s.version + 1,
      }));
    } catch (e) {
      if (gen !== generation) return;
      set({ loading: false, aiPending: false, error: errorText(e) });
    }
  },

  removeChip(displayIndex) {
    const full = fullChipIndex(displayIndex, get().excluded);
    set((s) => ({ excluded: [...s.excluded, full] }));
    get().rerun();
  },

  select: (selectedId) => set({ selectedId }),

  moveSelection(delta) {
    const { hits, selectedId } = get();
    if (!hits.length) return;
    const i = hits.findIndex((h) => h.file.id === selectedId);
    const next = Math.max(0, Math.min(hits.length - 1, (i < 0 ? (delta > 0 ? -1 : hits.length) : i) + delta));
    set({ selectedId: hits[next].file.id });
  },

  selectedHit() {
    const { hits, selectedId } = get();
    return hits.find((h) => h.file.id === selectedId) ?? null;
  },
}));
