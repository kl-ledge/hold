import { useEffect, useState } from "react";

/** The window's width under which the viewer has no INFORMATIONS column. */
const NARROW = "(width < 900px)";

/**
 * Whether the window is too narrow for the viewer's column, followed as it is resized.
 * @returns `true` under 900 px.
 */
export function useNarrow(): boolean {
  return useMedia(NARROW);
}

/**
 * Whether a media query matches, followed as the window is resized (or Taille de l'interface changes).
 * @param media - The query, such as `(width < 1080px)`.
 * @returns It matches.
 */
export function useMedia(media: string): boolean {
  const [matches, setMatches] = useState(() => window.matchMedia(media).matches);
  useEffect(() => {
    const query = window.matchMedia(media);
    const read = () => setMatches(query.matches);
    read();
    query.addEventListener("change", read);
    return () => query.removeEventListener("change", read);
  }, [media]);
  return matches;
}
