import { Fragment, useEffect, useRef, useState } from "react";
import {
  compareClose,
  compareDownload,
  compareFilesFromCompare,
  compareFilter,
  compareLines,
  compareMark,
  compareSet,
  compareSetPaths,
  compareStop,
  compareSync,
  compareSyncBack,
  compareSyncGo,
  compareSyncSet,
  compareView,
  compareWay,
} from "../lib/ipc";
import { send } from "../lib/send";
import type {
  CompareChoices,
  CompareDownload,
  CompareFilters,
  CompareLineView,
  CompareSideView,
  CompareView,
  Sign,
  SyncConfirmView,
  SyncPart,
  SyncPartView,
} from "../lib/snapshot";
import { keepFocus, keepRun, modalKey, tabWithin } from "./modalKeys";

/** How many lines a slice asks for; the next one comes when the list is scrolled near its end. */
const SLICE = 200;

/** What each sign shows. */
const MARK: Record<Sign, string> = { right: "→", left: "←", differs: "≠", equal: "=", bin: "×", nothing: "·" };

/** The options, in the mockup's order and words (`compareBHtml`). */
const OPTIONS: readonly [keyof CompareChoices, string][] = [
  ["subfolders", "Sous-dossiers"],
  ["contents", "Par contenu (plus lent)"],
  ["ignoreDate", "Ignorer la date"],
  ["asymmetric", "Asymétrique : à droite, supprimer ce qui manque à gauche"],
];

/** The filters by sign: the sign, its count's key, its tip. */
const SIGN_FILTERS: readonly [keyof CompareFilters & Sign, string][] = [
  ["right", "Vers la droite"],
  ["left", "Vers la gauche"],
  ["differs", "Différents"],
  ["equal", "Identiques"],
  ["bin", "À supprimer"],
];

/**
 * What a line's sign says, as its tip: the mockup's words; a fixed line (a click changes nothing) says why.
 * @param line - The line.
 * @returns The tip.
 */
function tip(line: CompareLineView): string {
  if (line.fixed && line.way !== "equal" && line.why) return line.why;
  switch (line.way) {
    case "right":
      return "Copier vers la droite";
    case "left":
      return line.held ? "Asymétrique : la gauche ne change pas" : "Copier vers la gauche";
    case "differs":
      return "Différents : cliquez pour choisir un sens";
    case "equal":
      return "Identiques";
    case "bin":
      return "Envoyer à la corbeille, à droite";
    case "nothing":
      return "Ignorer";
  }
}

/** The class of a line's sign: a copy, a doubt, a deletion. */
function signClass(line: CompareLineView): string {
  if (line.way === "bin") return "hold-cmp-way is-delete";
  if ((line.way === "right" || line.way === "left") && !line.held) return "hold-cmp-way is-copy";
  if (line.way === "differs") return "hold-cmp-way is-doubt";
  return "hold-cmp-way";
}

/**
 * The bilan as the mockup writes it: each count in bold (`<b>4</b> copies vers la droite (8,3 Mo)`), the sizes between
 * parentheses left plain. The words are Rust's.
 * @param text - `CompareView.note`.
 * @returns Its pieces.
 */
export function boldCounts(text: string): React.ReactNode[] {
  const pieces: React.ReactNode[] = [];
  let depth = 0;
  let plain = "";
  // (a number, its thousands apart by a space, outside any parenthesis; not a key's, « F5 »)
  for (const part of text.split(/(\b\d+(?:[\u202f\u00a0 ]\d{3})*|[()])/)) {
    if (part === "(") depth++;
    else if (part === ")") depth = Math.max(0, depth - 1);
    if (depth === 0 && /^\d/.test(part)) {
      pieces.push(plain, <b key={pieces.length}>{part}</b>);
      plain = "";
    } else plain += part;
  }
  pieces.push(plain);
  return pieces.filter((piece) => piece !== "");
}

