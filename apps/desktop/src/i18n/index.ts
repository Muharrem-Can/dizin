/**
 * Basit i18n: `t(key, params)`; `{name}` yer tutucuları doldurur.
 * Dil `ui` store'unda tutulur; bileşenler `useT()` ile yeniden çizilir.
 */
import { useCallback } from "react";
import { tr, type I18nKey } from "./tr";
import { en } from "./en";
import { useUiStore } from "../stores/ui";
import { CATEGORIES } from "../lib/ipc-contract";
import type { Lang } from "../lib/format";

const tables: Record<Lang, Record<I18nKey, string>> = { tr, en };

export type { I18nKey };
export type Params = Record<string, string | number>;

export function translate(lang: Lang, key: I18nKey, params?: Params): string {
  let s = tables[lang][key] ?? tables.tr[key] ?? key;
  if (params) for (const [k, v] of Object.entries(params)) s = s.replace(`{${k}}`, String(v));
  return s;
}

/** Bileşen dışı kullanım (store'lar, yardımcılar). */
export function t(key: I18nKey, params?: Params): string {
  return translate(useUiStore.getState().lang, key, params);
}

/** Bileşen içi: dil değişince yeniden çizer. */
export function useT() {
  const lang = useUiStore((s) => s.lang);
  return useCallback((key: I18nKey, params?: Params) => translate(lang, key, params), [lang]);
}

/** Kategori kimliği → görünen ad. */
export function categoryName(id: string, lang: Lang): string {
  return CATEGORIES.find((c) => c.id === id)?.[lang] ?? id;
}

/**
 * Kenar çubuğundan etiket tıklanınca sorguya eklenen sözcük. Rust'taki kural tabanlı ayrıştırıcının
 * kategori sözlüğüyle eşleşmesi beklenir (§9.2).
 */
const CATEGORY_QUERY_WORD: Record<string, { tr: string; en: string }> = {
  "sözleşme": { tr: "sözleşme", en: "contract" },
  "mevzuat_talimat": { tr: "mevzuat", en: "regulation" },
  "dilekçe_yazışma": { tr: "dilekçe", en: "petition" },
  "fatura_dekont": { tr: "fatura", en: "invoice" },
  "kimlik_resmi_belge": { tr: "kimlik", en: "official" },
  "rapor": { tr: "rapor", en: "report" },
  "rehber_kılavuz": { tr: "kılavuz", en: "guide" },
  "sunum": { tr: "sunum", en: "presentation" },
  "tablo_veri": { tr: "tablo", en: "spreadsheet" },
  "kaynak_kod": { tr: "kaynak kod", en: "source code" },
  "tasarım": { tr: "tasarım", en: "design" },
  "fotoğraf": { tr: "fotoğraf", en: "photo" },
  "görsel": { tr: "görsel", en: "image" },
  "ekran_görüntüsü": { tr: "ekran görüntüsü", en: "screenshot" },
  "kurulum_dosyası": { tr: "kurulum dosyası", en: "installer" },
  "arşiv": { tr: "arşiv", en: "archive" },
  "medya": { tr: "medya", en: "media" },
  "not_taslak": { tr: "not", en: "notes" },
  "diğer": { tr: "diğer", en: "other" },
};
export function categoryQueryWord(id: string, lang: Lang): string {
  return CATEGORY_QUERY_WORD[id]?.[lang] ?? id.replace(/_/g, " ");
}
