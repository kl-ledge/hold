import { useEffect, useState } from "react";
import type { TabView } from "../lib/snapshot";

/** How long a listing runs before the summary says « Lecture… »: a folder read faster never flashes it. */
export const READING_DELAY = 100;

/**
 * The line under the list: `6 dossiers · 8 fichiers, 316,8 Ko`, or `Lecture… 41 200 éléments`
 * while a folder is read. A listing starts with « Lecture… 0 élément »: for its first
 * {@link READING_DELAY} ms the line keeps what it said before, so that a folder read in no time
 * goes straight from one summary to the next.
 * @param props - `tab`, the active tab's view.
 * @returns The summary.
 */
export function Summary({ tab }: { tab: TabView }) {
  const reading = tab.listing === "reading";
  const [late, setLate] = useState(false);
  const [held, setHeld] = useState(reading ? "" : tab.summary);
  const key = `${tab.id}:${tab.path}`;
  useEffect(() => {
    if (!reading) setHeld(tab.summary);
  }, [reading, tab.summary]);
  useEffect(() => {
    if (!reading) {
      setLate(false);
      return;
    }
    const timer = setTimeout(() => setLate(true), READING_DELAY);
    return () => clearTimeout(timer);
  }, [reading, key]);
  return <div className="hold-summary">{reading && !late ? held : tab.summary}</div>;
}
