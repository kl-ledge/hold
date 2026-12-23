import { useRef, type WheelEvent } from "react";
import { iconUrl } from "../lib/icons";
import { middle } from "../lib/middle";
import type { IndexNotice, SearchRow, SearchView } from "../lib/snapshot";
import { RowIcon } from "./RowIcon";

/** A row of the list, in pixels: what the wheel scrolls for one step. */
export const ROW_PX = 36;
/** The rows shown, what a page of the wheel is worth. */
const ROWS_SHOWN = 12;

/**
 * Makes the wheel's pixels rows: a precision touchpad sends many small events for one gesture,
 * a mouse one of about 100 px a notch. A turn the other way drops what was left.
 * @param rest - The pixels left over from the events before, signed.
 * @param event - The wheel's event: `deltaY` in pixels, lines or pages (`deltaMode` 0, 1, 2).
 * @returns `rows`, the steps to take (signed), and `rest`, the pixels left over.
 */
export function wheelSteps(rest: number, event: { deltaY: number; deltaMode: number }): { rows: number; rest: number } {
  const unit = event.deltaMode === 1 ? ROW_PX : event.deltaMode === 2 ? ROW_PX * ROWS_SHOWN : 1;
  const px = event.deltaY * unit;
  const total = Math.sign(px) === -Math.sign(rest) ? px : rest + px;
  const rows = Math.trunc(total / ROW_PX);
  return { rows, rest: total - rows * ROW_PX };
}

/**
 * `name` in its plain and coral parts.
 * @param name - The row's name.
 * @param highlight - Its coral parts, `[start, end)` in UTF-16 units, in order.
 * @returns The parts, each with whether it is coral.
 */
export function nameParts(name: string, highlight: readonly (readonly [number, number])[]): { text: string; hit: boolean }[] {
  const parts: { text: string; hit: boolean }[] = [];
  let at = 0;
  for (const [start, end] of highlight) {
    const from = Math.max(at, Math.min(start, name.length));
    const to = Math.max(from, Math.min(end, name.length));
    if (from > at) parts.push({ text: name.slice(at, from), hit: false });
    if (to > from) parts.push({ text: name.slice(from, to), hit: true });
    at = to;
  }
  if (at < name.length) parts.push({ text: name.slice(at), hit: false });
  return parts;
}

/**
 * How many characters of the folder a row has room for, the name taking the rest: the mockup's
 * reckoning (`hitRows()`), about 7.2 px a character of the name, 6.8 of Geist Mono 11 px, in the
 * 360 px both share.
 * @param name - The row's name.
 * @returns The most characters of its folder.
 */
const folderRoom = (name: string) => Math.max(12, Math.floor((360 - [...name].length * 7.2) / 6.8));

/**
 * « Chercher aussi dans le contenu (Alt Maj F7) » as the mockup shows it: the words, then the keys
 * in Geist Mono.
 * @param line - Rust's line.
 * @returns Its words and its keys (empty when it names none).
 */
export function contentTooParts(line: string): [string, string] {
  const keys = /^(.*?)\s*\(([^()]+)\)$/.exec(line);
  return keys ? [keys[1]!, keys[2]!] : [line, ""];
}

/** The clock of a past search. */
function Clock() {
  return (
    <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" className="hold-search-clock">
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </svg>
  );
}

/**
 * A result: its icon, its name with the parts found in coral and bold, its folder in Geist Mono,
 * cut by the middle (whole in the tooltip), then the size or « Dossier » and the date, in
 * columns of a fixed width: their late arrival moves nothing.
 */
function ResultRow({ row, chosen, onPick }: { row: SearchRow; chosen: boolean; onPick: () => void }) {
  const scale = window.devicePixelRatio || 1;
  return (
    <div role="option" aria-selected={chosen} className={`hold-search-row${chosen ? " is-chosen" : ""}`} onClick={onPick}>
      <RowIcon kind={row.isDir ? "dir" : "file"} size={16} scale={scale} src={iconUrl(row.icon, scale)} />
      <span className="hold-search-what">
        <span className="hold-search-name">
          {nameParts(row.name, row.highlight).map((part, n) =>
            part.hit ? (
              <span key={n} className="hold-search-hit">
                {part.text}
              </span>
            ) : (
              part.text
            ),
          )}
        </span>
        <span className="hold-search-folder" title={row.folder}>
          {middle(row.folder, folderRoom(row.name))}
        </span>
      </span>
      <span className="hold-search-size">{row.size ?? ""}</span>
      <span className="hold-search-date">{row.modified ?? ""}</span>
    </div>
  );
}

