import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  type FileSide,
  compareFilesClose,
  compareFilesCopyTo,
  compareFilesEdit,
  compareFilesIgnoreSpaces,
  compareFilesLines,
  compareFilesNext,
  compareFilesPrev,
  compareFilesRedo,
  compareFilesReload,
  compareFilesSave,
  compareFilesTake,
  compareFilesUndo,
} from "../lib/ipc";
import { send } from "../lib/send";
import type { CompareFileSide, CompareFilesHalf, CompareFilesRow, CompareFilesVerdict, CompareFilesView } from "../lib/snapshot";
import { keepFocus, modalKey, tabWithin } from "./modalKeys";

/** How many rows a slice asks for; the next one comes when the text is scrolled near its end, or the difference is past it. */
const SLICE = 200;

/** Each kind of row's class, as the mockup's (`is-same`, `is-del`, `is-add`, `is-mod`). */
const KIND = { same: "is-same", left: "is-del", right: "is-add", changed: "is-mod" } as const;

/**
 * A side's text, its changed parts in `<mark>` (decision 236: `[start, end)` in UTF-16 units, as JavaScript counts).
 * @param half - The side of a row.
 * @returns Its pieces.
 */
export function marked(half: CompareFilesHalf): React.ReactNode[] {
  const pieces: React.ReactNode[] = [];
  let at = 0;
  for (const [start, end] of half.changed) {
    if (start < at || end <= start) continue;
    if (start > at) pieces.push(half.text.slice(at, start));
    pieces.push(<mark key={start}>{shownBlanks(half.text.slice(start, end))}</mark>);
    at = end;
  }
  if (at < half.text.length) pieces.push(half.text.slice(at));
  return pieces;
}

/**
 * A changed part's blanks made visible, as the mockup's « ·· » and « ⇥ »: each space or tab in a span that keeps the real
 * character, its sign drawn over it by the style. The text, read, typed in and saved, is unchanged.
 * @param text - A changed part.
 * @returns Its pieces.
 */
function shownBlanks(text: string): React.ReactNode[] {
  // (only a part made of blanks alone, as the mockup's: a space between changed words stays a space)
  if (!/^[ \t]+$/.test(text)) return [text];
  return text.split(/([ \t])/).map((piece, i) =>
    piece === " " || piece === "\t" ? (
      <span key={i} className="hold-cmpf-blank" data-blank={piece === " " ? "·" : "⇥"}>
        {piece}
      </span>
    ) : (
      piece
    ),
  );
}

/** One file's head: its path, then « ● modifié », its size, its date, how it is written, « lecture seule ». */
function Head({ side }: { side: CompareFileSide }) {
  const facts = [side.size, side.date, side.written, side.onServer ? "sur un serveur" : side.readOnly ? "lecture seule" : null]
    .filter(Boolean)
    .join(" · ");
  return (
    <div>
      <span className="hold-mono" title={side.path}>
        {side.path}
      </span>
      <small>
        {side.modified && (
          <>
            <b className="hold-cmpf-dot" title="Modifié, pas encore enregistré">
              ● modifié
            </b>
            {facts && " · "}
          </>
        )}
        {facts}
      </small>
    </div>
  );
}

/**
 * One side of a row: its number and its text, or the hatched gap where the other side has a line. A side that is not read
 * only is typed in (decision 239): `edit` names its cell, « row:side ».
 */
function Half({ half, edit }: { half: CompareFilesHalf | null; edit: string | null }) {
  if (half === null)
    return (
      <>
        <span className="hold-cmpf-n" />
        <span className="hold-cmpf-t is-gap" />
      </>
    );
  return (
    <>
      <span className="hold-cmpf-n">{half.number}</span>
      {edit === null ? (
        <span className="hold-cmpf-t">{marked(half)}</span>
      ) : (
        // (the browser changes the text typed in, not React: the row is drawn again, whole, at the next version)
        <span className="hold-cmpf-t" contentEditable="plaintext-only" suppressContentEditableWarning spellCheck={false} data-edit={edit}>
          {marked(half)}
        </span>
      )}
    </>
  );
}

/**
 * Where the caret is in `cell`, in UTF-16 units of its text.
 * @param cell - A side's cell.
 * @returns The offset; 0 when the selection is elsewhere.
 */
