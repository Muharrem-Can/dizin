/**
 * Tipli IPC sarmalayıcıları. Üç taşıma:
 * - Tauri WebView: `invoke` / `listen`.
 * - Telefon (uzak, 0.4.0): aynı arayüz Mac'in yerel ağ servisinden açılmıştır; komutlar `POST /api/cmd/<ad>`,
 *   olaylar `GET /api/events` (SSE), dosyalar `/api/file`. Eşleşme anahtarı QR'daki `#pair=` ile gelir ve
 *   localStorage'da kalır.
 * - Tarayıcı (pnpm dev): mock.
 * Sözleşme: ./ipc-contract.ts — burada yalnızca taşıma katmanı var.
 */
import type { UnlistenFn } from "@tauri-apps/api/event";
import type { AiState, ChatProgress, ChatToken, CleanupResult, CommandName, Commands, IndexProgress, ModelsProgress, OrganizeProgress, RemotePairEvent, Stats } from "./ipc-contract";
import { EVENTS } from "./ipc-contract";

export type EventName = (typeof EVENTS)[keyof typeof EVENTS];

export interface EventPayloads {
  "index-progress": IndexProgress;
  "ai-status": AiState;
  "models-progress": ModelsProgress;
  "roots-changed": null;
  "stats-changed": Stats;
  "organize-progress": OrganizeProgress;   // Faz 4: kümeleme / karma / benzerlik ilerlemesi
  "cleanup-done": CleanupResult;
  "chat-token": ChatToken;
  "chat-progress": ChatProgress;
  "remote-pair": RemotePairEvent;
  "remote-devices-changed": null;
}

export type EventHandler<E extends EventName> = (payload: EventPayloads[E]) => void;

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

/** Tauri WebView içinde miyiz? */
export const isTauri: boolean = typeof window !== "undefined" && window.__TAURI_INTERNALS__ !== undefined;

const TOKEN_KEY = "dizin.remoteToken";
const NAME_KEY = "dizin.remoteName";

/** Eşleşmede alınan cihaz anahtarı (localStorage; özel pencerede sessionStorage). */
function readRemoteToken(): string | null {
  if (typeof window === "undefined" || isTauri) return null;
  try { const t = localStorage.getItem(TOKEN_KEY); if (t) return t; } catch { /* yok say */ }
  try { return sessionStorage.getItem(TOKEN_KEY); } catch { return null; }
}

let remoteToken: string | null = readRemoteToken();

/**
 * Telefon modu: Tauri değil ve sayfa Mac'in servisinden (localhost dışı bir adres) açılmış. Anahtar yoksa
 * eşleşme ekranı gösterilir (App.tsx). Mock yalnızca `pnpm dev`de (localhost).
 */
export const isRemote: boolean = !isTauri && typeof window !== "undefined" && !/^localhost$|^127\.0\.0\.1$/.test(window.location.hostname) && window.location.protocol.startsWith("http");

export function hasRemoteToken(): boolean {
  return remoteToken != null && remoteToken !== "";
}

export function setRemoteToken(token: string, name: string) {
  remoteToken = token;
  try { localStorage.setItem(TOKEN_KEY, token); localStorage.setItem(NAME_KEY, name); } catch { /* yok say */ }
  try { sessionStorage.setItem(TOKEN_KEY, token); } catch { /* yok say */ }
}

export function forgetRemoteToken() {
  remoteToken = null;
  try { localStorage.removeItem(TOKEN_KEY); } catch { /* yok say */ }
  try { sessionStorage.removeItem(TOKEN_KEY); } catch { /* yok say */ }
}

export function remoteDeviceName(): string {
  try { const n = localStorage.getItem(NAME_KEY); if (n) return n; } catch { /* yok say */ }
  const ua = typeof navigator !== "undefined" ? navigator.userAgent : "";
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  if (/Android/.test(ua)) return "Android telefon";
  return "Telefon";
}

const QR_KEY = "dizin.qrSecret";

