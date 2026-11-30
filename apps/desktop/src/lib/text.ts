/**
 * Türkçe metin yardımcıları (arayüz tarafı). Rust'taki `dizin_core::text` ile aynı mantık:
 * NFC → Türkçe küçük harf (İ→i, I→ı) → ı/ş/ğ/ü/ö/ç katlama → kalan birleşik işaretler atılır.
 * Yalnızca vurgulama ve mock arama için; gerçek FTS Rust tarafında.
 */

export function trLower(s: string): string {
  return s.normalize("NFC").replace(/İ/g, "i").replace(/I/g, "ı").toLowerCase();
}

export function fold(s: string): string {
  return trLower(s)
    .replace(/ı/g, "i")
    .replace(/ş/g, "s")
    .replace(/ğ/g, "g")
    .replace(/ü/g, "u")
    .replace(/ö/g, "o")
    .replace(/ç/g, "c")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "");
}

/** Sorgu metnini vurgulanacak sözcüklere böler (2+ karakter). */
export function queryTerms(text: string): string[] {
  return Array.from(new Set(fold(text).split(/[^\p{L}\p{N}]+/u).filter((t) => t.length >= 2)));
}

/**
 * Metin içinde katlanmış sözcük eşleşmelerini bulur; orijinal metindeki aralıkları döndürür.
 * Katlama karakter sayısını korumaz (NFD ayrıştırması), bu yüzden karakter karakter eşleyerek yürür.
 */
export function highlightRanges(text: string, terms: string[]): Array<[number, number]> {
  if (!terms.length || !text) return [];
  // Her orijinal karakter için katlanmış hali; indeks haritası kur.
  const map: number[] = []; // katlanmış indeks → orijinal indeks
  let folded = "";
  for (let i = 0; i < text.length; i++) {
    const f = fold(text[i]);
    for (let k = 0; k < f.length; k++) map.push(i);
    folded += f;
  }
  const ranges: Array<[number, number]> = [];
  for (const term of terms) {
    let from = 0;
    while (from < folded.length) {
      const at = folded.indexOf(term, from);
      if (at < 0) break;
      const start = map[at];
      const end = map[Math.min(at + term.length - 1, map.length - 1)] + 1;
      ranges.push([start, end]);
      from = at + term.length;
    }
  }
  ranges.sort((a, b) => a[0] - b[0]);
  // Örtüşenleri birleştir
  const merged: Array<[number, number]> = [];
  for (const r of ranges) {
    const last = merged[merged.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else merged.push([r[0], r[1]]);
  }
  return merged;
}

export function basename(path: string): string {
  const p = path.replace(/[\\/]+$/, "");
  const i = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  return i >= 0 ? p.slice(i + 1) : p;
}

export function dirname(path: string): string {
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i > 0 ? path.slice(0, i) : "";
}

/** `~` kısaltmalı, okunur yol: /Users/ali/Downloads → ~/Downloads */
export function tildePath(path: string): string {
  const m = path.match(/^(\/Users\/[^/]+|\/home\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)(.*)$/);
  return m ? `~${m[2]}` : path;
}
