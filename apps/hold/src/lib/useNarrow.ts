import { useEffect, useState } from "react";

/** The window's width under which the viewer has no INFORMATIONS column. */
const NARROW = "(width < 900px)";

/**
 * Whether the window is too narrow for the viewer's column, followed as it is resized.
 * @returns `true` under 900 px.
 */
export function useNarrow(): boolean {
  const [narrow, setNarrow] = useState(() => window.matchMedia(NARROW).matches);
  useEffect(() => {
    const query = window.matchMedia(NARROW);
    const read = () => setNarrow(query.matches);
    read();
    query.addEventListener("change", read);
    return () => query.removeEventListener("change", read);
  }, []);
  return narrow;
}
