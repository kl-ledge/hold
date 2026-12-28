import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { middle, pathRoot } from "../lib/middle";
import type { DuplicatesView } from "../lib/snapshot";
import { GoButton, type UsageMenuAt, type UsageSide } from "./UsageMenu";

/** What the duplicates' controls ask Rust; the pane binds them to the commands. */
export interface DupActions {
  /** « Chercher les doublons », pressed or released. */
  search: () => void;
  /** « Taille minimale », as typed (« 500 Ko »). */
  setMin: (text: string) => void;
  /** « Arrêter » while the files are read: the list closes and the map is back (decision 204). */
  stop: () => void;
  /** A click on a copy: the cursor goes there and the copy is marked or unmarked. */
  toggle: (group: number, copy: number) => void;
  /** The button at the end of a copy's folder: that folder in the pane beside, the cursor on the copy. */
  open: (group: number, copy: number) => void;
  /** A right click on a copy. */
  menu: (at: UsageMenuAt) => void;
  /** The pane beside the measure. */
  side: UsageSide;
  /** « Marquer tous sauf le plus ancien » / « … sauf le plus récent ». */
  markAllBut: (keep: "oldest" | "newest") => void;
}

/** « Fichier de Windows ou d’un programme : à laisser. », under a protected copy. */
export const PROTECTED = "Fichier de Windows ou d’un programme : à laisser.";

/**
 * An alert line of the measure.
 * @param props - `text`.
 * @returns The line.
 */
export const Alert = ({ text }: { text: string }) => (
  <div className="hold-alert" role="alert">
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7.5v5.5M12 16.5v.01" />
    </svg>
    <span>{text}</span>
  </div>
);

/**
 * « Taille minimale », shown with the search only (the mockup): it reads the size Rust keeps in
 * the measure (decisions 179, 201), so nothing is written here.
 * @param props - `shown`, Rust's `minText`; `setMin`, sends what was typed.
 * @returns The field.
 */
function MinField({ shown, setMin: send }: { shown: string; setMin: (text: string) => void }) {
  const [min, setMin] = useState(shown);
  // (a size Rust wrote, or read back from what was typed, replaces the field)
  useEffect(() => setMin(shown), [shown]);
  const commit = () => {
    if (min.trim() !== "" && min !== shown) send(min.trim());
  };
  return (
    <label className="l8-check">
      Taille minimale{" "}
      <input
        className="hold-modal-field"
        value={min}
        aria-label="Taille minimale"
        spellCheck={false}
        onChange={(e) => setMin(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          else if (e.key === "Escape") setMin(shown);
        }}
      />
    </label>
  );
}

/**
 * The line above the list: « Chercher les doublons » (decision 31) and, with the search,
 * « Taille minimale » and, once found, the groups and what they waste.
 * @param props - `dups`, the search or `null` while the map shows; `busy`, the measure still walks.
 * @returns The line.
 */
export function DupTools({ dups, busy, act }: { dups: DuplicatesView | null; busy: boolean; act: DupActions }) {
  const found = dups !== null && !dups.running && dups.summary !== "";
  return (
    <div className="l8-dtools">
      <button
        type="button"
        tabIndex={-1}
        className="hold-modal-button"
        aria-pressed={dups !== null}
        aria-disabled={busy || undefined}
        onClick={busy ? undefined : act.search}
      >
        Chercher les doublons
      </button>
      {dups !== null && <MinField shown={dups.minText} setMin={act.setMin} />}
      {found && (
        <span className="l8-dsum">
          {boldWaste(dups.summary)}
          {dups.skippedText !== "" && <small>{dups.skippedText}</small>}
        </span>
      )}
    </div>
  );
}

/** « 3 groupes · 57,2 Mo à gagner », the size in bold as the mockup writes it. */
function boldWaste(summary: string) {
  const m = /^(.* · )(.+)( à gagner)$/.exec(summary);
  if (!m) return summary;
  return (
    <>
      {m[1]}
      <b>{m[2]}</b>
      {m[3]}
    </>
  );
}

/**
 * Rust's « nothing found » sentence, its folder in the monospace font (scene 20) when it ends
 * with it.
 * @param text - `noneText`.
 * @param path - The folder searched.
 * @returns The sentence.
 */
function monoPath(text: string, path: string) {
  if (path === "" || !text.endsWith(path)) return text;
  return (
    <>
      {text.slice(0, text.length - path.length)}
      <span className="hold-mono">{path}</span>
    </>
  );
}

/**
 * The search below the line: the reading, nothing found, or the groups with their marks and the
 * footer that says what F8 sends to the bin.
 * @param props - `dups`, the search; `act`, its commands.
 * @returns The body of the pane.
 */