/**
 * The list under « Rechercher partout » (spec of lot 5, part 1; mockup
 * `docs/mockups/lot-5/Recherche.dc.html`): 640 px, on `--card` with the menus' shadow. On top,
 * the count and where the index stands (with its button: « Indexer E: », « Réessayer »), the
 * thin coral bar of a first walk, the gray line of the folders not indexed; then the 12 results
 * shown, or the past searches while the field is empty, or the line that says no name was
 * found; under them, the keys. Every text is Rust's. The list never takes the keyboard: a press
 * on it leaves it in the field.
 * @param props - `view`, the search; `onPick`, a click on a row (its index among all the
 * results, or the past searches); `onStep`, the wheel; `onNotice`, the index line's button;
 * `onContent`, a click on « Chercher aussi dans le contenu ».
 * @returns The list.
 */
export function SearchResults({
  view,
  onPick,
  onStep,
  onNotice,
  onContent,
}: {
  view: SearchView;
  onPick: (index: number) => void;
  onStep: (delta: number) => void;
  onNotice: (notice: IndexNotice) => void;
  onContent?: () => void;
}) {
  const past = view.text.trim() === "";
  // the wheel's pixels not yet made into a row
  const wheel = useRef(0);
  const onWheel = (event: WheelEvent) => {
    const steps = wheelSteps(wheel.current, event);
    wheel.current = steps.rest;
    if (steps.rows !== 0) onStep(steps.rows);
  };
  return (
    <div
      role="listbox"
      aria-label="Résultats de la recherche"
      className="hold-search-list"
      // (the field keeps the keyboard)
      onMouseDown={(event) => event.preventDefault()}
      onWheel={onWheel}
    >
      <div className="hold-search-head">
        <span className="hold-search-count">{view.countLine ?? ""}</span>
        <span className="hold-search-index">{view.indexLine}</span>
        {view.notice && (
          <button type="button" className="hold-search-notice" onClick={() => onNotice(view.notice!)}>
            {view.notice.label}
          </button>
        )}
      </div>
      {view.building !== null && (
        <div role="progressbar" aria-label="Construction de l'index" aria-valuenow={view.building} className="hold-search-bar">
          <div style={{ width: `${view.building}%` }} />
        </div>
      )}
      {view.excludedLine && (
        <div className="hold-search-note">
          <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24">
            <circle cx="12" cy="12" r="9" />
            <path d="M12 11v6M12 7.5v.5" />
          </svg>
          <span>{view.excludedLine}</span>
        </div>
      )}
      <div className="hold-search-rule" />
      {past
        ? view.history.map((h, n) => (
            <div
              key={`${n}:${h.text}`}
              role="option"
              aria-selected={view.chosen === n}
              className={`hold-search-row${view.chosen === n ? " is-chosen" : ""}`}
              onClick={() => onPick(n)}
            >
              <Clock />
              <span className="hold-search-what">
                <span className="hold-search-name">{h.text}</span>
              </span>
              <span className="hold-search-size" />
              <span className="hold-search-date">{h.date}</span>
            </div>
          ))
        : view.rows.map((row, n) => (
            <ResultRow key={view.first + n} row={row} chosen={view.chosen === view.first + n} onPick={() => onPick(view.first + n)} />
          ))}
      {view.emptyLine && <div className="hold-search-empty">{view.emptyLine}</div>}
      {view.contentToo && (
        <div
          role="option"
          aria-selected={view.chosen === null}
          className={`hold-search-row hold-search-content${view.chosen === null ? " is-chosen" : ""}`}
          onClick={onContent}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="hold-search-content-icon">
            <path d="M6 3h8l4 4v5" />
            <path d="M14 3v4h4M6 3v18h6M9 11h5M9 15h3" />
            <circle cx="17" cy="17" r="3" />
            <path d="M21 21l-1.8-1.8" />
          </svg>
          <span className="hold-search-what">
            <span>{contentTooParts(view.contentToo)[0]}</span>
            <span className="hold-search-key-mono">{contentTooParts(view.contentToo)[1]}</span>
          </span>
        </div>
      )}
      {view.footer && view.footer.length > 0 && (
        <div className="hold-search-foot">
          {view.footer.map(([key, text], n) => (
            <span key={key}>
              {n > 0 && <span className="hold-search-sep">{"\u00a0\u00a0·\u00a0\u00a0"}</span>}
              <span className="hold-search-key">{key}</span>
              {`\u00a0${text}`}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
