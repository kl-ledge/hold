import { useEffect, useRef, useState } from "react";
import { multiRenameCancel, multiRenameConfirm, multiRenameLines, multiRenameSet } from "../lib/ipc";
import { send } from "../lib/send";
import type { Casing, MultiRenameView, RenameLineView, RenameMask } from "../lib/snapshot";
import { keepFocus, modalKey, tabWithin } from "./modalKeys";

/** How many lines a slice asks for; the next one comes when the list is scrolled near its end. */
const SLICE = 200;

/** The buttons under the masks: what they write, what they say, the field they write into. */
const TOKENS: readonly [string, string, "name" | "ext"][] = [
  ["[N]", "nom", "name"],
  ["[N1-3]", "lettres 1 à 3", "name"],
  ["[C]", "compteur", "name"],
  ["[P]", "dossier", "name"],
  ["[A]", "année", "name"],
  ["[M]", "mois", "name"],
  ["[J]", "jour", "name"],
  ["[E]", "extension", "ext"],
];

/** « Casse », in the mockup's words (decision 38). */
const CASINGS: readonly [Casing, string][] = [
  ["same", "Inchangée"],
  ["lower", "minuscules"],
  ["upper", "MAJUSCULES"],
  ["first", "Première lettre en majuscule"],
];

/** The counter's fields: its key in the mask, its label, the smallest value it takes. */
const COUNTER: readonly ["start" | "step" | "digits", string, number][] = [
  ["start", "Compteur : départ", Number.MIN_SAFE_INTEGER],
  ["step", "pas", Number.MIN_SAFE_INTEGER],
  ["digits", "chiffres", 1],
];

/**
 * Ctrl M's window, « Renommer 6 fichiers » (lot 8, mockup `docs/mockups/lot-8`, `renameHtml`): the masks of the name
 * and the extension with their buttons, « Chercher » and « Remplacer par » with their two boxes (the second one is
 * decision 42), « Casse », the counter; below, the old and new names, a refusal on its line; at the bottom what will
 * happen, « Annuler » and the button, greyed while a name is refused or none changes. Each key sends the whole mask;
 * the new names come back from Rust, in the snapshot's head and by slices of lines.
 * @param props - `view`, the snapshot's `multiRename`.
 * @returns The window over the panes.
 */
