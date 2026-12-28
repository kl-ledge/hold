import { open as openFile } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { shortcutClose, shortcutEdit, shortcutForm, shortcutPreview } from "../lib/ipc";
import { searchRank } from "../lib/paletteSearch";
import { send } from "../lib/send";
import type { Action, Give, Program, ShortcutPreview, ShortcutWindow } from "../lib/snapshot";
import { keepFocus, keepRun, modalKey, tabWithin } from "./modalKeys";
import { FunctionIcon } from "./ShortcutIcon";

const GIVES: readonly [Give, string][] = [
  ["none", "Rien"],
  ["folder", "Le dossier ouvert"],
  ["marked", "Les éléments marqués, sinon celui sous le curseur"],
  ["both", "Les dossiers des deux volets"],
  ["own", "Autre chose…"],
];
/** What « Sa ligne » replaces. */
const WORDS: readonly [string, string][] = [
  ["{dossier}", "Dossier ouvert"],
  ["{autre}", "Dossier de l’autre volet"],
  ["{marqués}", "Éléments marqués"],
  ["{curseur}", "Élément sous le curseur"],
];

const close = () => send("shortcut_close", shortcutClose());

/** Windows' picker of a program; `then` has the one chosen. */
function pickProgram(from: string, then: (path: string) => void) {
  openFile({
    directory: false,
    ...(/^[a-z]:\\/i.test(from) ? { defaultPath: from } : {}),
    filters: [{ name: "Programmes", extensions: ["exe", "com", "bat", "cmd", "lnk"] }],
  }).then(
    (picked) => {
      if (typeof picked === "string") then(picked);
    },
    (error: unknown) => console.error("Parcourir…", error),
  );
}

/** A program's name, from its file's. */
const nameOf = (path: string) => (path.split(/[\\/]/).at(-1) ?? "").replace(/\.(exe|com|bat|cmd|lnk)$/i, "");

/** « ! » beside why. */
const No = ({ text }: { text: string }) => (
  <div className="sc-no">
    <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
      <path d="M12 4l9 16H3zM12 10v4M12 17v.5" />
    </svg>
    {text}
  </div>
);

/**
 * The window of the shortcuts: « Ajouter un raccourci » (a function or a program), « Modifier le raccourci », or
 * « … est introuvable ».
 * @param props - `view`, the snapshot's window; `rev`, the list it is about.
 * @returns The window, over the panes.
 */
export function ShortcutWindows({ view, rev }: { view: ShortcutWindow; rev: number }) {
  return view.kind === "missing" ? <Missing view={view} rev={rev} /> : <Form view={view} rev={rev} />;
}

/** Tab stays in the window, a list of choices included. */
const STOPS = "button, input, select";

function Missing({ view, rev }: { view: Extract<ShortcutWindow, { kind: "missing" }>; rev: number }) {
  const find = useRef<HTMLButtonElement>(null);
  useEffect(() => find.current?.focus(), []);
  const title = `${view.name} est introuvable`;
  // (the window that changes it opens on the new place: its name and what it is given stay)
  const onFind = () => send("shortcut_form", shortcutForm(rev, { at: view.at }));
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClickCapture={keepRun}>
      <div
        role="alertdialog"
        aria-modal="true"
        aria-label={title}
        className="hold-modal"
        onKeyDown={(event) => void (modalKey(event, close) || tabWithin(event.currentTarget, event))}
      >
        <div className="hold-modal-title">{title}</div>
        <div className="hold-modal-text">Il n’y a plus de programme à cet endroit. Il a peut-être été désinstallé ou déplacé.</div>
        <div className="sc-run">{view.program}</div>
        <div className="hold-modal-buttons">
          <button
            type="button"
            className="hold-modal-button is-left"
            onClick={() => send("shortcut_edit", shortcutEdit(rev, { kind: "remove", at: view.at }))}
          >
            Retirer le raccourci
          </button>
          <button type="button" className="hold-modal-button" onClick={close}>
            Annuler
          </button>
          <button ref={find} type="button" className="hold-modal-button is-primary" onClick={onFind}>
            Le retrouver…
          </button>
        </div>
      </div>
    </div>
  );
}