export function DupBody({ dups, act }: { dups: DuplicatesView; act: DupActions }) {
  // (a refusal, « Taille illisible » too, is said in every state: decision 200)
  const said = dups.say !== "" && <Alert text={dups.say} />;
  if (dups.running)
    return (
      <>
        {said}
        <div className="l8-dread" role="status">
          <span>{dups.readingText}</span>
          <span
            className="hold-copy-bar"
            role="progressbar"
            aria-label="Lecture"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={dups.toRead > 0 ? Math.round((dups.read / dups.toRead) * 100) : 0}
          >
            <span style={{ width: `${dups.toRead > 0 ? (dups.read / dups.toRead) * 100 : 0}%` }} />
          </span>
          <button type="button" tabIndex={-1} className="hold-modal-button" onClick={act.stop}>
            Arrêter
          </button>
        </div>
      </>
    );
  if (dups.noneText !== "")
    return (
      <>
        {said}
        <div className="l8-dnone" role="status">
          <span>{monoPath(dups.noneText, dups.path)}</span>
          <small>Baissez la taille minimale pour chercher plus petit.</small>
        </div>
      </>
    );
  if (dups.cancelled || dups.groups.length === 0) return said || null;
  return (
    <>
      <div className="l8-dtools">
        <button type="button" tabIndex={-1} className="hold-modal-button" onClick={() => act.markAllBut("oldest")}>
          Marquer tous sauf le plus ancien
        </button>
        <button type="button" tabIndex={-1} className="hold-modal-button" onClick={() => act.markAllBut("newest")}>
          … sauf le plus récent
        </button>
      </div>
      {said}
      <DupList dups={dups} act={act} />
      <div className="l8-dfoot" role="status">
        {dups.footer}
      </div>
    </>
  );
}

/** A character of a copy's folder: Geist Mono at 12 px advances 7.2 px; a little more, so that the cut text never meets the end's ellipsis. */
const PATH_CHAR = 7.5;
/** What the button at the end of a copy's folder takes: its width and the gap before it. */
const GO_ROOM = 34;

/**
 * How many characters fit the folders' column: they all have its width, whatever their text, so the first one is
 * measured, again as the list is resized and as the groups change.
 * @param list - The list.
 * @param again - What changes the rows.
 * @returns The characters, or `null` while nothing is laid out (and in tests): the folder is then shown whole.
 */
function usePathChars(list: RefObject<HTMLDivElement | null>, again: unknown): number | null {
  const [chars, setChars] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = list.current;
    if (!el) return;
    const read = () => {
      // (the button's room is kept on every row: the text does not move as it shows)
      const px = (el.querySelector(".l8-dwhere")?.getBoundingClientRect().width ?? 0) - GO_ROOM;
      setChars(px > 0 ? Math.floor(px / PATH_CHAR) : null);
    };
    read();
    if (typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver(read);
    observer.observe(el);
    return () => observer.disconnect();
  }, [list, again]);
  return chars;
}

/**
 * The groups and their copies. A copy's folder is cut by the middle with the search's `middle()`, only its root kept
 * at the start (`C:\…s du téléphone\Marie`, decision 253): the copies of a group share the start of their folders,
 * what tells them apart is at the end. The whole path is the tip.
 * @param props - `dups`, the search with its groups; `act`, its commands.
 * @returns The list.
 */
function DupList({ dups, act }: { dups: DuplicatesView; act: DupActions }) {
  const list = useRef<HTMLDivElement>(null);
  const [cg, cc] = dups.cursor;
  const chars = usePathChars(list, dups.groups);
  // (the copy under the cursor stays in sight)
  useLayoutEffect(() => {
    list.current?.querySelector<HTMLElement>(".l8-dup.is-cursor")?.scrollIntoView?.({ block: "nearest" });
  }, [cg, cc]);
  return (
    <div ref={list} role="listbox" aria-label="Doublons" aria-multiselectable="true" className="l8-ulist l8-dlist">
      {dups.groups.map((group, g) => (
        <div key={`${g}:${group.name}`} role="group" aria-label={group.name}>
          <div className="l8-dgroup">{boldTitle(group.title, group.name)}</div>
          {group.copies.map((copy, c) => (
            <div
              key={copy.path}
              role="option"
              className={`l8-dup${copy.marked ? " is-marked" : ""}${copy.protected ? " is-off" : ""}${g === cg && c === cc ? " is-cursor" : ""}`}
              aria-selected={copy.marked}
              onClick={() => act.toggle(g, c)}
              onContextMenu={(e) => {
                e.preventDefault();
                act.menu({ item: { kind: "copy", group: g, copy: c }, name: group.name, x: e.clientX, y: e.clientY });
              }}
            >
              <span className="l8-dmark" />
              <span className="l8-dwhere">
                <span className="l8-dpath" title={copy.path}>
                  {chars === null ? copy.folder : middle(copy.folder, chars, pathRoot(copy.folder) || undefined)}
                </span>
                <GoButton side={act.side} onOpen={() => act.open(g, c)} />
              </span>
              <span className="l8-ddate">{copy.date}</span>
              {copy.protected && <span className="l8-dwhy">{PROTECTED}</span>}
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

/** « 4 exemplaires de IMG_2041.jpg, 3,8 Mo chacun · 11,4 Mo à gagner », its head (up to the name) in bold as the mockup writes it. */
function boldTitle(title: string, name: string) {
  const at = title.indexOf(name);
  if (at < 0) return <b>{title}</b>;
  const end = at + name.length;
  return (
    <>
      <b>{title.slice(0, end)}</b>
      {title.slice(end)}
    </>
  );
}