export function MultiRenameDialog({ view }: { view: MultiRenameView }) {
  const [mask, setMask] = useState<RenameMask>(view.mask);
  // the counter's fields as typed, a value that is not a number yet kept on screen
  const [typed, setTyped] = useState(() => ({ start: `${view.mask.start}`, step: `${view.mask.step}`, digits: `${view.mask.digits}` }));
  const [lines, setLines] = useState<{ version: number; lines: RenameLineView[] }>({ version: -1, lines: [] });
  const fields = { name: useRef<HTMLInputElement>(null), ext: useRef<HTMLInputElement>(null) };
  const box = useRef<HTMLDivElement>(null);
  const asking = useRef(false);

  useEffect(() => {
    fields.name.current?.focus();
    fields.name.current?.select();
    // (once, when the window opens)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** Lines from `start`, of the snapshot's version; an older slice is asked again by the next version. */
  const fetch = (start: number) => {
    asking.current = true;
    void multiRenameLines(view.id, start, SLICE)
      .then((slice) => {
        if (slice === null || slice.version < view.version) return;
        // (answers may come back out of order: one older than the names on screen never replaces them)
        setLines((had) =>
          slice.version < had.version
            ? had
            : {
                version: slice.version,
                lines: start === 0 || had.version !== slice.version ? slice.lines : [...had.lines.slice(0, start), ...slice.lines],
              },
        );
      })
      .catch(() => {})
      .finally(() => (asking.current = false));
  };
  useEffect(() => {
    fetch(0);
    // (each new version of the names: from the first line again)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view.id, view.version]);

  const change = (next: RenameMask) => {
    setMask(next);
    send("multi_rename_set", multiRenameSet(view.id, next));
  };
  const cancel = () => send("multi_rename_cancel", multiRenameCancel(view.id));
  const confirm = () => view.canRename && send("multi_rename_confirm", multiRenameConfirm(view.id));

  /** A mask's button: its text at the field's caret, the focus back there, after it. */
  const insert = (token: string, into: "name" | "ext") => {
    const field = fields[into].current;
    const text = mask[into];
    const from = field?.selectionStart ?? text.length;
    const to = field?.selectionEnd ?? from;
    change({ ...mask, [into]: text.slice(0, from) + token + text.slice(to) });
    requestAnimationFrame(() => {
      field?.focus();
      field?.setSelectionRange(from + token.length, from + token.length);
    });
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (box.current && tabWithin(box.current, event)) return;
    modalKey(event, cancel, confirm);
  };
  const onScroll = (event: React.UIEvent<HTMLDivElement>) => {
    const list = event.currentTarget;
    if (!asking.current && lines.lines.length < view.count && list.scrollTop + list.clientHeight > list.scrollHeight - 120) fetch(lines.lines.length);
  };

  const field = (key: "name" | "ext" | "find" | "replace", label: string) => (
    <label className="hold-mrename-field">
      <span>{label}</span>
      <input
        ref={key === "name" || key === "ext" ? fields[key] : undefined}
        className="hold-modal-field"
        value={mask[key]}
        spellCheck={false}
        onChange={(e) => change({ ...mask, [key]: e.target.value })}
      />
    </label>
  );
  const check = (key: "regex" | "caseSensitive", label: string) => (
    <label className="hold-mrename-check">
      <input type="checkbox" checked={mask[key]} onChange={(e) => change({ ...mask, [key]: e.target.checked })} />
      {label}
    </label>
  );
  const refused = view.refused > 0;
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div ref={box} role="dialog" aria-modal="true" aria-labelledby="hold-mrename-title" className="hold-modal hold-mrename" onKeyDown={onKeyDown}>
        <div className="hold-modal-title" id="hold-mrename-title">
          {view.title}
        </div>
        <div className="hold-mrename-grid">
          {field("name", "Nom")}
          {field("ext", "Extension")}
          <div className="hold-mrename-tokens">
            {TOKENS.map(([token, words, into]) => (
              <button
                key={token}
                type="button"
                className="hold-mrename-token"
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => insert(token, into)}
              >
                <b>{token}</b>
                {words}
              </button>
            ))}
          </div>
          {field("find", "Chercher")}
          {field("replace", "Remplacer par")}
          <div className="hold-mrename-row">
            {check("regex", "Expression régulière")}
            {check("caseSensitive", "Majuscules et minuscules différentes")}
            <span className="hold-mrename-grow" />
            <label className="hold-modal-choice">
              Casse
              <select className="hold-modal-select" value={mask.casing} onChange={(e) => change({ ...mask, casing: e.target.value as Casing })}>
                {CASINGS.map(([value, words]) => (
                  <option key={value} value={value}>
                    {words}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <div className="hold-mrename-row">
            {COUNTER.map(([key, label, least]) => (
              <label key={key} className="hold-modal-choice">
                {label}
                <input
                  className="hold-modal-field"
                  inputMode="numeric"
                  value={typed[key]}
                  onChange={(e) => {
                    const text = e.target.value;
                    setTyped({ ...typed, [key]: text });
                    const value = Number(text);
                    if (text.trim() !== "" && Number.isInteger(value) && value >= least && (key !== "digits" || value <= 20))
                      change({ ...mask, [key]: value });
                  }}
                />
              </label>
            ))}
          </div>
        </div>
        <div className="hold-mrename-names" role="table" aria-label="Nouveaux noms" onScroll={onScroll}>
          <div className="hold-mrename-head" role="row">
            <span role="columnheader">Nom actuel</span>
            <span />
            <span role="columnheader">Nouveau nom</span>
          </div>
          {lines.lines.map((line, i) => (
            <div key={i} role="row" className={line.refusal ? "hold-mrename-line is-refused" : "hold-mrename-line"}>
              <span role="cell" className="is-same" title={line.from}>
                {line.from}
              </span>
              <span className="hold-mrename-arrow" aria-hidden="true">
                →
              </span>
              <span role="cell" className={line.changes ? "is-new" : "is-same"} title={line.to}>
                {line.to}
              </span>
              {line.refusal && <span className="hold-mrename-why">{line.refusal}</span>}
            </div>
          ))}
        </div>
        <div className="hold-mrename-foot">
          <span className={refused ? "hold-mrename-sum is-refused" : "hold-mrename-sum"} role="status">
            {view.summary}
          </span>
          <button type="button" className="hold-modal-button" onClick={cancel}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-primary" aria-disabled={!view.canRename || undefined} onClick={confirm}>
            {view.button}
          </button>
        </div>
      </div>
    </div>
  );
}
