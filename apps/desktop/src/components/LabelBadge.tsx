import { Sparkles, UserRound } from "lucide-react";
import type { Label } from "../lib/ipc-contract";
import { useT, categoryName } from "../i18n";
import { useUiStore } from "../stores/ui";
import { formatPercent } from "../lib/format";
import { cx } from "./ui";

/**
 * Etiket rozeti. AI kaynaklıysa ✦ taşır ve üzerine gelince "neden"/güven gösterir (spec §11 şeffaflık).
 * Kaynak: rule (uzantı/yol) · llm (yerel model) · user.
 */
export function LabelBadge({ label, className, size = "sm" }: { label: Label; className?: string; size?: "sm" | "md" }) {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const name = categoryName(label.category, lang);
  const tip =
    label.source === "llm"
      ? `${t("label.llm", { p: formatPercent(label.confidence, lang) })}\n${t("label.why")}`
      : label.source === "user"
        ? t("label.user")
        : t("label.rule");
  return (
    <span
      title={tip}
      aria-label={`${name} — ${tip.split("\n")[0]}`}
      className={cx(
        "inline-flex max-w-full items-center gap-1 rounded-full border whitespace-nowrap",
        size === "sm" ? "h-[18px] px-1.5 text-[11px]" : "h-[22px] px-2 text-[12px]",
        label.source === "llm" ? "border-transparent bg-ai-soft text-ai" : "border-line-2 bg-surface-2 text-ink-2",
        className,
      )}
    >
      {label.source === "llm" && <Sparkles size={size === "sm" ? 10 : 12} strokeWidth={2.2} aria-hidden />}
      {label.source === "user" && <UserRound size={size === "sm" ? 10 : 12} strokeWidth={2.2} aria-hidden />}
      <span className="truncate">{name}</span>
    </span>
  );
}