function caretIn(cell: HTMLElement): number {
  const sel = cell.ownerDocument.getSelection();
  if (!sel || sel.rangeCount === 0 || !cell.contains(sel.anchorNode)) return 0;
  const range = cell.ownerDocument.createRange();
  range.selectNodeContents(cell);
  range.setEnd(sel.anchorNode!, sel.anchorOffset);
  return range.toString().length;
}

/**
 * Puts the caret in `cell` at `at` (UTF-16 units of its text), or at its end.
 * @param cell - A side's cell.
 * @param at - The offset.
 */
function putCaret(cell: HTMLElement, at: number): void {
  cell.focus({ preventScroll: true });
  const doc = cell.ownerDocument;
  const walk = doc.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
  let left = at;
  const range = doc.createRange();
  range.selectNodeContents(cell);
  range.collapse(false);
  for (let node = walk.nextNode(); node; node = walk.nextNode()) {
    const length = node.textContent?.length ?? 0;
    if (left <= length) {
      range.setStart(node, left);
      range.collapse(true);
      break;
    }
    left -= length;
  }
  const sel = doc.getSelection();
  sel?.removeAllRanges();
  sel?.addRange(range);
}

/** How long the reading lasts before « Lecture des deux fichiers… » shows (design-ux, 13:03Z). */
const READING_SHOWN_AFTER = 300;

/** The pause after the last key before a side typed in is counted again (the mockup's 400 ms). */
const TYPING_PAUSE = 400;

/** Keys a side's cell never gives the WebView (it would reload, print, search…): F1 to F12, and Ctrl with another key than editing's. */
function webViewKey(event: React.KeyboardEvent): boolean {
  if (/^F\d+$/.test(event.key)) return true;
  return (
    event.ctrlKey &&
    !event.altKey &&
    !["a", "c", "v", "x", "arrowleft", "arrowright", "arrowup", "arrowdown", "home", "end", "backspace", "delete"].includes(event.key.toLowerCase())
  );
}

/**
 * The verdict alone (decisions 230, 232): « Différents » with why, the sizes, the dates and the first byte that differs;
 * « Identiques »; or a file that could not be read.
 */
function Verdict({ view, verdict }: { view: CompareFilesView; verdict: CompareFilesVerdict }) {
  if (verdict.why === null)
    return (
      <div className={verdict.title === null ? "hold-cmpf-ro" : "hold-cmpf-same"} role="status">
        {verdict.text}
      </div>
    );
  // (« Premier octet qui diffère : à la position 1 042 »: its label in the first column, the place under « Gauche »)
  const [label, at] = verdict.firstDifference?.split(" : ") ?? [];
  return (
    <div className="hold-cmpf-verdict" role="status">
      <div className="hold-cmpf-big">{verdict.title}</div>
      <p>{verdict.text}</p>
      <div className="hold-cmpf-facts">
        <span />
        <span className="is-head">Gauche</span>
        <span className="is-head">Droite</span>
        <span>Taille</span>
        <span>{view.left.size}</span>
        <span>{view.right.size}</span>
        <span>Modifié</span>
        <span>{view.left.date}</span>
        <span>{view.right.date}</span>
        {label && (
          <>
            <span>{label}</span>
            <span>{at}</span>
            <span />
          </>
        )}
      </div>
    </div>
  );
}

/**
 * The bar over the lines: the count of differences (in bold, what is ignored and where the cursor is after it), « ↑
 * Précédente », « ↓ Suivante », « Ignorer les espaces et fins de ligne ».
 */
function Bar({ view }: { view: CompareFilesView }) {
  // (« 4 différences, 2 d'espaces ignorées »: the count in bold, what is ignored after it, as the mockup)
  const [found, ...ignored] = (view.counter ?? "").split(", ");
  return (
    <div className="hold-cmpf-bar">
      <span className="hold-cmpf-count">
        <b>{found}</b>
        {ignored.length > 0 && <small>{ignored.join(", ")}</small>}
        {view.position && <small>{view.position}</small>}
      </span>
      <button
        type="button"
        className="hold-modal-button"
        title="Différence précédente (Alt ↑)"
        onClick={() => send("compare_files_prev", compareFilesPrev(view.id))}
      >
        ↑ Précédente
      </button>
      <button
        type="button"
        className="hold-modal-button"
        title="Différence suivante (Alt ↓)"
        onClick={() => send("compare_files_next", compareFilesNext(view.id))}
      >
        ↓ Suivante
      </button>
      <label className="hold-cmp-check">
        <input
          type="checkbox"
          checked={view.ignoreSpaces}
          onChange={(e) => send("compare_files_ignore_spaces", compareFilesIgnoreSpaces(view.id, e.target.checked))}
        />
        Ignorer les espaces et fins de ligne
      </label>
    </div>
  );
}