function Form({ view, rev }: { view: Extract<ShortcutWindow, { kind: "form" }>; rev: number }) {
  const { at, before } = view;
  const [type, setType] = useState<"function" | "program">("program");
  const [program, setProgram] = useState<Program>(view.program ?? { name: "", program: "", give: "marked" });
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<Action | null>(null);
  const [preview, setPreview] = useState<ShortcutPreview | null>(null);
  const first = useRef<HTMLInputElement>(null);
  const line = useRef<HTMLInputElement>(null);
  const set = (change: Partial<Program>) => setProgram((was) => ({ ...was, ...change }));
  // (the name follows the program until it is written by hand)
  const setPath = (path: string) =>
    setProgram((was) => ({ ...was, program: path, name: was.name === "" || was.name === nameOf(was.program) ? nameOf(path) : was.name }));
  useEffect(() => first.current?.focus(), [type]);

  const typed = program.program.trim();
  useEffect(() => {
    if (type !== "program" || typed === "") return;
    let on = true;
    shortcutPreview({ ...program, program: typed }).then(
      (said) => on && setPreview(said),
      (error: unknown) => console.error("shortcut_preview", error),
    );
    return () => {
      on = false;
    };
  }, [type, program, typed]);
  const said = typed === "" ? null : preview;
  const ready = type === "function" ? chosen !== null : program.name.trim() !== "" && said?.valid === true;

  const save = () => {
    if (!ready) return;
    if (type === "function") {
      if (chosen !== null) send("shortcut_edit", shortcutEdit(rev, { kind: "add", shortcut: { function: chosen }, before }));
      return;
    }
    const kept: Program = { ...program, name: program.name.trim(), program: typed };
    if (kept.give !== "own") delete kept.line;
    send("shortcut_edit", shortcutEdit(rev, at === null ? { kind: "add", shortcut: kept, before } : { kind: "set", at, program: kept }));
  };
  const insert = (word: string) => {
    const field = line.current;
    const text = program.line ?? "";
    const from = field?.selectionStart ?? text.length;
    const to = field?.selectionEnd ?? from;
    const space = from > 0 && !/[\s"=]/.test(text[from - 1] ?? "") ? " " : "";
    const caret = from + space.length + word.length;
    set({ line: text.slice(0, from) + space + word + text.slice(to) });
    // (once drawn, the caret after the word)
    requestAnimationFrame(() => {
      field?.focus();
      field?.setSelectionRange(caret, caret);
    });
  };
  const functions = view.functions
    .flatMap((fn, i) => {
      const rank = searchRank(fn.label, query);
      return rank === null ? [] : [{ fn, rank, i }];
    })
    .sort((a, b) => a.rank - b.rank || a.i - b.i)
    .map(({ fn }) => fn);
  const title = at === null ? "Ajouter un raccourci" : "Modifier le raccourci";

  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClickCapture={keepRun}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="hold-modal sc-form"
        onKeyDown={(event) => void (modalKey(event, close, save) || tabWithin(event.currentTarget, event, STOPS))}
      >
        <div className="hold-modal-title">{title}</div>
        {at === null && (
          <div role="group" aria-label="Type" className="sc-seg">
            <button type="button" aria-pressed={type === "function"} onClick={() => setType("function")}>
              Fonction de Hold
            </button>
            <button type="button" aria-pressed={type === "program"} onClick={() => setType("program")}>
              Programme
            </button>
          </div>
        )}
        {type === "function" ? (
          <>
            <input
              ref={first}
              className="hold-modal-field is-text"
              style={{ flex: "none" }}
              aria-label="Chercher une fonction"
              placeholder="Chercher une fonction"
              spellCheck={false}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <div className="sc-fns">
              {functions.map((fn) => (
                <button
                  key={fn.label}
                  type="button"
                  aria-pressed={chosen === fn.action}
                  aria-disabled={fn.there ? "true" : undefined}
                  onClick={() => {
                    if (!fn.there) setChosen(fn.action);
                  }}
                >
                  <FunctionIcon action={fn.action} />
                  <span>{fn.label}</span>
                  <small>{fn.there ? "Déjà là" : fn.category}</small>
                </button>
              ))}
              {functions.length === 0 && <p>Aucune fonction trouvée.</p>}
            </div>
          </>
        ) : (
          <>
            <div className="sc-line">
              <span>Programme</span>
              <div>
                <input
                  ref={first}
                  className="hold-modal-field"
                  aria-label="Programme"
                  placeholder="C:\…\programme.exe"
                  spellCheck={false}
                  value={program.program}
                  onChange={(e) => setPath(e.target.value)}
                />
                <button type="button" className="hold-modal-button" onClick={() => pickProgram(typed, setPath)}>
                  Parcourir…
                </button>
              </div>
            </div>
            <div className="sc-line">
              <span>Nom</span>
              <div>
                <input
                  className="hold-modal-field is-text"
                  aria-label="Nom"
                  spellCheck={false}
                  value={program.name}
                  onChange={(e) => set({ name: e.target.value })}
                />
              </div>
            </div>
            <div className="sc-line">
              <span>Lui donner</span>
              <div>
                <select
                  className="hold-modal-select"
                  aria-label="Lui donner"
                  value={program.give}
                  onChange={(e) => set({ give: e.target.value as Give })}
                >
                  {GIVES.map(([value, label]) => (
                    <option key={value} value={value}>
                      {label}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            {program.give === "own" && (
              <>
                <div className="sc-line">
                  <span>Sa ligne</span>
                  <div>
                    <input
                      ref={line}
                      className="hold-modal-field"
                      aria-label="Sa ligne"
                      spellCheck={false}
                      value={program.line ?? ""}
                      onChange={(e) => set({ line: e.target.value })}
                    />
                  </div>
                </div>
                <div className="sc-line">
                  <span />
                  <div className="sc-chips">
                    {WORDS.map(([word, label]) => (
                      <button key={word} type="button" title={word} onClick={() => insert(word)}>
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
              </>
            )}
            <div className="sc-run" role="status">
              {typed === "" ? (
                <span>Choisissez d’abord un programme.</span>
              ) : (
                said &&
                (said.valid ? (
                  <>
                    <span>Avec ce qui est affiché maintenant</span>
                    {said.off ? <No text={said.off} /> : said.command}
                  </>
                ) : (
                  <No text={said.off} />
                ))
              )}
            </div>
          </>
        )}
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button" onClick={close}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-primary" aria-disabled={ready ? undefined : "true"} onClick={save}>
            {at === null ? "Ajouter" : "Enregistrer"}
          </button>
        </div>
      </div>
    </div>
  );
}
