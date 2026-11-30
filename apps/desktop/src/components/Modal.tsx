import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import { useT } from "../i18n";
import { IconButton, cx } from "./ui";

/**
 * Modal diyalog: portal, karartma, Esc ile kapanır, açılınca ilk odaklanabilir öğeye odak verir,
 * kapanınca odağı geri döndürür. Başlık `aria-labelledby` ile bağlanır.
 */
export function Modal({ title, desc, onClose, children, footer, width = 760, className }: {
  title: string; desc?: string; onClose: () => void; children: ReactNode; footer?: ReactNode; width?: number; className?: string;
}) {
  const t = useT();
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useRef(`modal-${Math.random().toString(36).slice(2, 8)}`).current;

  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    const el = ref.current;
    const first = el?.querySelector<HTMLElement>("button, [href], input, select, textarea, [tabindex]:not([tabindex='-1'])");
    (first ?? el)?.focus();
    return () => prev?.focus?.();
  }, []);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); return; }
    if (e.key === "Tab" && ref.current) {
      // Basit odak tuzağı
      const items = Array.from(ref.current.querySelectorAll<HTMLElement>("button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])"));
      if (!items.length) return;
      const first = items[0], last = items[items.length - 1];
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
    }
  };

  return createPortal(
    <div className="fixed inset-0 z-[70] flex items-center justify-center bg-ink/40 p-6 anim-backdrop narrow:items-end narrow:p-0" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={onKeyDown}
        style={{ width, maxWidth: "100%" }}
        className={cx("flex max-h-[calc(100vh-48px)] flex-col overflow-hidden rounded-[16px] border border-line bg-surface shadow-pop outline-none anim-sheet-up narrow:!w-full narrow:max-h-[92dvh] narrow:rounded-b-none narrow:rounded-t-[20px] narrow:border-b-0 narrow:pb-[var(--safe-b)]", className)}
      >
        <header className="flex shrink-0 items-start justify-between gap-3 border-b border-line-2 px-5 py-3.5">
          <div className="min-w-0">
            <h2 id={titleId} className="font-display text-[15px] font-semibold tracking-[-0.01em] text-ink narrow:text-[17px]">{title}</h2>
            {desc && <p className="mt-0.5 text-[12px] text-ink-3">{desc}</p>}
          </div>
          <IconButton onClick={onClose} aria-label={t("common.close")} title={`${t("common.close")} (Esc)`}><X size={14} /></IconButton>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>
        {footer && <footer className="flex shrink-0 items-center justify-end gap-2 border-t border-line-2 bg-surface-2/60 px-5 py-3">{footer}</footer>}
      </div>
    </div>,
    document.body,
  );
}