/** A question over the screen: closing with changes, a file changed on the disk, a drive without a recycle bin. */
type Ask =
  | { kind: "close"; sides: FileSide[] }
  | { kind: "disk"; side: FileSide; at: string; rest: FileSide[]; thenClose: boolean }
  | { kind: "noBin"; side: FileSide; rest: FileSide[]; thenClose: boolean };

/**
 * When a file changed on the disk, in a sentence: « à 10:42 » the same day, « le 25/12/2026 à 10:42 » another (design-ux).
 * @param at - Rust's time, « 10:42 » or « 25/12/2026 10:42 ».
 * @returns The words.
 */
function when(at: string): string {
  const [day, time] = at.split(" ");
  return time === undefined ? `à ${at}` : `le ${day} à ${time}`;
}

/** « à gauche », « à droite ». */
const SIDE = { left: "à gauche", right: "à droite" } as const;

/**
 * The question (scene 40, `fdAskHtml`; decision 242 for the drive without a recycle bin): « Annuler » on the left, then the
 * choices. Closing asks « Enregistrer » in front; the file changed on the disk and the drive without a recycle bin put no
 * button in front, as both choices lose something.
 */
function Question({
  ask,
  view,
  onCancel,
  onDrop,
  onSave,
  onReload,
}: {
  ask: Ask;
  view: CompareFilesView;
  onCancel: () => void;
  onDrop: () => void;
  onSave: (sides: FileSide[], thenClose: boolean, force: boolean) => void;
  onReload: (side: FileSide, rest: FileSide[]) => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => button.current?.focus(), [ask]);
  let title: string;
  let text: string;
  if (ask.kind === "close") {
    const [one, two] = ask.sides.map((side) => view[side]);
    title = "Enregistrer les changements ?";
    text =
      two === undefined
        ? `« ${one!.name} », ${SIDE[ask.sides[0]!]}, a des changements qui ne sont pas enregistrés.`
        : one!.name === two.name
          ? `« ${one!.name} » a des changements qui ne sont pas enregistrés, à gauche et à droite.`
          : `« ${one!.name} », à gauche, et « ${two.name} », à droite, ont des changements qui ne sont pas enregistrés.`;
  } else if (ask.kind === "disk") {
    const side = SIDE[ask.side];
    title = `« ${view[ask.side].name} » a changé sur le disque`;
    text = `${side[0]!.toUpperCase()}${side.slice(1)}, le fichier a été modifié ${when(ask.at)} par un autre programme, après l’ouverture de cet écran. L’enregistrer remplacerait ce changement ; l’ancienne version irait à la corbeille.`;
  } else {
    title = `Enregistrer « ${view[ask.side].name} » ?`;
    text = `Ce lecteur n’a pas de corbeille : l’ancienne version de « ${view[ask.side].name} », ${SIDE[ask.side]}, sera remplacée pour de bon.`;
  }
  return (
    <div className="hold-modal-backdrop">
      <div
        className="hold-modal hold-cmpf-ask"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="hold-cmpf-ask-title"
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          event.stopPropagation();
          onCancel();
        }}
      >
        <div className="hold-modal-title" id="hold-cmpf-ask-title">
          {title}
        </div>
        <p>{text}</p>
        <div className="hold-modal-buttons">
          <button ref={button} type="button" className="hold-modal-button is-left" onClick={onCancel}>
            Annuler
          </button>
          {ask.kind === "close" ? (
            <>
              <button type="button" className="hold-modal-button" onClick={onDrop}>
                Ne pas enregistrer
              </button>
              <button type="button" className="hold-modal-button is-primary" onClick={() => onSave(ask.sides, true, false)}>
                Enregistrer
              </button>
            </>
          ) : (
            <>
              {ask.kind === "disk" && (
                <button type="button" className="hold-modal-button" onClick={() => onReload(ask.side, ask.rest)}>
                  Recharger le fichier
                </button>
              )}
              <button type="button" className="hold-modal-button" onClick={() => onSave([ask.side, ...ask.rest], ask.thenClose, true)}>
                Enregistrer quand même
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * « Comparer deux fichiers » (lot 8, PR 35; mockup `docs/mockups/lot-8`, scenes 33 to 41, `fdHtml`): the two files' heads,
 * then the two texts side by side, each difference coloured and its changed parts marked, with the bar to go from one
 * difference to the next; or the verdict alone. Every word and number comes from Rust, in the snapshot's `compareFiles` and
 * by slices of rows (`compareFilesLines`). Alt ↓ and Alt ↑ go to the next and the previous difference; Échap closes.
 * @param props - `view`, the snapshot's `compareFiles`.
 * @returns The window over the panes.
 */
export function CompareFilesDialog({ view }: { view: CompareFilesView }) {
  const [rows, setRows] = useState<{ version: number; total: number; rows: CompareFilesRow[] }>({ version: -1, total: 0, rows: [] });
  const box = useRef<HTMLDivElement>(null);
  const text = useRef<HTMLDivElement>(null);
  const asking = useRef(false);
  // (the snapshot's last view, for what answers later than its render)
  const latest = useRef(view);
  latest.current = view;
  const lines = view.state === "lines";
  // (« Lecture des deux fichiers… » after 300 ms only, as a slow folder's in the panes: no flash on a quick opening)
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (view.state !== "reading") return setSlow(false);
    const wait = setTimeout(() => setSlow(true), READING_SHOWN_AFTER);
    return () => clearTimeout(wait);
  }, [view.state]);

  /**
   * Rows from `start`, at least up to `upTo`, of the snapshot's version; an older slice is asked again by the next version.
   * The rows of a new version wait while something typed is not sent yet: they were counted from an older text, and the
   * text on screen is the one the next sending gives Rust, which makes a newer version (review-qa, M2).
   */
  const fetch = (start: number, upTo = 0) => {
    asking.current = true;
    void compareFilesLines(view.id, start, Math.max(SLICE, upTo + 1 - start))
      .then((slice) => {
        if (slice === null || slice.version < latest.current.version) return;
        const had = shown.current;
        // (an answer older than the rows on screen never replaces them; a later slice of another version is left too)
        if (slice.version < had.version || (start > 0 && slice.version !== had.version)) return;
        const redrawn = slice.version !== had.version;
        if (redrawn && typing.current.size > 0) return;
        // (where the caret is, as an offset in its whole side, before the rows are drawn again)
        if (redrawn) caret.current = caretWhole();
        const next = { version: slice.version, total: slice.total, rows: start === 0 ? slice.rows : [...had.rows.slice(0, start), ...slice.rows] };
        shown.current = next;
        setRows(next);
      })
      .catch(() => {})
      .finally(() => (asking.current = false));
  };
  const target = view.current === null ? null : (view.starts[view.current] ?? null);
  useEffect(() => {
    // (each new version: from the first row again, as far as the current difference; all of them once typed in, as the
    // next sending is the whole side)
    if (lines) fetch(0, Math.max(target ?? 0, typedIn.current ? shown.current.total + SLICE : 0));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view.id, view.version, lines]);
  const fresh = rows.version === view.version;
  useEffect(() => {
    // (the current difference past the rows read: the rows up to it)
    if (fresh && target !== null && target >= rows.rows.length && rows.rows.length < rows.total && !asking.current) fetch(rows.rows.length, target);
    text.current?.querySelector(".hold-cmpf-row.is-current")?.scrollIntoView?.({ block: "nearest" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fresh, target, rows.rows.length]);
  useEffect(() => {
    // (the keyboard is the window's from the opening)
    (text.current ?? box.current?.querySelector<HTMLElement>("button"))?.focus();
  }, [lines]);

  // (the side « Enregistrer » and Ctrl S save: the last one changed here; the other one when only it is « modifié »; with
  // nothing changed, never a side read only)
  const [lastSide, setLastSide] = useState<FileSide>("right");
  const other: FileSide = lastSide === "left" ? "right" : "left";
  const saveSide: FileSide = view[lastSide].modified
    ? lastSide
    : view[other].modified || (view[lastSide].readOnly && !view[other].readOnly)
      ? other
      : lastSide;
  const dirty = view.left.modified || view.right.modified;
  // (a question over the screen: before closing with changes (scene 40), the file changed on the disk, the drive without a
  // recycle bin (decision 242); `rest`, the sides still to save after this one, and whether the screen closes then)
  const [ask, setAsk] = useState<Ask | null>(null);
  // (why Rust did not write a side: the screen stays, with its changes)
  const [refusal, setRefusal] = useState<string | null>(null);
  const saving = useRef(false);

  // (typing: the sides typed in and not sent yet; the text on screen is the one sent. Where the caret was, in its whole side,
  // to put it back once the next version is drawn)
  const typing = useRef(new Set<FileSide>());
  const typedIn = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const caret = useRef<{ side: FileSide; at: number } | null>(null);
  const shown = useRef(rows);
  const reading = useRef<Promise<void> | null>(null);
  const flushing = useRef<Promise<boolean>>(Promise.resolve(false));
  // (each side's text last sent)
  const sent = useRef<Partial<Record<FileSide, string>>>({});
  useEffect(() => () => clearTimeout(timer.current), []);
  /** The cells of a side on screen, in order. */
  const cells = (side: FileSide) => [...(text.current?.querySelectorAll<HTMLElement>(`[data-edit$=":${side}"]`) ?? [])];
  /** Where the caret is: its side, and its offset in the whole side (each line and its `\n`); `null` outside a cell. */
  const caretWhole = (): { side: FileSide; at: number } | null => {
    const active = text.current?.ownerDocument.activeElement;
    const side = active instanceof HTMLElement ? active.dataset.edit?.split(":")[1] : undefined;
    if (side !== "left" && side !== "right") return null;
    let at = 0;
    for (const cell of cells(side)) {
      if (cell === active) return { side, at: at + caretIn(cell) };
      at += (cell.textContent ?? "").length + 1;
    }
    return null;
  };
  /** The rows not read yet, of the version on screen, before the side is sent whole. */
  const readAll = (): Promise<void> => {
    const all = shown.current;
    if (all.rows.length >= all.total) return Promise.resolve();
    reading.current ??= compareFilesLines(view.id, all.rows.length, all.total - all.rows.length)
      .then((rest) => {
        const had = shown.current;
        if (rest === null || rest.version !== had.version || rest.start !== had.rows.length) return;
        shown.current = { ...had, rows: [...had.rows, ...rest.rows] };
        setRows(shown.current);
      })
      .catch(() => {})
      .finally(() => (reading.current = null));
    return reading.current;
  };
  /**
   * Sends what was typed: each side typed in, whole, as on screen, its lines joined by `\n` (dev-rust, 12:30Z), all its rows
   * read first. Rust counts again, and the next version comes with its rows.
   * @returns Whether something was sent.
   */
  const flush = (): Promise<boolean> => {
    flushing.current = sendTyped();
    return flushing.current;
  };
  const sendTyped = async (): Promise<boolean> => {
    clearTimeout(timer.current);
    if (typing.current.size === 0) return false;
    await readAll();
    await new Promise<void>((drawn) => setTimeout(drawn));
    const all = shown.current;
    if (all.rows.length < all.total) {
      // (the rest could not be read for this version: try again after the pause, the text on screen kept)
      timer.current = setTimeout(() => void flush(), TYPING_PAUSE);
      return false;
    }
    const sides = [...typing.current];
    typing.current.clear();
    let unchanged = true;
    for (const side of sides) {
      const byCell = new Map(cells(side).map((cell) => [cell.dataset.edit, cell.textContent ?? ""]));
      const whole = all.rows.flatMap((row, i) => (row[side] ? [byCell.get(`${i}:${side}`) ?? row[side].text] : [])).join("\n");
      unchanged &&= sent.current[side] === whole;
      sent.current[side] = whole;
      send("compare_files_edit", compareFilesEdit(view.id, side, whole));
    }
    // (the text sent before, again: Rust makes no newer version, so the recount's rows left while typing are asked again
    // (review-qa, m1); another text brings its own version)
    if (unchanged && shown.current.version < latest.current.version) fetch(0, shown.current.total + SLICE);
    return true;
  };
  const onInput = (event: React.FormEvent<HTMLDivElement>) => {
    const side = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>("[data-edit]")?.dataset.edit?.split(":")[1] : undefined;
    if (side !== "left" && side !== "right") return;
    typing.current.add(side);
    typedIn.current = true;
    void readAll();
    setLastSide(side);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush(), TYPING_PAUSE);
  };
  const onFocus = (event: React.FocusEvent<HTMLDivElement>) => {
    // (Ctrl S saves the side where the cursor is)
    const side = event.target instanceof HTMLElement ? event.target.dataset.edit?.split(":")[1] : undefined;
    if (side === "left" || side === "right") setLastSide(side);
  };
  useLayoutEffect(() => {
    // (the rows of a new version are drawn again: the caret goes back to its place in its whole side)
    const at = caret.current;
    caret.current = null;
    if (!at) return;
    let left = at.at;
    for (const cell of cells(at.side)) {
      const length = (cell.textContent ?? "").length;
      if (left <= length) return putCaret(cell, left);
      left -= length + 1;
    }
  }, [rows.version]);

  const close = () => {
    clearTimeout(timer.current);
    typing.current.clear();
    send("compare_files_close", compareFilesClose(view.id));
  };
  /** The sides with changes not saved: « modifié », or typed in and not sent yet. */
  const unsaved = (): FileSide[] => (["left", "right"] as const).filter((side) => view[side].modified || typing.current.has(side));
  /** Échap or « Fermer »: with changes not saved, the question first (scene 40), naming each side changed (review-qa, M1). */
  const leave = () => {
    const sides = unsaved();
    if (sides.length === 0) return close();
    void flush();
    setAsk({ kind: "close", sides });
  };
  /** What was typed sent first, then `then`; at once when nothing was. */
  const after = (then: () => void) => (typing.current.size === 0 ? then() : void flush().then(then));
  const take = (diff: number, toward: FileSide) => {
    if (view[toward].readOnly) return;
    setLastSide(toward);
    after(() => send("compare_files_take", compareFilesTake(view.id, diff, toward)));
  };
  /**
   * Saves `sides` one after the other, each answer awaited (review-qa, M3; contract of the PR 34b): on `saved` the next one,
   * and the screen closes after the last when `thenClose`; a file changed on the disk or a drive without a recycle bin asks
   * first; a refusal is said, and the screen stays with its changes.
   * @param sides - The sides to save.
   * @param thenClose - Whether the screen closes once all are saved.
   * @param force - « Enregistrer quand même », for the first side.
   */
  const saveSides = async (sides: FileSide[], thenClose: boolean, force = false) => {
    if (saving.current) return;
    saving.current = true;
    setAsk(null);
    setRefusal(null);
    try {
      // (a sending under way first: the save never goes before the last edit)
      await flushing.current;
      for (const [n, side] of sides.entries()) {
        const saved = await compareFilesSave(view.id, side, force && n === 0);
        if (saved.kind === "saved") continue;
        const rest = sides.slice(n + 1);
        if (saved.kind === "refused") setRefusal(saved.reason);
        else if (saved.kind === "changedOnDisk") setAsk({ kind: "disk", side, at: saved.at, rest, thenClose });
        else setAsk({ kind: "noBin", side, rest, thenClose });
        return;
      }
      if (thenClose) close();
    } catch (error: unknown) {
      console.error("compare_files_save failed", error);
    } finally {
      saving.current = false;
    }
  };
  /** « Enregistrer » and Ctrl S: the side just typed in, or the one « Enregistrer » names; nothing when nothing changed. */
  const save = () => {
    const typed = typing.current.has(lastSide);
    const side = typed ? lastSide : saveSide;
    if (!typed && !view[side].modified) return;
    after(() => void saveSides([side], false));
  };
  /** « Recharger le fichier »: the file read again, its changes here lost; the sides after it are still saved, the screen stays. */
  const reload = (side: FileSide, rest: FileSide[]) => {
    setAsk(null);
    send("compare_files_reload", compareFilesReload(view.id, side));
    if (rest.length > 0) void saveSides(rest, false);
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (ask) return;
    const inCell = event.target instanceof HTMLElement && event.target.dataset.edit !== undefined;
    const plain = !event.shiftKey && !event.metaKey;
    if (event.altKey && !event.ctrlKey && plain && lines) {
      const move = { ArrowDown: compareFilesNext, ArrowUp: compareFilesPrev }[event.key];
      const toward = ({ ArrowRight: "right", ArrowLeft: "left" } as const)[event.key];
      if (move) {
        event.preventDefault();
        send(event.key === "ArrowDown" ? "compare_files_next" : "compare_files_prev", move(view.id));
        return;
      }
      if (toward) {
        event.preventDefault();
        if (view.current !== null) take(view.current, toward);
        return;
      }
    }
    if (event.ctrlKey && !event.altKey && plain && lines) {
      const key = event.key.toLowerCase();
      if (key === "z" || key === "y" || key === "s") {
        event.preventDefault();
        // (Ctrl Z and Ctrl Y are the screen's, after what was typed: never the WebView's own undo)
        if (key === "z") after(() => send("compare_files_undo", compareFilesUndo(view.id)));
        else if (key === "y") after(() => send("compare_files_redo", compareFilesRedo(view.id)));
        else save();
        return;
      }
    }
    if (box.current && tabWithin(box.current, event)) return;
    if (inCell && event.key !== "Escape") {
      // (in a side: Entrée breaks the line, the other keys type; the WebView's own keys do nothing)
      if (webViewKey(event)) event.preventDefault();
      return;
    }
    modalKey(event, leave);
  };
  const onScroll = (event: React.UIEvent<HTMLDivElement>) => {
    const el = event.currentTarget;
    if (!asking.current && fresh && rows.rows.length < rows.total && el.scrollTop + el.clientHeight > el.scrollHeight - 120) fetch(rows.rows.length);
  };

  const identical = view.verdict?.title === "Identiques";
  // (« Copier vers… » only from « Comparer les dossiers » (decision 229), on two files that differ)
  const copy = view.fromCompare && (lines || (view.state === "verdict" && view.verdict?.why != null));
  const copyNote = copy ? " « Copier vers… » copie le fichier entier à la synchronisation." : "";
  const servers = Number(view.left.onServer) + Number(view.right.onServer);
  const edit =
    servers === 2
      ? "Pour envoyer un fichier sur un serveur : F5 depuis les volets."
      : servers === 1
        ? "La flèche du milieu reprend un bloc dans le fichier du disque, qui se modifie aussi au clavier. Ctrl S l’enregistre ; l’ancienne version va à la corbeille. Pour envoyer un fichier sur un serveur : F5 depuis les volets."
        : `Les flèches du milieu reprennent un bloc de l’autre côté ; chaque côté se modifie aussi au clavier. Ctrl S enregistre le côté où est le curseur ; l’ancienne version va à la corbeille. Ctrl Z annule dans l’écran.${copyNote}`;
  const note =
    view.state === "verdict" && view.verdict?.why
      ? `Rien à modifier : ce fichier se compare, il ne s’ouvre pas en texte.${copyNote}`
      : identical
        ? "Rien à copier."
        : lines
          ? edit
          : null;
  // (Windows' « lecture seule »; a file on a server has its own note, Rust's)
  const readOnly =
    view.left.readOnly && !view.left.onServer
      ? ["à gauche", view.left.name]
      : view.right.readOnly && !view.right.onServer
        ? ["à droite", view.right.name]
        : null;
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div ref={box} role="dialog" aria-modal="true" aria-labelledby="hold-cmpf-title" className="hold-modal hold-cmpf" onKeyDown={onKeyDown}>
        <div className="hold-modal-title" id="hold-cmpf-title">
          {view.title}
        </div>
        <div className="hold-cmpf-heads">
          <Head side={view.left} />
          <Head side={view.right} />
        </div>
        {view.download && (
          <div className="hold-cmpf-download" role="status">
            <div className="hold-cmpf-big">{view.download.text}</div>
            <p>{view.download.amount}</p>
            <progress
              aria-label={view.download.text}
              max={view.download.total || undefined}
              value={view.download.total ? view.download.done : undefined}
            />
          </div>
        )}
        {view.state === "reading" && !view.download && slow && (
          <div className="hold-cmpf-ro" role="status">
            Lecture des deux fichiers…
          </div>
        )}
        {view.state === "verdict" && view.verdict && <Verdict view={view} verdict={view.verdict} />}
        {lines && (
          <>
            <Bar view={view} />
            {view.serverNote && (
              <div className="hold-cmpf-ro" role="note">
                {view.serverNote}
              </div>
            )}
            {readOnly && (
              <div className="hold-cmpf-ro" role="note">
                {`« ${readOnly[1]} », ${readOnly[0]}, est en lecture seule (attribut de Windows) : il se compare, il ne se modifie pas. Les flèches vers lui sont retirées.`}
              </div>
            )}
            <div
              ref={text}
              className="hold-cmpf-text"
              role="table"
              aria-label="Les deux fichiers, ligne à ligne"
              tabIndex={0}
              onScroll={onScroll}
              onInput={onInput}
              onFocus={onFocus}
            >
              {/* (the rows of an older version stay until the next ones come: the text typed in, its caret and the focus with them) */}
              {rows.rows.map((row, i) => (
                <div
                  // (a new version draws every row again: the text the browser changed is never React's to patch)
                  key={`${rows.version}:${i}`}
                  className={`hold-cmpf-row ${KIND[row.kind]}${row.diff !== null && row.diff === view.current ? " is-current" : ""}`}
                  role="row"
                >
                  <Half half={row.left} edit={view.left.readOnly ? null : `${i}:left`} />
                  <span className="hold-cmpf-g">
                    {/* (the arrows on a difference's first row: → gives the left block to the right, ← the right one to the left; none toward a side read only) */}
                    {fresh && row.diff !== null && view.starts[row.diff] === i && (
                      <>
                        {!view.right.readOnly && (
                          <button
                            type="button"
                            className="hold-cmpf-take"
                            title="Reprendre à droite (Alt →)"
                            onClick={() => take(row.diff!, "right")}
                          >
                            →
                          </button>
                        )}
                        {!view.left.readOnly && (
                          <button type="button" className="hold-cmpf-take" title="Reprendre à gauche (Alt ←)" onClick={() => take(row.diff!, "left")}>
                            ←
                          </button>
                        )}
                      </>
                    )}
                  </span>
                  <Half half={row.right} edit={view.right.readOnly ? null : `${i}:right`} />
                </div>
              ))}
            </div>
            <div className="hold-cmpf-legend">
              <span>
                <i className="is-del" />
                Seulement à gauche
              </span>
              <span>
                <i className="is-add" />
                Seulement à droite
              </span>
              <span>
                <i className="is-mod" />
                Modifiée, le détail surligné
              </span>
              <span>→ ← reprennent le bloc de l’autre côté</span>
            </div>
          </>
        )}
        {refusal && (
          <div className="hold-cmpf-ro" role="alert">
            {`Enregistrement impossible : ${refusal}`}
          </div>
        )}
        {note && <div className="hold-modal-note">{note}</div>}
        <div className="hold-modal-buttons">
          <button type="button" className={copy || lines || view.download ? "hold-modal-button" : "hold-modal-button is-push"} onClick={leave}>
            {view.download ? "Annuler" : "Fermer"}
          </button>
          {copy && (
            <>
              {(["left", "right"] as const).map((side, i) => (
                <button
                  key={side}
                  type="button"
                  className={i === 0 ? "hold-modal-button is-push" : "hold-modal-button"}
                  aria-disabled={dirty || undefined}
                  title={dirty ? "Enregistrez ou annulez d’abord vos changements" : undefined}
                  onClick={() => !dirty && send("compare_files_copy_to", compareFilesCopyTo(view.id, side))}
                >
                  {side === "left" ? "Copier vers la gauche" : "Copier vers la droite"}
                </button>
              ))}
            </>
          )}
          {lines && servers < 2 && (
            <button
              type="button"
              className={copy ? "hold-modal-button is-primary" : "hold-modal-button is-primary is-push"}
              aria-disabled={!view[saveSide].modified || undefined}
              title="Ctrl S"
              onClick={save}
            >
              {saveSide === "left" ? "Enregistrer à gauche" : "Enregistrer à droite"}
            </button>
          )}
        </div>
      </div>
      {ask && (
        <Question
          ask={ask}
          view={view}
          onCancel={() => setAsk(null)}
          onDrop={close}
          onSave={(sides, thenClose, force) => void saveSides(sides, thenClose, force)}
          onReload={reload}
        />
      )}
    </div>
  );
}
