/**
 * Yinelenenler durumu: kapsam (kök / tüm kökler), sürüm aileleri anahtarı, gruplar ve "tut" seçimleri.
 * Birebir grupta tek dosya tutulur (radyo); sürüm ailesinde birden fazla tutulabilir (onay kutusu).
 * Her grupta en az bir dosya daima tutulur — çöpe gidenler `dupes_trash` ile platform çöp kutusuna gider.
 */
import { create } from "zustand";
import type { ApplyOut, DupGroup, FileRow } from "../lib/ipc-contract";
import { call, errorText } from "../lib/ipc";

export type KeepRule = "newest" | "largest" | "shortest";

interface DupesStore {
  rootId: number | null;
  near: boolean;
  /** null: henüz tarama yok. */
  groups: DupGroup[] | null;
  /** Grup indeksi → tutulan dosya id'leri. */
  keep: Record<number, number[]>;
  scanning: boolean;
  trashing: boolean;
  error: string | null;

  setRoot: (rootId: number | null) => void;
  setNear: (near: boolean) => void;
  scan: () => Promise<void>;
  toggleKeep: (gi: number, fileId: number) => void;
  applyRule: (rule: KeepRule, gi?: number) => void;
  /** Çöpe gidecek dosyalar (tutulmayanlar). */
  toTrash: () => FileRow[];
  trash: () => Promise<{ applied: number; skipped: [string, string][]; batchIds: string[] }>;
}

export const absPath = (f: FileRow) => `${f.root_path}/${f.rel_path}`;

function pickByRule(g: DupGroup, rule: KeepRule): number {
  let best = g.files[0];
  for (const f of g.files) {
    if (rule === "newest" && f.mtime_ms > best.mtime_ms) best = f;
    else if (rule === "largest" && f.size > best.size) best = f;
    else if (rule === "shortest" && absPath(f).length < absPath(best).length) best = f;
  }
  return best.id;
}

/** Varsayılan: birebir → en eski (Rust ilk sıraya koyar, "orijinal"); sürüm ailesi → en yeni. */
function defaultKeep(groups: DupGroup[]): Record<number, number[]> {
  const keep: Record<number, number[]> = {};
  groups.forEach((g, i) => { keep[i] = [g.kind === "exact" ? g.files[0].id : pickByRule(g, "newest")]; });
  return keep;
}

export const useDupesStore = create<DupesStore>((set, get) => ({
  rootId: null,
  near: true,
  groups: null,
  keep: {},
  scanning: false,
  trashing: false,
  error: null,

  setRoot: (rootId) => set({ rootId }),
  setNear: (near) => set({ near }),

  async scan() {
    if (get().scanning) return;
    set({ scanning: true, error: null });
    try {
      const groups = await call("dupes_find", { root_id: get().rootId, near: get().near });
      set({ groups, keep: defaultKeep(groups) });
    } catch (e) {
      set({ error: errorText(e) });
    } finally {
      set({ scanning: false });
    }
  },

  toggleKeep(gi, fileId) {
    const g = get().groups?.[gi];
    if (!g) return;
    const cur = get().keep[gi] ?? [];
    let next: number[];
    if (g.kind === "exact") next = [fileId];
    else if (cur.includes(fileId)) next = cur.length > 1 ? cur.filter((id) => id !== fileId) : cur;   // en az bir tut
    else next = [...cur, fileId];
    set({ keep: { ...get().keep, [gi]: next } });
  },

  applyRule(rule, gi) {
    const groups = get().groups;
    if (!groups) return;
    const keep = { ...get().keep };
    groups.forEach((g, i) => { if (gi == null || gi === i) keep[i] = [pickByRule(g, rule)]; });
    set({ keep });
  },

  toTrash() {
    const { groups, keep } = get();
    if (!groups) return [];
    const out: FileRow[] = [];
    groups.forEach((g, i) => {
      const k = new Set(keep[i] ?? []);
      if (k.size === 0) return;   // güvenlik: seçim yoksa gruptan hiçbir şey gitmez
      for (const f of g.files) if (!k.has(f.id)) out.push(f);
    });
    return out;
  },

  async trash() {
    const files = get().toTrash();
    if (!files.length) return { applied: 0, skipped: [], batchIds: [] };
    set({ trashing: true, error: null });
    try {
      // Rust kökü ilk yoldan bulur; farklı köklerdeki dosyalar ayrı çağrılarla gider
      const byRoot = new Map<number, string[]>();
      for (const f of files) byRoot.set(f.root_id, [...(byRoot.get(f.root_id) ?? []), absPath(f)]);
      let applied = 0;
      const skipped: [string, string][] = [];
      const batchIds: string[] = [];
      for (const paths of byRoot.values()) {
        const out: ApplyOut = await call("dupes_trash", { paths });
        applied += out.applied;
        skipped.push(...out.skipped);
        batchIds.push(out.batch_id);
      }
      // Gruplar: gidenleri düş; tek dosya kalan gruplar kapanır
      const failed = new Set(skipped.map(([p]) => p));
      const gone = new Set(files.map(absPath).filter((p) => !failed.has(p)));
      const groups = (get().groups ?? []).map((g) => ({ ...g, files: g.files.filter((f) => !gone.has(absPath(f))) })).filter((g) => g.files.length > 1);
      set({ groups, keep: defaultKeep(groups) });
      return { applied, skipped, batchIds };
    } catch (e) {
      set({ error: errorText(e) });
      throw e;
    } finally {
      set({ trashing: false });
    }
  },
}));