/** One side's name, size, date; a dash where the item is missing. */
function Side({ side, line, at }: { side: CompareSideView | null; line: CompareLineView; at: "left" | "right" }) {
  const cell = (cls: string, text: string | undefined) => (
    <span key={cls} role="cell" className={text ? cls : `${cls} is-none`}>
      {text || "—"}
    </span>
  );
  const cells = side
    ? [
        <span
          key="is-name"
          role="cell"
          className={`is-name${at === "right" && line.way === "bin" ? " is-gone" : ""}`}
          title={line.folder ? `${line.folder}\\${side.name}` : side.name}
        >
          {side.dir ? `${side.name}\\` : side.name}
          {line.why && (at === "left" || line.left === null) && <span className="hold-cmp-why">{line.why}</span>}
        </span>,
        cell("is-num", side.size),
        cell("is-date", side.date),
      ]
    : [cell("is-name", undefined), cell("is-num", undefined), cell("is-date", undefined)];
  // the right side is mirrored around the signs: date, size, name
  return <>{at === "left" ? cells : cells.reverse()}</>;
}

/**
 * « Synchroniser… »'s confirmation (decisions 55 and 59; mockup `confirmHtml`), over the window: what is copied each way,
 * and name by name what goes to the recycle bin, each part a box; the button says what it does. Every word is Rust's.
 * @param props - `id`, the window's number; `confirm`, its `CompareView.confirm`.
 * @returns The window over « Comparer les dossiers ».
 */
function SyncConfirm({ id, confirm }: { id: number; confirm: SyncConfirmView }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // (the first box that can be checked: Entrée on it does nothing, a deletion is never one key away)
    box.current?.querySelector<HTMLElement>("input:not(:disabled), button")?.focus();
  }, []);
  const back = () => send("compare_sync_back", compareSyncBack(id));
  const go = () => confirm.canGo && send("compare_sync_go", compareSyncGo(id));
  const check = (part: SyncPart, view: SyncPartView, del = false) => (
    <label className={view.enabled ? "hold-modal-check hold-cmp-part" : "hold-modal-check hold-cmp-part is-off"}>
      <input
        type="checkbox"
        checked={view.on && view.enabled}
        disabled={!view.enabled}
        onChange={(e) => send("compare_sync_set", compareSyncSet(id, part, e.target.checked))}
      />
      <span className={del ? "is-del" : undefined}>{view.label}</span>
      {view.extra && <small>{view.extra}</small>}
    </label>
  );
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (box.current && tabWithin(box.current, event)) return;
    modalKey(event, back);
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-labelledby="hold-cmp-confirm-title"
        className="hold-modal hold-cmp-confirm"
        onKeyDown={onKeyDown}
      >
        <div className="hold-modal-title" id="hold-cmp-confirm-title">
          Synchroniser
        </div>
        {check("right", confirm.toRight)}
        {check("left", confirm.toLeft)}
        {confirm.bin && check("bin", confirm.bin, true)}
        {confirm.bin && confirm.binPaths.length > 0 && (
          <ul className="hold-cmp-dels" aria-label="Envoyés à la corbeille">
            {confirm.binPaths.map((path) => (
              <li key={path}>{path}</li>
            ))}
          </ul>
        )}
        <div className="hold-modal-note">
          {confirm.notes.map((note) => (
            <span key={note} className="is-del">
              {note}
            </span>
          ))}
          <span>Un nom déjà pris pose la question habituelle. Tout passe par la file des copies, et Ctrl Z défait la synchronisation entière.</span>
        </div>
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button" onClick={back}>
            Retour
          </button>
          <button
            type="button"
            className="hold-modal-button is-primary"
            aria-disabled={!confirm.canGo || undefined}
            aria-busy={confirm.checking || undefined}
            onClick={go}
          >
            {confirm.button}
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * Before files are downloaded from a server to compare their contents: what and how much, and who may charge. The keyboard
 * starts on « Comparer sans le contenu »: a download is never one key away. Escape says no. Every word is Rust's.
 * @param props - `id`, the window's number; `ask`, its `CompareView.download`.
 * @returns The window over « Comparer les dossiers ».
 */
