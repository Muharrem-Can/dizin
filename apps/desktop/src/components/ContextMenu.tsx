import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { cx } from "./ui";

export interface MenuItem { label: string; onSelect: () => void; disabled?: boolean; danger?: boolean; hint?: string }

/** Sağ tık menüsü. Portal ile body'ye çizilir; ok tuşları, Enter, Esc ve dış tıklama ile kapanır. */
export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  const [active, setActive] = useState(() => items.findIndex((i) => !i.disabled));

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    setPos({
      x: Math.min(x, window.innerWidth - r.width - 8),
      y: Math.min(y, window.innerHeight - r.height - 8),
    });
    el.focus();
  }, [x, y]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) onClose(); };
    const onScroll = () => onClose();
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onScroll);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onScroll);
    };
  }, [onClose]);

  const move = (d: number) => {
    let i = active;
    for (let k = 0; k < items.length; k++) {
      i = (i + d + items.length) % items.length;
      if (!items[i].disabled) break;
    }
    setActive(i);
  };

  return createPortal(
    <div
      ref={ref}
      role="menu"
      tabIndex={-1}
      className="fixed z-50 min-w-[168px] rounded-[9px] border border-line bg-surface/95 p-1 shadow-pop backdrop-blur-xl outline-none anim-fade-in"
      style={{ left: pos.x, top: pos.y }}
      onKeyDown={(e) => {
        if (e.key === "Escape") { e.preventDefault(); onClose(); }
        else if (e.key === "ArrowDown") { e.preventDefault(); move(1); }
        else if (e.key === "ArrowUp") { e.preventDefault(); move(-1); }
        else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); const it = items[active]; if (it && !it.disabled) { it.onSelect(); onClose(); } }
      }}
    >
      {items.map((it, i) => (
        <button
          key={it.label}
          type="button"
          role="menuitem"
          disabled={it.disabled}
          onMouseEnter={() => !it.disabled && setActive(i)}
          onClick={() => { it.onSelect(); onClose(); }}
          className={cx(
            "flex w-full items-center justify-between gap-4 rounded-[6px] px-2.5 py-1 text-left text-[12.5px]",
            it.disabled ? "text-ink-3" : i === active ? "bg-accent text-accent-fg" : "text-ink",
            it.danger && i !== active && !it.disabled && "text-err",
          )}
        >
          <span>{it.label}</span>
          {it.hint && <span className={cx("text-[11px]", i === active ? "text-accent-fg/80" : "text-ink-3")}>{it.hint}</span>}
        </button>
      ))}
    </div>,
    document.body,
  );
}
