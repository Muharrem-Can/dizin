import { cx } from "./ui";

/** İnce ilerleme çubuğu; `value` 0..1, yoksa belirsiz (kayan) animasyon. */
export function ProgressBar({ value, tone = "accent", className, height = 4 }: { value?: number | null; tone?: "accent" | "ai"; className?: string; height?: number }) {
  const indeterminate = value == null || !Number.isFinite(value);
  const pct = indeterminate ? 0 : Math.max(0, Math.min(1, value)) * 100;
  return (
    <div
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(pct)}
      className={cx("relative w-full overflow-hidden rounded-full bg-line-2", className)}
      style={{ height }}
    >
      {indeterminate ? (
        <div className={cx("absolute inset-y-0 w-1/3 rounded-full", tone === "ai" ? "bg-ai" : "bg-accent")} style={{ animation: "indeterminate 1.4s ease-in-out infinite" }} />
      ) : (
        <div className={cx("h-full rounded-full transition-[width] duration-300", tone === "ai" ? "bg-ai" : "bg-accent")} style={{ width: `${pct}%` }} />
      )}
    </div>
  );
}
