import { useEffect, useState } from "react";
import { gitLineText } from "../lib/gitTags";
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
 * Under 480 px of height the panes' lines fold and the active pane's is drawn at the right of the command line
 * (`className` `hold-cmdline-status`, spec 0.8.1). In a Git repository the line starts with the branch, in full ink, and
 * its ahead and behind: `main · 2 ↑ 1 ↓ · 3 dossiers · 9 fichiers`; past 3 s, `Git trop lent ici : état non montré · …`
 * (lot 8, decision 257).
 * A remote folder read slowly adds its session's note: `Lecture… 1 200 éléments · vps-prod répond lentement`.
 * @param props - `tab`, the active tab's view; `className`, where it is drawn (`hold-summary` by default); `note`, the slow session's words.
 * @returns The summary.
 */
export function Summary({ tab, className = "hold-summary", note = null }: { tab: TabView; className?: string; note?: string | null }) {
  return tab.results ? (
    <div role="status" className={className}>
      {tab.results.status}
    </div>
  ) : (
    <FolderSummary tab={tab} className={className} note={note} />
  );
}

/**
 * A folder's summary, held while a listing starts (see {@link Summary}).
 * @param props - `tab`, the active tab's view; `className`; `note` (the slow session's words, after the count).
 * @returns The summary.
 */
function FolderSummary({ tab, className, note }: { tab: TabView; className: string; note: string | null }) {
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
  const git = gitLineText(tab.git);
  return (
    <div className={className}>
      {git &&
        ("slow" in git ? (
          `${git.slow} · `
        ) : (
          <>
            <span className="hold-git-branch">{git.branch}</span>
            {`${git.rest} · `}
          </>
        ))}
      {holding ? held.text : tab.summary}
      {!holding && note}
    </div>
  );
}
