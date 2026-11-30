/** Sayı, boyut ve tarih biçimlendirme — yerel ayara göre (tr-TR / en-US). */

export type Lang = "tr" | "en";

const locale = (lang: Lang) => (lang === "tr" ? "tr-TR" : "en-US");

export function formatInt(n: number, lang: Lang): string {
  return new Intl.NumberFormat(locale(lang)).format(n);
}

export function formatBytes(bytes: number, lang: Lang): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  // Finder gibi ondalık (1 GB = 1.000.000.000 B)
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let u = 0;
  while (v >= 1000 && u < units.length - 1) {
    v /= 1000;
    u++;
  }
  const digits = u === 0 ? 0 : v < 10 ? 1 : 0;
  return `${new Intl.NumberFormat(locale(lang), { maximumFractionDigits: digits, minimumFractionDigits: digits }).format(v)} ${units[u]}`;
}

/** Kısa tarih: bugün → saat; bu yıl → "2 Ağu"; aksi → "2 Ağu 2025". */
export function formatDate(ms: number, lang: Lang, now = Date.now()): string {
  const d = new Date(ms);
  const n = new Date(now);
  const sameDay = d.toDateString() === n.toDateString();
  if (sameDay) return new Intl.DateTimeFormat(locale(lang), { hour: "2-digit", minute: "2-digit" }).format(d);
  if (d.getFullYear() === n.getFullYear()) return new Intl.DateTimeFormat(locale(lang), { day: "numeric", month: "short" }).format(d);
  return new Intl.DateTimeFormat(locale(lang), { day: "numeric", month: "short", year: "numeric" }).format(d);
}

export function formatDateTime(ms: number, lang: Lang): string {
  return new Intl.DateTimeFormat(locale(lang), { dateStyle: "medium", timeStyle: "short" }).format(new Date(ms));
}

export function formatPercent(v: number, lang: Lang): string {
  return new Intl.NumberFormat(locale(lang), { style: "percent", maximumFractionDigits: 0 }).format(v);
}

/** Klavye kısayolu etiketi: platforma göre ⌘ / Ctrl. */
export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
export const modKey = isMac ? "⌘" : "Ctrl";