/** QR'daki gizli parça (`#pair=`): portu bulan biri eşleşme bile başlatamasın. Adres çubuğundan silinir, oturumda kalır. */
export function qrSecret(): string {
  if (typeof window === "undefined") return "";
  const m = /#pair=([A-Za-z0-9_-]+)/.exec(window.location.hash);
  if (m) {
    try { sessionStorage.setItem(QR_KEY, m[1]); history.replaceState(null, "", window.location.pathname); } catch { /* adreste kalsın */ }
    return m[1];
  }
  try { return sessionStorage.getItem(QR_KEY) ?? ""; } catch { return ""; }
}

/** Eşleşme 1: bilgisayarda 6 haneli kod belirir (QR parçası doğruysa). */
export async function pairStart(name: string): Promise<{ expires_in: number }> {
  const r = await fetch("/api/pair/start", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ name, qr: qrSecret() }) });
  const d = (await r.json()) as { expires_in?: number; error?: string };
  if (!r.ok) throw new Error(d.error ?? `HTTP ${r.status}`);
  return { expires_in: d.expires_in ?? 120 };
}

/** Eşleşme 2: kod doğruysa cihaz anahtarı alınır ve saklanır. */
export async function pairComplete(code: string, name: string): Promise<void> {
  const r = await fetch("/api/pair/complete", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ code, name, qr: qrSecret() }) });
  const d = (await r.json()) as { token?: string; name?: string; error?: string };
  if (!r.ok || !d.token) throw new Error(d.error ?? `HTTP ${r.status}`);
  setRemoteToken(d.token, d.name ?? name);
}

type MockModule = typeof import("./mock");
let mockPromise: Promise<MockModule> | null = null;
function mock(): Promise<MockModule> {
  mockPromise ??= import("./mock");
  return mockPromise;
}

/** Telefon modunda bilgisayara özgü komutlar (diyalog / yıkıcı) sunucuda da 403'tür. */
const REMOTE_BLOCKED = new Set<string>(["add_root", "remove_root", "set_settings", "db_cleanup", "models_download", "open_file", "reveal_file", "dupes_trash", "pause_indexing", "resume_indexing", "remote_regenerate_token", "ai_restart"]);

export class RemoteUnauthorized extends Error {}

/** Komut çağır. */
export async function call<K extends CommandName>(name: K, args: Commands[K]["args"]): Promise<Commands[K]["result"]> {
  if (isTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<Commands[K]["result"]>(name, args as Record<string, unknown>);
  }
  if (isRemote) {
    if (name === "open_file") {
      // Telefon: dosyayı indir/aç
      const path = (args as { path: string }).path;
      window.open(fileUrl(path, true), "_blank");
      return null as Commands[K]["result"];
    }
    if (REMOTE_BLOCKED.has(name)) throw new Error("Bu işlem yalnızca bilgisayarda yapılabilir.");
    const r = await fetch(`/api/cmd/${name}`, { method: "POST", headers: { "Content-Type": "application/json", Authorization: `Bearer ${remoteToken}` }, body: JSON.stringify(args ?? {}) });
    if (r.status === 401) {
      // Anahtar geçersiz/iptal edilmiş: unut ve eşleşme ekranına dön. Anahtar zaten yoksa yeniden yükleme (döngü olur).
      const hadToken = hasRemoteToken();
      forgetRemoteToken();
      if (hadToken) setTimeout(() => window.location.reload(), 50);
      throw new RemoteUnauthorized("Eşleşme geçersiz; yeniden eşleş.");
    }
    const text = await r.text();
    let data: unknown = null;
    try { data = text ? JSON.parse(text) : null; } catch { data = text; }
    if (!r.ok) throw new Error(typeof data === "object" && data && "error" in data ? String((data as { error: unknown }).error) : `HTTP ${r.status}`);
    return data as Commands[K]["result"];
  }
  const m = await mock();
  return m.callMock(name, args);
}

// ---- Telefon: tek SSE bağlantısı, olay adına göre dağıtım ----
type AnyHandler = (payload: unknown) => void;
const remoteListeners = new Map<string, Set<AnyHandler>>();
let es: EventSource | null = null;
function ensureEventSource() {
  if (es || !isRemote) return;
  es = new EventSource(`/api/events?token=${encodeURIComponent(remoteToken ?? "")}`);
  es.onmessage = (m) => {
    try {
      const { event, payload } = JSON.parse(m.data) as { event: string; payload: unknown };
      for (const h of remoteListeners.get(event) ?? []) h(payload);
    } catch { /* bozuk satır */ }
  };
  es.onerror = () => { /* tarayıcı kendisi yeniden bağlanır */ };
}

