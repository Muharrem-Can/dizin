/**
 * Uygulama güncelleme (Tauri updater eklentisi). Manifest: tauri.conf.json `plugins.updater.endpoints` (latest.json),
 * imza: minisign `pubkey`. Tarayıcı/mock modunda güncelleme yoktur. Akış: denetle → indir (ilerleme) → kur → yeniden başlat.
 */
import { isTauri } from "./ipc";

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "none"; checkedAt: number }
  | { kind: "available"; version: string; notes: string | null; date: string | null }
  | { kind: "downloading"; version: string; received: number; total: number | null }
  | { kind: "ready"; version: string }
  | { kind: "error"; message: string };

type Listener = (s: UpdateState) => void;
let state: UpdateState = { kind: "idle" };
const listeners = new Set<Listener>();
// Eklentinin Update nesnesi (downloadAndInstall için saklanır)
let pending: import("@tauri-apps/plugin-updater").Update | null = null;

function set(s: UpdateState) {
  state = s;
  for (const l of listeners) l(s);
}
export function getUpdateState(): UpdateState { return state; }
export function subscribeUpdate(l: Listener): () => void {
  listeners.add(l);
  l(state);
  return () => { listeners.delete(l); };
}

/** Güncelleme var mı? Sonuç durumda; `available` ise sürüm bilgisi döner. */
export async function checkForUpdate(): Promise<UpdateState> {
  if (!isTauri) { set({ kind: "none", checkedAt: Date.now() }); return state; }
  set({ kind: "checking" });
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const u = await check({ timeout: 15_000 });
    if (!u) { pending = null; set({ kind: "none", checkedAt: Date.now() }); return state; }
    pending = u;
    set({ kind: "available", version: u.version, notes: u.body ?? null, date: u.date ?? null });
  } catch (e) {
    set({ kind: "error", message: e instanceof Error ? e.message : String(e) });
  }
  return state;
}

/** İndir + kur + yeniden başlat. Kurulum bitince uygulama kapanıp açılır. */
export async function installUpdate(): Promise<void> {
  const u = pending;
  if (!u) return;
  let received = 0;
  let total: number | null = null;
  set({ kind: "downloading", version: u.version, received, total });
  try {
    await u.downloadAndInstall((ev) => {
      if (ev.event === "Started") { total = ev.data.contentLength ?? null; }
      else if (ev.event === "Progress") { received += ev.data.chunkLength; set({ kind: "downloading", version: u.version, received, total }); }
      else if (ev.event === "Finished") { set({ kind: "ready", version: u.version }); }
    });
    set({ kind: "ready", version: u.version });
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } catch (e) {
    set({ kind: "error", message: e instanceof Error ? e.message : String(e) });
  }
}
