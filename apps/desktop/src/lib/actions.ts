/**
 * Faz 4 ortak yardımcıları: dosya sistemi değişince (taşıma / çöp / geri al) etkilenen sorguları tazele,
 * batch geri almayı toast ile raporla. Ekranlar (Düzenle, Yinelenenler, Geri al, toast eylemi) aynı yolu kullanır.
 */
import type { QueryClient } from "@tanstack/react-query";
import type { ApplyOut } from "./ipc-contract";
import { call, errorText } from "./ipc";
import { basename } from "./text";
import { t } from "../i18n";
import { useUiStore } from "../stores/ui";
import { useSearchStore } from "../stores/search";

/** Klasör görünümü, geri al listesi ve arama sonuçları yeniden çekilir (yollar değişti). */
export function afterFsChange(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: ["folder"] });
  void qc.invalidateQueries({ queryKey: ["undo_list"] });
  void qc.invalidateQueries({ queryKey: ["preview"] });
  useSearchStore.getState().rerun();
}

/** Atlanan satırları toast ayrıntısına çevir: "dosya — neden". */
export function skippedLines(skipped: [string, string][]): string[] {
  return skipped.map(([p, r]) => `${basename(p)} — ${r}`);
}

/** Batch'i geri al; sonucu toast'la. Hata durumunda null. */
export async function undoBatch(batchId: string, qc: QueryClient): Promise<ApplyOut | null> {
  const push = useUiStore.getState().pushToast;
  try {
    const out = await call("undo_apply", { batch_id: batchId });
    push({
      tone: out.skipped.length ? "warn" : "ok",
      text: t("undo.result", { a: out.applied, s: out.skipped.length }),
      details: skippedLines(out.skipped),
    });
    afterFsChange(qc);
    return out;
  } catch (e) {
    push({ tone: "err", text: errorText(e) });
    return null;
  }
}