/** Olay dinle; geri dönen fonksiyon aboneliği kaldırır. */
export async function on<E extends EventName>(event: E, cb: EventHandler<E>): Promise<UnlistenFn> {
  if (isTauri) {
    const { listen } = await import("@tauri-apps/api/event");
    return listen<EventPayloads[E]>(event, (e) => cb(e.payload));
  }
  if (isRemote) {
    ensureEventSource();
    const h = cb as AnyHandler;
    if (!remoteListeners.has(event)) remoteListeners.set(event, new Set());
    remoteListeners.get(event)!.add(h);
    return () => { remoteListeners.get(event)?.delete(h); };
  }
  const m = await mock();
  return m.onMock(event, cb);
}

/** Klasör seçme diyaloğu; iptalde null. Telefonda yok; tarayıcıda mock sahte bir yol döndürür. */
export async function pickDirectory(title: string): Promise<string | null> {
  if (isTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ directory: true, multiple: false, title });
    return typeof r === "string" ? r : null;
  }
  if (isRemote) return null;
  const m = await mock();
  return m.pickDirectoryMock();
}

/** Evet/Hayır onayı. Tauri'de yerel diyalog (`dialog:allow-ask` izni gerekir), tarayıcıda `confirm`. */
export async function confirmDialog(message: string, title?: string): Promise<boolean> {
  if (isTauri) {
    try {
      const { ask } = await import("@tauri-apps/plugin-dialog");
      return await ask(message, { title, kind: "warning" });
    } catch {
      /* izin yoksa tarayıcı onayına düş */
    }
  }
  return window.confirm(message);
}

/** Telefon modunda dosya adresi (`download` → indirme başlığı). */
export function fileUrl(path: string, download = false): string {
  return `/api/file?path=${encodeURIComponent(path)}&token=${encodeURIComponent(remoteToken ?? "")}${download ? "&download=1" : ""}`;
}

/**
 * Görsel kaynağı: Rust hazır asset URL'si döndürürse olduğu gibi; mutlak dosya yolu döndürürse
 * Tauri'de `convertFileSrc` (tauri.conf `assetProtocol` + CSP `img-src asset:`), telefonda `/api/file`.
 */
export async function imageSrc(src: string): Promise<string> {
  if (isRemote) {
    // Rust'ın ürettiği asset URL'si (asset://localhost/<yol> ya da http://asset.localhost/<yol>) telefonda çalışmaz; yola çevir
    const m = /^(?:asset:\/\/localhost\/|http:\/\/asset\.localhost\/)(.+)$/.exec(src);
    if (m) { try { return fileUrl(decodeURIComponent(m[1])); } catch { return fileUrl(m[1]); } }
    if (/^(https?|data|blob):/.test(src)) return src;
    return fileUrl(src);
  }
  if (/^(https?|asset|data|blob):/.test(src) || src.startsWith("http://asset.localhost")) return src;
  if (!isTauri) return src;
  const { convertFileSrc } = await import("@tauri-apps/api/core");
  return convertFileSrc(src);
}

/** Telefondan belge/fotoğraf yükle (ilk kökün `Dizin Telefondan/` klasörüne; izleyici indeksler). */
export async function uploadFile(file: File): Promise<{ path: string; bytes: number }> {
  if (!isRemote) throw new Error("yalnızca telefon modunda");
  const r = await fetch(`/api/upload?name=${encodeURIComponent(file.name)}`, { method: "POST", headers: { Authorization: `Bearer ${remoteToken}` }, body: file });
  const data = (await r.json()) as { path?: string; bytes?: number; error?: string };
  if (!r.ok) throw new Error(data.error ?? `HTTP ${r.status}`);
  return { path: data.path ?? "", bytes: data.bytes ?? 0 };
}

/** Hata nesnesini okunur metne çevir (Tauri hataları string veya {message}). */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}
