import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { matchKey, pressOf } from "../lib/keyboard";
import { paletteRows, type PaletteRow } from "../lib/paletteSearch";
import { keepRunOffPanes } from "../lib/secondPress";
import type { Action, KeyBinding, PaletteView, ShortcutView, TabView } from "../lib/snapshot";
import { ShortcutIcon } from "./ShortcutIcon";

/** How many lines PgPréc and PgSuiv go. */
const PAGE = 12;
const STEPS: Readonly<Record<string, number>> = { ArrowDown: 1, ArrowUp: -1, PageDown: PAGE, PageUp: -PAGE };

/** A name, what was typed in it in coral. */
function Name({ text, hits }: { text: string; hits: ReadonlySet<number> }) {
  const parts: { on: boolean; text: string }[] = [];
  [...text].forEach((char, i) => {
    const on = hits.has(i);
    const last = parts.at(-1);
    if (last?.on === on) last.text += char;
    else parts.push({ on, text: char });
  });
  return <span className="hold-pal-name">{parts.map((part, i) => (part.on ? <b key={i}>{part.text}</b> : part.text))}</span>;
}

/** What the action will act on: « Sur `D:\Projets` · 3 éléments marqués ». */
function Where({ tab, place }: { tab: TabView; place: string }) {
  const n = tab.marked;
  const on =
    n > 0
      ? `${n.toLocaleString("fr-FR")} ${n > 1 ? "éléments marqués" : "élément marqué"}`
      : tab.cursorName
        ? `${tab.cursorName} sous le curseur`
        : "";
  return (
    <div className="hold-pal-foot">
      Sur <b>{place}</b>
      {on && ` · ${on}`}
    </div>
  );
}

/**
 * La palette de commandes (Ctrl K, mockup `docs/mockups/palette`): a field, and the actions whose name has what is typed,
 * with their category, or why they can do nothing here, and their key of the moment. ↑ ↓ PgPréc PgSuiv move the cursor,
 * the keyboard staying in the field; Entrée or a click runs the action, unless it is greyed; Échap, a click elsewhere or
 * the palette's own key closes it. It always opens empty.
 * @param props - `view`, the snapshot's `palette`; `keymap`, for its own key; `tab`, the active tab, that the action acts
 * on; `place`, its folder as the person reads it (a server's by its address, `sftp://vps-prod/depot`, never
 * `<sftp c1>/depot`), `tab.path` when absent; `onRun`, an action chosen; `onProgram`, a program of the toolbar chosen; `onClose`.
 * @returns The palette over the panes.
 */
export function CommandPalette({
  view,
  keymap,
  tab,
  place,
  onRun,
  onProgram,
  onClose,
}: {
  view: PaletteView;
  keymap: readonly KeyBinding[];
  tab: TabView | null;
  place?: string;
  onRun: (action: Action) => void;
  onProgram: (program: ShortcutView) => void;
  onClose: () => void;
}) {
  const [text, setText] = useState("");
  const [cursor, setCursor] = useState(0);
  const field = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => paletteRows(view, text), [view, text]);
  const lines = useMemo(() => rows.filter((row) => row.kind === "line"), [rows]);
  // (the actions may be fewer in a later snapshot)
  const at = Math.min(cursor, lines.length - 1);
  useLayoutEffect(() => field.current?.focus(), []);
  useLayoutEffect(() => {
    const box = list.current;
    if (!box) return;
    // (from the first line, its heading shows too)
    if (at <= 0) box.scrollTop = 0;
    else box.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: "nearest" });
  }, [at, rows]);

  const run = (row: Extract<PaletteRow, { kind: "line" }> | undefined) => {
    if (!row || row.line.off !== "") return;
    if ("program" in row.runs) onProgram(row.runs.program);
    else onRun(row.runs.action);
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const step = event.ctrlKey || event.altKey || event.shiftKey ? undefined : STEPS[event.key];
    if (step !== undefined) setCursor(Math.max(0, Math.min(lines.length - 1, at + step)));
    else if (event.key === "Enter") {
      if (!event.repeat) run(lines[at]);
    } else if (event.key === "Escape" || matchKey(keymap, pressOf(event.nativeEvent)) === "commandPalette") {
      if (!event.repeat) onClose();
    } else if (event.key !== "Tab") return;
    event.preventDefault();
  };
  let n = -1;
  return (
    <div
      className="hold-pal-layer"
      onMouseDown={(event) => {
        // (the keyboard stays in the field)
        if (event.target !== field.current) event.preventDefault();
      }}
      onClick={(event) => {
        keepRunOffPanes(event, ".hold-pal");
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div role="dialog" aria-modal="true" aria-label="Palette de commandes" className="hold-pal" onKeyDown={onKeyDown}>
        <div className="hold-pal-field">
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
            <circle cx="11" cy="11" r="7" />
            <path d="M20 20l-3.5-3.5" />
          </svg>
          <input
            ref={field}
            role="combobox"
            aria-expanded="true"
            aria-controls="hold-pal-list"
            aria-activedescendant={at >= 0 ? `hold-pal-${at}` : undefined}
            aria-label="Chercher une fonction ou un programme"
            placeholder="Chercher une fonction ou un programme"
            spellCheck={false}
            autoComplete="off"
            value={text}
            onChange={(event) => {
              setText(event.target.value);
              setCursor(0);
            }}
          />
        </div>
        <div ref={list} id="hold-pal-list" role="listbox" aria-label="Fonctions et programmes" className="hold-pal-list">
          {rows.map((row) => {
            if (row.kind === "head")
              return (
                <div key={`head:${row.text}`} role="presentation" className="hold-pal-head">
                  {row.text}
                </div>
              );
            const i = ++n;
            const { line } = row;
            const off = line.off !== "";
            return (
              <div
                // (an action used lately is there twice)
                key={`${i < view.recent.length && text === "" ? "last:" : ""}${"program" in row.runs ? `program:${row.runs.program.at}` : line.label}`}
                id={`hold-pal-${i}`}
                role="option"
                aria-selected={i === at}
                aria-disabled={off || undefined}
                className={`hold-pal-row${i === at ? " is-cursor" : ""}${off ? " is-off" : ""}`}
                onClick={() => run(row)}
              >
                {"program" in row.runs ? (
                  <span className="hold-pal-program">
                    <ShortcutIcon item={row.runs.program} />
                    <Name text={line.label} hits={row.hits} />
                  </span>
                ) : (
                  <Name text={line.label} hits={row.hits} />
                )}
                <span className="hold-pal-cat">{line.off || row.category}</span>
                <span className="hold-pal-key">{line.keys}</span>
              </div>
            );
          })}
          {rows.length === 0 && (
            <div role="status" className="hold-pal-none">
              <b>Rien trouvé</b>
              Rien ne contient « {text.trim()} ».
            </div>
          )}
        </div>
        {tab && <Where tab={tab} place={place ?? tab.path} />}
      </div>
    </div>
  );
}
