/** Klavye tuşu rozeti. */
export function Kbd({ children, className = "" }: { children: string; className?: string }) {
  return (
    <kbd
      className={`inline-flex h-[17px] min-w-[17px] items-center justify-center rounded-[4px] border border-line-2 bg-kbd px-1 font-sans text-[10.5px] font-medium leading-none text-ink-2 ${className}`}
    >
      {children}
    </kbd>
  );
}