function DownloadConfirm({ id, ask }: { id: number; ask: CompareDownload }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.querySelector<HTMLElement>("button")?.focus();
  }, []);
  const no = () => send("compare_download", compareDownload(id, false));
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (box.current && tabWithin(box.current, event)) return;
    modalKey(event, no);
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-labelledby="hold-cmp-download-title"
        aria-describedby="hold-cmp-download-text"
        className="hold-modal hold-cmp-confirm"
        onKeyDown={onKeyDown}
      >
        <div className="hold-modal-title" id="hold-cmp-download-title">
          Comparer par contenu
        </div>
        <div className="hold-cmp-download" id="hold-cmp-download-text">
          <p>{ask.lead}</p>
          <p>
            <b>{ask.amount}</b>
          </p>
          <p>{ask.warning}</p>
        </div>
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button is-push" onClick={no}>
            Comparer sans le contenu
          </button>
          <button type="button" className="hold-modal-button is-primary" onClick={() => send("compare_download", compareDownload(id, true))}>
            {ask.button}
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * « Comparer les dossiers » (lot 8, variant B, decision 18; mockup `docs/mockups/lot-8`, `compareBHtml`): the two folders
 * face to face, the options, the filters with their counts; the list, each line's sign in the middle, a click on it turning
 * its way; the bilan under it; « Marquer dans les volets », « Fermer », « Synchroniser… ». Every word and number comes from
 * Rust, in the snapshot's head and by slices of lines.
 * The two folders can be typed: « Comparer » or Entrée in a field compares them (decision 61).
 * The list has a cursor (↑ ↓ Début Fin, a click on a line): F3 opens its file in the viewer, above the window, which goes
 * under it (`under`) and takes the keyboard back when it closes (decision 60).
 * « Comparer les fichiers » covers it (`covered`): it is not drawn, and comes back as it was, its cursor on the same line.
 * @param props - `view`, the snapshot's `compare`; `under`, the viewer or « Comparer les fichiers » is open over it;
 * `covered`, « Comparer les fichiers » is.
 * @returns The window over the panes.
 */
