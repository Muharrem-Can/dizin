/** Dar ekran (telefon): kenar çubuğu çekmece, önizleme tam ekran. Eşik 700 px. */
import { useEffect, useState } from "react";

const QUERY = "(max-width: 700px)";

export function useIsNarrow(): boolean {
  const [narrow, setNarrow] = useState(() => (typeof window !== "undefined" ? window.matchMedia(QUERY).matches : false));
  useEffect(() => {
    const mq = window.matchMedia(QUERY);
    const onChange = () => setNarrow(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);
  return narrow;
}
