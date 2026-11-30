/**
 * Küçük primitifler: Button, IconButton, Switch, Select, Section, Row, Spinner, Dot.
 * Dar ekranda (`narrow:`) hedefler büyür (≥ 40 px), satırlar alt alta iner.
 */
import type { ButtonHTMLAttributes, ReactNode, SelectHTMLAttributes } from "react";

export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

type Variant = "primary" | "default" | "ghost" | "danger";
type Size = "sm" | "md";

export function Button({
  variant = "default", size = "md", className, children, ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: Size }) {
  const base = "inline-flex items-center justify-center gap-1.5 rounded-[9px] font-medium whitespace-nowrap select-none transition-[background-color,color,box-shadow,transform,filter] duration-150 active:scale-[0.985] disabled:opacity-45 disabled:cursor-default disabled:active:scale-100";
  const sizes = size === "sm" ? "h-7 px-2.5 text-[12px] narrow:h-9 narrow:px-3 narrow:text-[13px]" : "h-8 px-3.5 text-[13px] narrow:h-10 narrow:px-4 narrow:text-[14px]";
  const variants: Record<Variant, string> = {
    primary: "bg-accent text-accent-fg shadow-[inset_0_1px_0_rgba(255,255,255,0.18),0_1px_2px_rgba(20,22,58,0.2)] hover:brightness-[1.06] active:brightness-95",
    default: "bg-surface text-ink border border-line shadow-[0_1px_1px_rgba(20,22,58,0.04)] hover:bg-hover active:bg-line-2",
    ghost: "bg-transparent text-ink-2 hover:bg-hover hover:text-ink",
    danger: "bg-err/10 text-err border border-err/20 hover:bg-err/15",
  };
  return (
    <button type="button" className={cx(base, sizes, variants[variant], className)} {...rest}>
      {children}
    </button>
  );
}

export function IconButton({ className, children, ...rest }: ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      className={cx("inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[8px] text-ink-2 transition-colors hover:bg-hover hover:text-ink active:bg-line-2 disabled:opacity-40 narrow:h-9 narrow:w-9", className)}
      {...rest}
    >
      {children}
    </button>
  );
}

export function Switch({ checked, onChange, label, hint, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean }) {
  return (
    <label className={cx("flex items-start justify-between gap-4 py-2.5 narrow:py-3", disabled && "opacity-50")}>
      <span className="min-w-0">
        <span className="block text-[13px] text-ink narrow:text-[14.5px]">{label}</span>
        {hint && <span className="mt-0.5 block text-[11.5px] leading-snug text-ink-3 narrow:text-[12.5px]">{hint}</span>}
      </span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={cx(
          "relative mt-0.5 h-[24px] w-[42px] shrink-0 rounded-full transition-colors duration-200",
          checked ? "bg-accent" : "bg-line",
        )}
      >
        <span className={cx("absolute left-0 top-[2px] h-5 w-5 rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.25)] transition-transform duration-200", checked ? "translate-x-[20px]" : "translate-x-[2px]")} />
      </button>
    </label>
  );
}

export function Select({ className, children, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <span className={cx("relative inline-flex", className)}>
      <select
        className="h-8 max-w-full appearance-none rounded-[9px] border border-line bg-surface pl-3 pr-8 text-[13px] text-ink shadow-[0_1px_1px_rgba(20,22,58,0.04)] hover:bg-hover narrow:h-10 narrow:text-[14px]"
        {...rest}
      >
        {children}
      </select>
      <svg aria-hidden className="pointer-events-none absolute right-2.5 top-1/2 h-3 w-3 -translate-y-1/2 text-ink-3" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
        <path d="M3 4.5l3 3 3-3" />
      </svg>
    </span>
  );
}

/** Ayar bölümü: başlık + kart. */
export function Section({ title, desc, children, actions }: { title: string; desc?: string; children: ReactNode; actions?: ReactNode }) {
  return (
    <section className="mb-7">
      <header className="mb-2.5 flex items-end justify-between gap-3 narrow:flex-col narrow:items-start narrow:gap-2">
        <div>
          <h2 className="font-display text-[15px] font-semibold tracking-[-0.01em] text-ink narrow:text-[17px]">{title}</h2>
          {desc && <p className="mt-0.5 max-w-[60ch] text-[12px] leading-snug text-ink-3 narrow:text-[13px]">{desc}</p>}
        </div>
        {actions && <div className="flex shrink-0 flex-wrap items-center gap-1.5">{actions}</div>}
      </header>
      <div className="rounded-[14px] border border-line bg-surface px-4 py-1 shadow-[0_1px_2px_rgba(20,22,58,0.03)] narrow:px-3.5">{children}</div>
    </section>
  );
}

/** Kart satırı: etiket solda, denetim sağda; dar ekranda denetim alta iner. */
export function Row({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-line-2 py-2.5 last:border-b-0 narrow:flex-col narrow:items-stretch narrow:gap-2 narrow:py-3">
      <span className="min-w-0">
        <span className="block text-[13px] text-ink narrow:text-[14.5px]">{label}</span>
        {hint && <span className="mt-0.5 block text-[11.5px] leading-snug text-ink-3 narrow:text-[12.5px]">{hint}</span>}
      </span>
      <span className="flex shrink-0 flex-wrap items-center gap-2 text-[12.5px] text-ink-2 narrow:text-[13.5px]">{children}</span>
    </div>
  );
}

export function Spinner({ className }: { className?: string }) {
  return (
    <svg className={cx("h-3.5 w-3.5 animate-spin text-ink-3", className)} viewBox="0 0 16 16" fill="none" aria-hidden>
      <circle cx="8" cy="8" r="6" stroke="currentColor" strokeOpacity="0.25" strokeWidth="2" />
      <path d="M14 8a6 6 0 0 0-6-6" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}

export function Dot({ tone, pulse, className }: { tone: "ok" | "warn" | "err" | "accent" | "muted"; pulse?: boolean; className?: string }) {
  const tones = { ok: "bg-ok", warn: "bg-warn", err: "bg-err", accent: "bg-accent", muted: "bg-ink-3" };
  return <span aria-hidden className={cx("inline-block h-[7px] w-[7px] rounded-full", tones[tone], pulse && "anim-pulse", className)} />;
}

/** Bölüm başlığı (kenar çubuğu / önizleme): küçük büyük harf etiketi. */
export function Eyebrow({ children, className }: { children: ReactNode; className?: string }) {
  return <span className={cx("text-[11px] font-semibold uppercase tracking-[0.07em] text-ink-3", className)}>{children}</span>;
}

/** Alttan açılan sayfanın tutamacı (dar ekran). */
export function Grabber() {
  return <span aria-hidden className="mx-auto mb-1 mt-2 block h-[5px] w-10 rounded-full bg-line" />;
}
