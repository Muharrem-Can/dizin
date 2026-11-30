import { useEffect } from "react";
import { createPortal } from "react-dom";
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-react";
import { useT } from "../i18n";
import { useUiStore, type Toast } from "../stores/ui";
import { Button, IconButton, cx } from "./ui";

const ICONS = {
  ok: <CheckCircle2 size={15} className="text-ok" aria-hidden />,
  warn: <AlertTriangle size={15} className="text-warn" aria-hidden />,
  err: <XCircle size={15} className="text-err" aria-hidden />,
  info: <Info size={15} className="text-accent" aria-hidden />,
};

function ToastItem({ toast }: { toast: Toast }) {
  const t = useT();
  const dismiss = useUiStore((s) => s.dismissToast);
  useEffect(() => {
    if (!toast.timeout) return;
    const h = setTimeout(() => dismiss(toast.id), toast.timeout);
    return () => clearTimeout(h);
  }, [toast.id, toast.timeout, dismiss]);
  const details = toast.details ?? [];
  return (
    <div
      role={toast.tone === "err" ? "alert" : "status"}
      className={cx(
        "pointer-events-auto flex items-start gap-2.5 rounded-[12px] border border-line bg-surface/95 px-3.5 py-3 shadow-pop backdrop-blur-xl anim-sheet-up",
        toast.tone === "err" && "border-err/40",
      )}
    >
      <span className="mt-[1px] shrink-0">{ICONS[toast.tone]}</span>
      <div className="min-w-0 flex-1">
        <p className="text-[12.5px] leading-snug text-ink">{toast.text}</p>
        {details.length > 0 && (
          <ul className="mt-1 space-y-0.5 text-[11px] leading-snug text-ink-3">
            {details.slice(0, 5).map((d, i) => <li key={i} className="truncate" title={d}>{d}</li>)}
            {details.length > 5 && <li>… +{details.length - 5}</li>}
          </ul>
        )}
        {toast.action && (
          <Button
            size="sm"
            className="mt-1.5"
            onClick={() => { dismiss(toast.id); void toast.action?.onClick(); }}
          >
            {toast.action.label}
          </Button>
        )}
      </div>
      <IconButton onClick={() => dismiss(toast.id)} aria-label={t("toast.dismiss")} className="-mr-1 -mt-0.5 h-5 w-5"><X size={12} /></IconButton>
    </div>
  );
}

/** Sağ altta, durum çubuğu ve ekran alt çubuğunun üstünde toast yığını (en fazla 4). Sonuç ve "Geri al" için kullanılır. */
export function ToastHost() {
  const toasts = useUiStore((s) => s.toasts);
  if (typeof document === "undefined") return null;
  return createPortal(
    <div className="pointer-events-none fixed bottom-[44px] right-4 z-[60] flex w-[360px] max-w-[calc(100vw-32px)] flex-col gap-2 narrow:bottom-[calc(70px+var(--safe-b))] narrow:left-3 narrow:right-3 narrow:w-auto narrow:max-w-none" aria-live="polite">
      {toasts.map((toast) => <ToastItem key={toast.id} toast={toast} />)}
    </div>,
    document.body,
  );
}
