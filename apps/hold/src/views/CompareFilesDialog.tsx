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
  const facts = [side.size, side.date, side.written, side.readOnly ? "lecture seule" : null].filter(Boolean).join(" · ");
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
  const lines = view.state === "lines";
  // (« Lecture des deux fichiers… » after 300 ms only, as a slow folder's in the panes: no flash on a quick opening)
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (view.state !== "reading") return setSlow(false);
    const wait = setTimeout(() => setSlow(true), READING_SHOWN_AFTER);
    return () => clearTimeout(wait);
  }, [view.state]);

  /** Rows from `start`, at least up to `upTo`, of the snapshot's version; an older slice is asked again by the next version. */
  const fetch = (start: number, upTo = 0) => {
    asking.current = true;
    void compareFilesLines(view.id, start, Math.max(SLICE, upTo + 1 - start))
      .then((slice) => {
        if (slice === null || slice.version < view.version) return;
        // (an answer older than the rows on screen never replaces them; a later slice of another version is left too)
        setRows((had) =>
          slice.version < had.version || (start > 0 && slice.version !== had.version)
            ? had
            : { version: slice.version, total: slice.total, rows: start === 0 ? slice.rows : [...had.rows.slice(0, start), ...slice.rows] },
        );
      })
      .catch(() => {})
      .finally(() => (asking.current = false));
  };
  const target = view.current === null ? null : (view.starts[view.current] ?? null);
  useEffect(() => {
    // (each new version: from the first row again, as far as the current difference)
    if (lines) fetch(0, target ?? 0);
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
  const [question, setQuestion] = useState(false);

  // (typing: each cell's text typed in, by « row:side », until it is sent; where the caret was, to put it back at the next
  // version)
  const typed = useRef(new Map<string, string>());
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const caret = useRef<{ cell: string; at: number } | null>(null);
  const shown = useRef(rows);
  shown.current = rows;
  useEffect(() => () => clearTimeout(timer.current), []);
  /**
   * Sends what was typed: each side typed in, whole, its lines joined by `\n` (dev-rust, 12:30Z), the rows not read yet asked
   * first. Rust counts again, and the next version comes with its rows.
   * @returns Whether something was sent.
   */
  const flush = async (): Promise<boolean> => {
    clearTimeout(timer.current);
    if (typed.current.size === 0) return false;
    const edits = new Map(typed.current);
    typed.current.clear();
    let all = shown.current;
    if (all.rows.length < all.total) {
      const rest = await compareFilesLines(view.id, all.rows.length, all.total - all.rows.length).catch(() => null);
      if (rest === null || rest.version !== all.version) return false;
      all = { ...all, rows: [...all.rows, ...rest.rows] };
    }
    for (const side of new Set([...edits.keys()].map((key) => key.split(":")[1] as FileSide))) {
      const whole = all.rows.flatMap((row, i) => edits.get(`${i}:${side}`) ?? (row[side] ? [row[side].text] : [])).join("\n");
      send("compare_files_edit", compareFilesEdit(view.id, side, whole));
    }
    return true;
  };
  const onInput = (event: React.FormEvent<HTMLDivElement>) => {
    const cell = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>("[data-edit]") : null;
    if (!cell?.dataset.edit) return;
    typed.current.set(cell.dataset.edit, cell.textContent ?? "");
    caret.current = { cell: cell.dataset.edit, at: caretIn(cell) };
    setLastSide(cell.dataset.edit.split(":")[1] as FileSide);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush(), TYPING_PAUSE);
  };
  const onFocus = (event: React.FocusEvent<HTMLDivElement>) => {
    // (Ctrl S saves the side where the cursor is)
    const side = event.target instanceof HTMLElement ? event.target.dataset.edit?.split(":")[1] : undefined;
    if (side === "left" || side === "right") setLastSide(side);
  };
  useLayoutEffect(() => {
    // (the rows of a new version are drawn again: what was typed since is put back, then the caret)
    const box = text.current;
    if (!box) return;
    for (const [key, typedText] of typed.current) {
      const cell = box.querySelector<HTMLElement>(`[data-edit="${key}"]`);
      if (cell) cell.textContent = typedText;
    }
    const cell = caret.current && box.querySelector<HTMLElement>(`[data-edit="${caret.current.cell}"]`);
    if (cell && caret.current) putCaret(cell, caret.current.at);
  }, [rows.version]);

  const close = () => {
    clearTimeout(timer.current);
    typed.current.clear();
    send("compare_files_close", compareFilesClose(view.id));
  };
  /** Échap or « Fermer »: with changes not saved, the question first (scene 40). */
  const leave = () => {
    if (typed.current.size > 0) {
      void flush();
      setQuestion(true);
    } else if (dirty) setQuestion(true);
    else close();
  };
  /** What was typed sent first, then `then`; at once when nothing was. */
  const after = (then: () => void) => (typed.current.size === 0 ? then() : void flush().then(then));
  const take = (diff: number, toward: FileSide) => {
    if (view[toward].readOnly) return;
    setLastSide(toward);
    after(() => send("compare_files_take", compareFilesTake(view.id, diff, toward)));
  };
  /** « Enregistrer » and Ctrl S: the side just typed in, or the one « Enregistrer » names; nothing when nothing changed. */
  const save = () => {
    const typing = typed.current.size > 0 && caret.current !== null;
    const side = typing ? (caret.current!.cell.split(":")[1] as FileSide) : saveSide;
    if (!typing && !view[side].modified) return;
    after(() => send("compare_files_save", compareFilesSave(view.id, side)));
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (question) return;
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
  const note =
    view.state === "verdict" && view.verdict?.why
      ? `Rien à modifier : ce fichier se compare, il ne s’ouvre pas en texte.${copyNote}`
      : identical
        ? "Rien à copier."
        : lines
          ? `Les flèches du milieu reprennent un bloc de l’autre côté ; chaque côté se modifie aussi au clavier. Ctrl S enregistre le côté où est le curseur ; l’ancienne version va à la corbeille. Ctrl Z annule dans l’écran.${copyNote}`
          : null;
  const readOnly = view.left.readOnly ? ["à gauche", view.left.name] : view.right.readOnly ? ["à droite", view.right.name] : null;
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
        {view.state === "reading" && slow && (
          <div className="hold-cmpf-ro" role="status">
            Lecture des deux fichiers…
          </div>
        )}
        {view.state === "verdict" && view.verdict && <Verdict view={view} verdict={view.verdict} />}
        {lines && (
          <>
            <Bar view={view} />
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
              {(fresh ? rows.rows : []).map((row, i) => (
                <div
                  // (a new version draws every row again: the text the browser changed is never React's to patch)
                  key={`${rows.version}:${i}`}
                  className={`hold-cmpf-row ${KIND[row.kind]}${row.diff !== null && row.diff === view.current ? " is-current" : ""}`}
                  role="row"
                >
                  <Half half={row.left} edit={view.left.readOnly ? null : `${i}:left`} />
                  <span className="hold-cmpf-g">
                    {/* (the arrows on a difference's first row: → gives the left block to the right, ← the right one to the left; none toward a side read only) */}
                    {row.diff !== null && view.starts[row.diff] === i && (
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
        {note && <div className="hold-modal-note">{note}</div>}
        <div className="hold-modal-buttons">
          <button type="button" className={copy || lines ? "hold-modal-button" : "hold-modal-button is-push"} onClick={leave}>
            Fermer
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
          {lines && (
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
      {question && (
        <div className="hold-modal-backdrop">
          <div className="hold-modal hold-cmpf-ask" role="alertdialog" aria-modal="true" aria-labelledby="hold-cmpf-ask-title">
            <div className="hold-modal-title" id="hold-cmpf-ask-title">
              Enregistrer les changements ?
            </div>
            <p>{`« ${view[saveSide].name} », ${saveSide === "left" ? "à gauche" : "à droite"}, a des changements qui ne sont pas enregistrés.`}</p>
            <div className="hold-modal-buttons">
              <button type="button" className="hold-modal-button is-left" onClick={() => setQuestion(false)}>
                Annuler
              </button>
              <button type="button" className="hold-modal-button" onClick={close}>
                Ne pas enregistrer
              </button>
              <button
                type="button"
                className="hold-modal-button is-primary"
                onClick={() => {
                  save();
                  close();
                }}
              >
                Enregistrer
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