export function CompareDialog({ view, under = false, covered = false }: { view: CompareView; under?: boolean; covered?: boolean }) {
  const [lines, setLines] = useState<{ version: number; lines: CompareLineView[] }>({ version: -1, lines: [] });
  const [cursor, setCursor] = useState(0);
  // (what is typed in the two fields; the folders Rust compares again once they change: a refused path keeps the text)
  const [typed, setTyped] = useState({ left: view.left, right: view.right, from: [view.left, view.right] });
  if (typed.from[0] !== view.left || typed.from[1] !== view.right) setTyped({ left: view.left, right: view.right, from: [view.left, view.right] });
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const asking = useRef(false);

  // (at the start, and back from the confirmation or the viewer: the keyboard is the list's)
  const confirming = view.confirm !== null || view.download !== null;
  useEffect(() => {
    if (!confirming && !under) list.current?.focus();
  }, [confirming, under]);
  const at = Math.min(cursor, Math.max(lines.lines.length - 1, 0));
  useEffect(() => {
    list.current?.querySelector(".hold-cmp-row.is-cursor")?.scrollIntoView?.({ block: "nearest" });
  }, [at]);

  /** Lines from `start`, of the snapshot's version; an older slice is asked again by the next version. */
  const fetch = (start: number) => {
    asking.current = true;
    void compareLines(view.id, start, SLICE)
      .then((slice) => {
        if (slice === null || slice.version < view.version) return;
        // (answers may come back out of order: one older than the lines on screen never replaces them, and a later slice
        // of another version than theirs is left too: the new version's first slice is already asked for)
        setLines((had) =>
          slice.version < had.version || (start > 0 && slice.version !== had.version)
            ? had
            : {
                version: slice.version,
                lines: start === 0 ? slice.lines : [...had.lines.slice(0, start), ...slice.lines],
              },
        );
      })
      .catch(() => {})
      .finally(() => (asking.current = false));
  };
  useEffect(() => {
    fetch(0);
    // (each new version of the lines: from the first one again)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view.id, view.version]);

  const close = () => send("compare_close", compareClose(view.id));
  const option = (key: keyof CompareChoices, on: boolean) => send("compare_set", compareSet(view.id, { ...view.options, [key]: on }));
  const filter = (key: keyof CompareFilters) => send("compare_filter", compareFilter(view.id, { ...view.filters, [key]: !view.filters[key] }));
  const turn = (line: CompareLineView) => !line.fixed && send("compare_way", compareWay(view.id, line.index));
  const sync = () => view.canSync && send("compare_sync", compareSync(view.id));
  /** « Comparer les fichiers » or a double click on a line: the screen on its two files (decision 234); Rust leaves a folder or a line with one side. */
  const openFiles = (line: CompareLineView) => send("compare_files_from_compare", compareFilesFromCompare(view.id, line.index));
  /** « Comparer »: the folders typed, compared from nothing (decision 61); Rust says in the alert line what it refuses. */
  const compare = () => send("compare_set_paths", compareSetPaths(view.id, typed.left, typed.right));
  const type = (side: "left" | "right") => (event: React.ChangeEvent<HTMLInputElement>) => setTyped({ ...typed, [side]: event.target.value });

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (box.current && tabWithin(box.current, event)) return;
    // (Entrée in a path field compares; elsewhere it does nothing but press a button)
    modalKey(event, close, event.target instanceof HTMLInputElement && event.target.type === "text" ? compare : undefined);
  };
  /** The list's keys: the cursor, F3. */
  const onListKey = (event: React.KeyboardEvent) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const last = lines.lines.length - 1;
    const move = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: last }[event.key];
    if (move !== undefined) {
      event.preventDefault();
      setCursor(Math.max(0, Math.min(move, last)));
    } else if (event.key === "Enter") {
      // (Entrée on a line: its two files compared; F3 still views one)
      event.preventDefault();
      event.stopPropagation();
      const line = lines.lines[at];
      if (line) openFiles(line);
    } else if (event.key === "F3") {
      event.preventDefault();
      const line = lines.lines[at];
      if (line) send("compare_view", compareView(view.id, line.index));
    }
  };
  const onScroll = (event: React.UIEvent<HTMLDivElement>) => {
    const el = event.currentTarget;
    if (!asking.current && lines.lines.length < view.shown && el.scrollTop + el.clientHeight > el.scrollHeight - 120) fetch(lines.lines.length);
  };

  const filterButton = (key: keyof CompareFilters, label: string, title?: string) => (
    <button type="button" key={key} className="hold-cmp-filter" aria-pressed={view.filters[key]} title={title} onClick={() => filter(key)}>
      {label}
    </button>
  );
  return (
    <>
      <div className={under ? "hold-modal-backdrop hold-cmp-under" : "hold-modal-backdrop"} hidden={covered} onMouseDown={keepFocus}>
        <div ref={box} role="dialog" aria-modal="true" aria-labelledby="hold-cmp-title" className="hold-modal hold-cmp" onKeyDown={onKeyDown}>
          <div className="hold-modal-title" id="hold-cmp-title">
            Comparer les dossiers
          </div>
          <div className="hold-cmp-paths">
            <input
              type="text"
              className="hold-modal-field"
              value={typed.left}
              onChange={type("left")}
              aria-label="Dossier de gauche"
              spellCheck={false}
              title={view.left}
            />
            <i aria-hidden="true">↔</i>
            <input
              type="text"
              className="hold-modal-field"
              value={typed.right}
              onChange={type("right")}
              aria-label="Dossier de droite"
              spellCheck={false}
              title={view.right}
            />
            <button type="button" className="hold-modal-button" onClick={compare}>
              Comparer
            </button>
          </div>
          <div className="hold-cmp-opts">
            {OPTIONS.map(([key, label]) => (
              <label key={key} className="hold-cmp-check">
                <input type="checkbox" checked={view.options[key]} onChange={(e) => option(key, e.target.checked)} />
                {label}
              </label>
            ))}
          </div>
          <div className="hold-cmp-opts">
            <span className="hold-modal-choice">Montrer</span>
            <div className="hold-cmp-filters" role="group" aria-label="Lignes montrées">
              {SIGN_FILTERS.filter(([key]) => key !== "bin" || view.options.asymmetric).map(([key, title]) =>
                filterButton(key, `${MARK[key]} ${view.counts[key]}`, title),
              )}
              <span className="hold-cmp-sep" />
              {filterButton("bothSides", "Des deux côtés")}
              {filterButton("oneSide", "D’un seul côté")}
            </div>
          </div>
          {view.info.map((line) => (
            <div key={line} className="hold-cmp-info">
              {line}
            </div>
          ))}
          {view.alert && (
            <div className="hold-cmp-alert" role="alert">
              {view.alert}
            </div>
          )}
          <div ref={list} className="hold-cmp-table" role="table" aria-label="Comparaison" tabIndex={0} onScroll={onScroll} onKeyDown={onListKey}>
            <div className="hold-cmp-row is-head" role="row">
              <span role="columnheader">Nom</span>
              <span role="columnheader" className="is-num">
                Taille
              </span>
              <span role="columnheader">Modifié</span>
              <span role="columnheader" className="is-sign">
                Sens
              </span>
              <span role="columnheader">Modifié</span>
              <span role="columnheader" className="is-num">
                Taille
              </span>
              <span role="columnheader">Nom</span>
            </div>
            {lines.lines.map((line, i) => {
              const folderStarts = line.folder !== "" && lines.lines[i - 1]?.folder !== line.folder;
              const off = line.way === "equal" || line.way === "nothing" || line.held;
              return (
                <Fragment key={line.index}>
                  {folderStarts && (
                    <div className="hold-cmp-row is-dir" role="row">
                      <span role="cell" className="is-name">{`${line.folder}\\`}</span>
                      <span />
                      <span />
                      <span />
                      <span />
                      <span />
                      <span role="cell" className="is-name">{`${line.folder}\\`}</span>
                    </div>
                  )}
                  <div
                    className={`hold-cmp-row${off ? " is-off" : ""}${i === at ? " is-cursor" : ""}`}
                    role="row"
                    aria-selected={i === at}
                    onMouseDown={() => setCursor(i)}
                    onDoubleClick={() => openFiles(line)}
                    title={line.left && line.right && !line.left.dir ? "Double-clic : comparer les fichiers" : undefined}
                  >
                    <Side side={line.left} line={line} at="left" />
                    <span role="cell" className="is-sign">
                      <button
                        type="button"
                        className={signClass(line)}
                        title={tip(line)}
                        aria-label={tip(line)}
                        disabled={line.fixed}
                        onClick={() => turn(line)}
                      >
                        {MARK[line.way]}
                      </button>
                    </span>
                    <Side side={line.right} line={line} at="right" />
                  </div>
                </Fragment>
              );
            })}
          </div>
          <div className="hold-cmp-note" role="status">
            <span>{view.busy ?? boldCounts([view.note, view.endNote, view.said].filter(Boolean).join(" "))}</span>
            {view.busy !== null && (
              <button type="button" className="hold-modal-button" onClick={() => send("compare_stop", compareStop(view.id))}>
                Arrêter
              </button>
            )}
          </div>
          <div className="hold-modal-buttons">
            <button type="button" className="hold-modal-button" onClick={() => send("compare_mark", compareMark(view.id))}>
              Marquer dans les volets
            </button>
            <button type="button" className="hold-modal-button hold-cmp-mark" onClick={() => lines.lines[at] && openFiles(lines.lines[at])}>
              Comparer les fichiers
            </button>
            <button type="button" className="hold-modal-button" onClick={close}>
              Fermer
            </button>
            <button type="button" className="hold-modal-button is-primary" aria-disabled={!view.canSync || undefined} onClick={sync}>
              Synchroniser…
            </button>
          </div>
        </div>
      </div>
      {view.confirm && <SyncConfirm id={view.id} confirm={view.confirm} />}
      {view.download && !covered && !under && <DownloadConfirm id={view.id} ask={view.download} />}
    </>
  );
}
