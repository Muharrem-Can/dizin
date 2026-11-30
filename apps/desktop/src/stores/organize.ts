/**
 * Düzenle (Kümeler) durumu. Kapsam (kök + alt klasör), küme kartları ve seçim.
 * Kartlar iki kaynaktan gelir: `organize_propose` (tam öneri: temsilciler, kategori, yıl, ✦) ve
 * `clusters_list` (DB'den yeniden yükleme: örnek 6 üye; kategori/yıl bilinmez). Seçim = küme durumu
 * `accepted` (DB'de kalıcı); Uygula sonrası kümeler `applied` olur ve karttan düşer.
 */
import { create } from "zustand";
import type { ApplyOut, ClusterDto, ClusterRow, FileRow, PlanSummary, Proposal, Selection } from "../lib/ipc-contract";
import { call, errorText } from "../lib/ipc";

export interface ClusterCard {
  id: number;
  name: string;
  /** Hedef klasör, köke göre; noise'da "". */
  folder: string;
  reason: string;
  size: number;
  /** Temsilciler (propose: ≤ 10; clusters_list: ilk 6). */
  reps: FileRow[];
  dominant_category: string | null;
  dominant_share: number;
  year_min: number | null;
  year_max: number | null;
  noise: boolean;
  /** null: DB'den yüklendi, adın kaynağı bilinmiyor. */
  named_by: Proposal["named_by"] | null;
  state: ClusterRow["state"];
}

interface OrganizeStore {
  rootId: number | null;
  prefix: string;
  cards: ClusterCard[];
  /** Bu kapsam için clusters_list yapıldı mı. */
  loaded: boolean;
  running: boolean;
  applying: boolean;
  error: string | null;

  setScope: (rootId: number | null, prefix: string) => void;
  load: () => Promise<void>;
  propose: () => Promise<void>;
  setCardState: (id: number, state: "proposed" | "accepted" | "dismissed") => Promise<void>;
  rename: (id: number, name: string) => Promise<void>;
  setFolder: (id: number, folder: string) => Promise<void>;
  removeMember: (id: number, fileId: number) => Promise<void>;
  selections: () => Selection[];
  plan: () => Promise<PlanSummary>;
  apply: () => Promise<ApplyOut>;
}

function fromProposal(p: Proposal): ClusterCard {
  return {
    id: p.cluster_id, name: p.name, folder: p.suggested_folder, reason: p.reason, size: p.size, reps: p.reps,
    dominant_category: p.dominant_category, dominant_share: p.dominant_share, year_min: p.year_min, year_max: p.year_max,
    noise: p.noise, named_by: p.named_by, state: "proposed",
  };
}
function fromDto(c: ClusterDto): ClusterCard {
  const folder = c.suggested_folder ?? "";
  return {
    id: c.id, name: c.name ?? "", folder, reason: c.reason ?? "", size: c.size, reps: c.sample,
    dominant_category: null, dominant_share: 0, year_min: null, year_max: null,
    noise: folder === "", named_by: null, state: c.state,
  };
}

const cleanPrefix = (p: string) => p.replace(/^\/+|\/+$/g, "").trim();

export const useOrganizeStore = create<OrganizeStore>((set, get) => ({
  rootId: null,
  prefix: "",
  cards: [],
  loaded: false,
  running: false,
  applying: false,
  error: null,

  setScope(rootId, prefix) {
    const p = cleanPrefix(prefix);
    if (rootId === get().rootId && p === get().prefix) return;
    set({ rootId, prefix: p, cards: [], loaded: false, error: null });
  },

  async load() {
    const { rootId, prefix } = get();
    if (rootId == null) { set({ cards: [], loaded: true }); return; }
    try {
      const rows = await call("clusters_list", { root_id: rootId, cluster_state: null });
      if (get().rootId !== rootId) return;
      const cards = rows
        .filter((c) => c.state !== "applied" && (c.scope_path ?? "") === prefix)
        .map(fromDto);
      set({ cards, loaded: true, error: null });
    } catch (e) {
      set({ loaded: true, error: errorText(e) });
    }
  },

  async propose() {
    const { rootId, prefix } = get();
    if (rootId == null || get().running) return;
    set({ running: true, error: null });
    try {
      const props = await call("organize_propose", { root_id: rootId, prefix, min_cluster_size: null });
      set({ cards: props.map(fromProposal), loaded: true });
    } catch (e) {
      set({ error: errorText(e) });
    } finally {
      set({ running: false });
    }
  },

  async setCardState(id, state) {
    const prev = get().cards;
    set({ cards: prev.map((c) => (c.id === id ? { ...c, state } : c)) });
    try {
      await call("cluster_set_state", { cluster_id: id, cluster_state: state });
    } catch (e) {
      set({ cards: prev, error: errorText(e) });
    }
  },

  async rename(id, name) {
    const n = name.trim();
    if (!n) return;
    const prev = get().cards;
    set({ cards: prev.map((c) => (c.id === id ? { ...c, name: n } : c)) });
    try {
      await call("cluster_update", { cluster_id: id, name: n, suggested_folder: null });
    } catch (e) {
      set({ cards: prev, error: errorText(e) });
    }
  },

  async setFolder(id, folder) {
    const f = cleanPrefix(folder);
    const prev = get().cards;
    set({ cards: prev.map((c) => (c.id === id ? { ...c, folder: f } : c)) });
    try {
      await call("cluster_update", { cluster_id: id, name: null, suggested_folder: f });
    } catch (e) {
      set({ cards: prev, error: errorText(e) });
    }
  },

  async removeMember(id, fileId) {
    const prev = get().cards;
    set({ cards: prev.map((c) => (c.id === id ? { ...c, size: Math.max(0, c.size - 1), reps: c.reps.filter((r) => r.id !== fileId) } : c)) });
    try {
      await call("cluster_remove_member", { cluster_id: id, file_id: fileId });
    } catch (e) {
      set({ cards: prev, error: errorText(e) });
    }
  },

  selections() {
    return get().cards
      .filter((c) => c.state === "accepted" && !c.noise && c.folder.trim())
      .map((c) => ({ cluster_id: c.id, target_folder: c.folder }));
  },

  plan() {
    return call("organize_plan", { selections: get().selections() });
  },

  async apply() {
    const sel = get().selections();
    set({ applying: true, error: null });
    try {
      const out = await call("organize_apply", { selections: sel });
      const applied = new Set(sel.map((s) => s.cluster_id));
      set({ cards: get().cards.filter((c) => !applied.has(c.id)) });
      return out;
    } catch (e) {
      set({ error: errorText(e) });
      throw e;
    } finally {
      set({ applying: false });
    }
  },
}));

/** Seçim özeti: kaç küme, kaç dosya. */
export function selectionSummary(cards: ClusterCard[]): { clusters: number; files: number } {
  const sel = cards.filter((c) => c.state === "accepted" && !c.noise);
  return { clusters: sel.length, files: sel.reduce((a, c) => a + c.size, 0) };
}
