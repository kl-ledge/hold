import { useEffect, useState } from "react";
import type { TabView } from "../lib/snapshot";

/** How long a listing runs before the summary says « Lecture… »: a folder read faster never flashes it. */
export const READING_DELAY = 100;

/**
 * The line under the list: `6 dossiers · 8 fichiers, 316,8 Ko`, or `Lecture… 41 200 éléments`
 * while a folder is read. A listing starts with « Lecture… 0 élément »: for its first
 * {@link READING_DELAY} ms the line keeps what it said before, so that a folder read in no time
 * goes straight from one summary to the next. What it keeps is the same tab's: a tab shown again
 * never shows the summary of the tab left. A search's results tab says where its search stands
 * instead: `Recherche… 12 430 fichiers lus · 37 trouvés · D:\Projets\2024\…`, then its end line.
 * @param props - `tab`, the active tab's view.
 * @returns The summary.
 */
export function Summary({ tab }: { tab: TabView }) {
  return tab.results ? (
    <div role="status" className="hold-summary">
      {tab.results.status}
    </div>
  ) : (
    <FolderSummary tab={tab} />
  );
}

/**
 * A folder's summary, held while a listing starts (see {@link Summary}).
 * @param props - `tab`, the active tab's view.
 * @returns The summary.
 */
function FolderSummary({ tab }: { tab: TabView }) {
  const reading = tab.listing === "reading";
  const [late, setLate] = useState(false);
  const [held, setHeld] = useState({ tab: tab.id, text: reading ? "" : tab.summary });
  const key = `${tab.id}:${tab.path}`;
  useEffect(() => {
    if (!reading) setHeld({ tab: tab.id, text: tab.summary });
  }, [reading, tab.id, tab.summary]);
  useEffect(() => {
    if (!reading) {
      setLate(false);
      return;
    }
    const timer = setTimeout(() => setLate(true), READING_DELAY);
    return () => clearTimeout(timer);
  }, [reading, key]);
  const holding = reading && !late && held.tab === tab.id;
  return <div className="hold-summary">{holding ? held.text : tab.summary}</div>;
}
