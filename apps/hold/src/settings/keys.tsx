import { documentDir } from "@tauri-apps/api/path";
import { open as openFile, save as saveFile } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { keymapDropUnread, keymapExport, keymapImport, keymapPreview, keymapReset, keymapScheme, keymapSet, keymapTry } from "../lib/ipc";
import type {
  Action,
  KeyCategory,
  KeyCell,
  KeyDone,
  KeyLoser,
  KeyRefusal,
  KeyRow,
  KeyScheme,
  KeySkip,
  KeysView,
  KeyTry,
  KeymapPreview,
  NoteKind,
  SettingsNote,
} from "../lib/snapshot";
import { Select } from "./controls";

/**
 * Runs a call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}

/** A scheme's name, as the segmented control and the bottom line write it. */
export const SCHEME_NAMES: Record<KeyScheme, string> = { hold: "Hold", explorer: "Explorateur" };

/** The sentence under the title (mockup `Raccourcis.dc.html`). */
export const KEYS_LEAD =
  "Cliquez sur une combinaison pour la remplacer, puis appuyez sur les nouvelles touches. Chaque action en reçoit deux au plus.";

/**
 * An action as a string, to compare and key it: `tabGo` and `quickJump` lines' actions are objects.
 * @param action - The action.
 * @returns Its id.
 */
export function actionId(action: Action): string {
  return typeof action === "string" ? action : JSON.stringify(action);
}

// ---- combinations ----

/** The keys that only modify another: a combination waits for the key they go with. */
const MODIFIERS = new Set(["Control", "Alt", "Shift", "Meta", "OS", "AltGraph", "CapsLock", "NumLock", "ScrollLock", "Fn"]);

/**
 * A combination pressed, in the form `keymapTry` takes (ipc.ts): `Ctrl+Alt+Shift+`, the Windows key `Meta+`, then the
 * key; a digit by its `code` (`Digit3`), the keypad's signs by theirs (`NumpadAdd`), Space as `Space`, a character in
 * upper case.
 * @param e - The key pressed.
 * @returns The combination, or `null` for a modifier alone.
 */
export function pressedKeys(e: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): string | null {
  if (MODIFIERS.has(e.key)) return null;
  const mods = `${e.ctrlKey ? "Ctrl+" : ""}${e.altKey ? "Alt+" : ""}${e.shiftKey ? "Shift+" : ""}${e.metaKey ? "Meta+" : ""}`;
  let token: string;
  if (/^Digit[0-9]$/.test(e.code)) token = e.code;
  else if (/^Numpad(Add|Subtract|Multiply|Divide)$/.test(e.code)) token = e.code;
  else if (e.key === " ") token = "Space";
  else if (e.key.length === 1) token = e.key.toUpperCase();
  else token = e.key;
  return mods + token;
}

/** A key's name as Hold writes it (`shown` in `crates/hold-core/src/keymap/mod.rs`). */
const TOKEN_NAMES: Record<string, string> = {
  Enter: "Entrée",
  Backspace: "Retour arrière",
  Escape: "Échap",
  Delete: "Suppr",
  Insert: "Inser",
  Home: "Début",
  End: "Fin",
  PageUp: "PgPréc",
  PageDown: "PgSuiv",
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
  Space: "Espace",
  NumpadAdd: "Num+",
  NumpadSubtract: "Num-",
  NumpadMultiply: "Num*",
  NumpadDivide: "Num/",
  ContextMenu: "Menu",
  Meta: "Win",
  PrintScreen: "Impr écran",
};

/**
 * A combination's modifiers and key: `Ctrl+Shift+C` → `["Ctrl", "Shift"]`, `C`; `Ctrl++` → `["Ctrl"]`, `+`.
 * @param keys - In the table's form.
 * @returns Its parts.
 */
function split(keys: string): { mods: string[]; token: string } {
  if (keys === "+") return { mods: [], token: "+" };
  if (keys.endsWith("++")) return { mods: keys.slice(0, -2).split("+").filter(Boolean), token: "+" };
  const parts = keys.split("+");
  const token = parts.pop() ?? "";
  return { mods: parts.filter(Boolean), token };
}

/**
 * A combination as Hold writes it for a person: `Ctrl+Shift+C` → `Ctrl Maj C`, `Alt+ArrowDown` → `Alt ↓`.
 * @param keys - In the table's form.
 * @returns It written.
 */
export function shownKeys(keys: string): string {
  const { mods, token } = split(keys);
  const words = mods.map((m) => (m === "Shift" ? "Maj" : m === "Meta" ? "Win" : m));
  words.push(TOKEN_NAMES[token] ?? token.replace(/^Digit/, ""));
  return words.join(" ");
}

/**
 * The caps a cell shows, one per key: its modifiers, then the rest of what Hold writes (`Retour arrière`, `1…9`).
 * @param keys - In the table's form.
 * @param shown - As Hold writes it.
 * @returns The caps.
 */
export function capsOf(keys: string, shown: string): string[] {
  const count = split(keys).mods.length;
  const words = shown.split(" ");
  if (words.length <= count) return words;
  return [...words.slice(0, count), words.slice(count).join(" ")];
}

/**
 * Whether a cell answers « Par touche »: the same key, with at least the modifiers pressed (F5 finds Maj F5 too).
 * @param keys - The cell's, in the table's form.
 * @param pressed - The combination pressed.
 * @returns It matches.
 */
export function keyMatches(keys: string, pressed: string): boolean {
  const a = split(keys);
  const b = split(pressed);
  return a.token.toUpperCase() === b.token.toUpperCase() && b.mods.every((m) => a.mods.includes(m));
}

/**
 * Lower case without accents, the typographic apostrophe as the plain one.
 * @param text - The text.
 * @returns It folded.
 */
function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/’/g, "'")
    .toLowerCase();
}

/**
 * Whether a line answers the search: a word of its action, or its keys as Hold writes them.
 * @param row - The line.
 * @param query - What was typed.
 * @returns It matches (an empty query matches everything).
 */
export function rowFound(row: KeyRow, query: string): boolean {
  const q = fold(query.trim());
  if (!q) return true;
  return fold(row.label).includes(q) || row.cells.some((c) => c.shown !== null && fold(c.shown).includes(q));
}

// ---- texts ----

/**
 * « 2 changements », « 1 changement ».
 * @param n - How many.
 * @returns The words.
 */
function changesText(n: number): string {
  return n > 1 ? `${n} changements` : `${n} changement`;
}

/**
 * What an action that lost a combination is left with: « Historique des dossiers n’a plus de touche. ».
 * @param losers - The actions.
 * @returns The clauses, joined; empty when none.
 */
function losersText(losers: readonly KeyLoser[]): string {
  return losers.map((l) => (l.left.length ? `${l.label} garde ${l.left.join(", ")}` : `${l.label} n’a plus de touche`)).join(" ; ");
}

/**
 * The bottom line after a change of Raccourcis clavier (spec, « Raccourcis (PR 9 et 10) » and « Dernier passage »).
 * @param done - What it did.
 * @param undone - Annuler undid it.
 * @returns The line.
 */
export function keysDoneText(done: KeyDone, undone: boolean): string {
  if (undone) return "Annulé : les raccourcis reviennent comme avant.";
  switch (done.kind) {
    case "set":
      if (done.keys !== null) return `${done.label} : ${done.keys}.`;
      return done.now.length ? `${done.label} : ${done.now.join(", ")}.` : `${done.label} : non attribué.`;
    case "taken": {
      const lost = losersText(done.from);
      return lost ? `${done.keys} va à ${done.label} ; ${lost}.` : `${done.keys} va à ${done.label}.`;
    }
    case "swapped":
      return `${done.label} et ${done.otherLabel} ont échangé leurs touches.`;
    case "reset": {
      const lost = losersText(done.from);
      return lost ? `${done.label} : touches par défaut ; ${lost}.` : `${done.label} : touches par défaut.`;
    }
    case "resetAll":
      return `Raccourcis rétablis : ${changesText(done.changes)} ${done.changes > 1 ? "effacés" : "effacé"}.`;
    // not in the spec: pilot-lead's sentence, the owner's (2026-12-24 19:47Z)
    case "dropped":
      return `Entrées retirées de settings.json : ${done.count}.`;
    case "scheme": {
      const base = `Schéma : ${SCHEME_NAMES[done.scheme]}.`;
      if (done.displaced === 0) return base;
      return `${base} Vos changements ont déplacé ${done.displaced > 1 ? `${done.displaced} touches` : "1 touche"} du schéma.`;
    }
    case "imported":
      return `Importé : ${changesText(done.changes)}, dont ${done.new} ${done.new > 1 ? "nouveaux" : "nouveau"}.`;
    case "exported":
      return done.changes === 0
        ? `Exporté dans ${done.path} : schéma ${SCHEME_NAMES[done.scheme]}, sans changement.`
        : `Exporté dans ${done.path} : schéma ${SCHEME_NAMES[done.scheme]} et ${changesText(done.changes)}.`;
    case "exportFailed":
      return `Impossible d’enregistrer dans ${done.path} : ${done.reason}.`;
  }
}

/**
 * The bottom line of Raccourcis clavier at rest (mockup `Raccourcis.dc.html`).
 * @param keys - The section.
 * @returns The line, or `null` for the window's own.
 */
export function keysRestText(keys: KeysView): string | null {
  const n = keys.changes;
  if (n === 0) return null;
  return `${n > 1 ? `${n} actions modifiées` : "1 action modifiée"} par rapport au schéma ${SCHEME_NAMES[keys.scheme]}.`;
}

/**
 * The banner's title for a combination refused (spec, « Combinaisons refusées »; mockup `Reservee.dc.html`).
 * @param reason - Why.
 * @param shown - The combination, as Hold writes it.
 * @param parametric - The line is a block.
 * @returns Its title and the sentence under it.
 */
export function refusedText(reason: KeyRefusal, shown: string, parametric: KeyRow["parametric"]): { title: string; text: string } {
  switch (reason) {
    case "windows":
      return {
        title: `Windows garde ${shown} pour lui.`,
        text: "Les combinaisons avec la touche Windows, Ctrl Alt Suppr et Alt Tab ne parviennent pas à Hold. Choisissez-en une autre.",
      };
    case "quit":
      return { title: "Alt F4 reste à Quitter.", text: "Windows ferme la fenêtre avec cette touche. Choisissez-en une autre." };
    case "character":
      return {
        title: `${shown} seul écrit un caractère.`,
        text: "Une touche seule va au filtre du volet, à la ligne de commande ou au saut rapide. Ajoutez Ctrl ou Alt.",
      };
    case "parametric":
      return parametric === "quickJump"
        ? { title: "Il faut un modificateur et une lettre.", text: "Les lettres changent ensemble : Ctrl Maj J donne Ctrl Maj lettre." }
        : { title: "Il faut un modificateur et un chiffre.", text: "Les neuf touches changent ensemble : Ctrl 3 donne Ctrl 1…9." };
    case "notYet":
    case "slot":
    case "invalid":
      return { title: `Hold ne peut pas donner ${shown} à cette action.`, text: "Choisissez une autre combinaison." };
  }
}

/** The file Exporter… proposes (spec l. 234, « hold-raccourcis.json dans Documents »). */
const EXPORT_NAME = "hold-raccourcis.json";

/**
 * Where Exporter… proposes to save: `hold-raccourcis.json` in Documents, or the name alone when Documents does not
 * resolve (Windows' dialog then opens where it last was).
 * @returns The dialog's `defaultPath`.
 */
export function exportPath(): Promise<string> {
  return documentDir().then(
    (dir) => (dir ? `${dir.replace(/[\\/]+$/, "")}\\${EXPORT_NAME}` : EXPORT_NAME),
    () => EXPORT_NAME,
  );
}

/** Why an import leaves an entry out (spec, « Exporter et importer »: « action inconnue de cette version, touche invalide »). */
const SKIP_TEXTS: Record<KeySkip, string> = {
  notAList: "keymap n’est pas une liste",
  unknownAction: "action inconnue de cette version de Hold",
  noKeys: "entrée sans touche",
  invalidKey: "touche invalide",
  refused: "touche refusée",
  alreadyBound: "touche déjà donnée plus haut dans le fichier",
  thirdKey: "troisième touche : deux au plus",
  unknownScheme: "schéma inconnu : celui de Hold est pris",
  quitGetsAltF4: "Alt F4 ajouté à Quitter",
};

/**
 * The notes of an entry understood, which « Retirer ces entrées » leaves: Alt F4 given to Quitter (its own sentence),
 * and a default key an entry took (`displaced`, « Ctrl+Q now does something else, not QuickView »), which says nothing to
 * fix (row 51e4d4b9).
 */
const UNDERSTOOD: ReadonlySet<NoteKind> = new Set(["quitGetsAltF4", "displaced"]);

/** The amber banner's sentence for a `quit` entry without Alt F4 (pilot-lead's proposal, row 4221f2ae; not in the spec). */
export const QUIT_GETS_ALT_F4 = "Alt F4 ajouté à Quitter : Windows ferme toujours la fenêtre avec cette touche.";

/**
 * Raccourcis clavier's amber banner (spec l. 65, mockup `Notes.dc.html`): the notes of `keymap`, each once (Ctrl+Q's
 * note comes once per context it lost), Alt F4's given to Quitter apart; the notes of an entry understood are not
 * among them (`UNDERSTOOD`).
 * @param notes - `settings.notes`.
 * @returns The entries not understood, and whether Quitter received Alt F4.
 */
export function keymapNotes(notes: readonly SettingsNote[]): { others: string[]; quit: boolean } {
  const keymap = notes.filter((n) => n.topic === "keymap");
  return {
    others: [...new Set(keymap.filter((n) => !UNDERSTOOD.has(n.kind)).map((n) => n.text))],
    quit: keymap.some((n) => n.kind === "quitGetsAltF4"),
  };
}

// ---- the section ----

/** A cell being given keys: capturing them, or showing what `keymapTry` answered. */
type Editing = { row: KeyRow; cell: KeyCell; state: "capture" } | { row: KeyRow; cell: KeyCell; state: "answered"; keys: string; answer: KeyTry };

/** What the section tells the window it holds. */
export interface KeysContext {
  keys: KeysView;
  notes: readonly SettingsNote[];
  /** Nothing is saved while `settings.json` does not read. */
  locked: boolean;
  /** The bottom line while a combination is pressed or a category is chosen; `null`: the window's. */
  onFoot: (text: string | null) => void;
  /** « Ouvrir settings.json ». */
  openFile: () => void;
  /** The section's title, and the sentence under it (or what « Chercher un réglage » found). */
  title: string;
  lead: string;
}

/**
 * Paramètres › Raccourcis clavier (spec « Les raccourcis clavier », mockups `Raccourcis` … `Grisees`): the search, the
 * scheme, the categories, the table of 131 lines, a cell's key entry with its conflict or refusal banner, the scheme's
 * dialog and the import's preview. Every change goes to Rust; the bottom line says it (`last.change`, `keys`).
 * @param props - `ctx`.
 * @returns The section's content under its title.
 */
export function KeysSection({ ctx }: { ctx: KeysContext }) {
  const { keys, locked } = ctx;
  const [query, setQuery] = useState("");
  const [byKey, setByKey] = useState<string | null>(null);
  const [listening, setListening] = useState(false);
  const [category, setCategory] = useState<KeyCategory | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [askScheme, setAskScheme] = useState<KeyScheme | null>(null);
  const [importing, setImporting] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);

  // the bottom line: the entry's help, a block's, or a category's actions not in Hold yet
  const chosen = keys.categories.find((c) => c.id === category);
  const foot =
    editing?.state === "capture"
      ? editing.row.parametric === "tabGo"
        ? "Les neuf touches changent ensemble : Ctrl 3 donne Ctrl 1…9. Échap annule."
        : editing.row.parametric === "quickJump"
          ? "Les lettres changent ensemble : Ctrl Maj J donne Ctrl Maj lettre. Échap annule."
          : "Échap annule la saisie, Retour arrière retire la combinaison. Une touche de l’aperçu ou de la recherche ne gêne pas celles des volets."
      : chosen && chosen.notYet > 0
        ? `${chosen.notYet > 1 ? `${chosen.notYet} actions` : "1 action"} de cette catégorie ${chosen.notYet > 1 ? "ne sont" : "n’est"} pas encore dans Hold : leurs touches sont montrées, pas modifiables.`
        : null;
  const { onFoot } = ctx;
  useEffect(() => onFoot(foot), [foot, onFoot]);
  useEffect(() => () => onFoot(null), [onFoot]);

  const give = (row: KeyRow, cell: KeyCell, pressed: string) => {
    keymapTry(cell.action, cell.slot, pressed)
      .then((answer) => {
        if (answer.kind === "free") {
          setEditing(null);
          send("keymap_set", keymapSet(cell.action, cell.slot, pressed, "take"));
        } else {
          setEditing({ row, cell, state: "answered", keys: pressed, answer });
        }
      })
      .catch((error: unknown) => {
        console.error("keymap_try failed", error);
        setEditing(null);
      });
  };

  // While a cell takes keys, every key is its, before the window's (Échap, Ctrl Tab, Ctrl F, Ctrl = …).
  useEffect(() => {
    if (!editing && !listening) return;
    const onKey = (e: KeyboardEvent) => {
      if (editing?.state === "answered") {
        // the banner's buttons keep Tab and Entrée; Échap is its Annuler
        if (e.key !== "Escape") return;
        e.preventDefault();
        e.stopImmediatePropagation();
        setEditing(null);
        return;
      }
      e.preventDefault();
      e.stopImmediatePropagation();
      const plain = !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey;
      if (plain && e.key === "Escape") {
        setEditing(null);
        setListening(false);
        return;
      }
      const pressed = pressedKeys(e);
      if (!pressed) return;
      if (listening) {
        setByKey(pressed);
        setListening(false);
        return;
      }
      if (!editing) return;
      if (plain && e.key === "Backspace") {
        setEditing(null);
        send("keymap_set", keymapSet(editing.cell.action, editing.cell.slot, null, "take"));
        return;
      }
      give(editing.row, editing.cell, pressed);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });
  // settings.json breaking ends an entry: nothing can be saved
  if (locked && editing) setEditing(null);

  const rows = keys.rows.filter(
    (r) =>
      (category === null || r.category === category) &&
      (byKey !== null ? r.cells.some((c) => c.keys !== null && keyMatches(c.keys, byKey)) : rowFound(r, query)),
  );
  const groups = keys.categories.map((c) => ({ category: c, rows: rows.filter((r) => r.category === c.id) })).filter((g) => g.rows.length > 0);
  const searchText = byKey !== null ? shownKeys(byKey) : query;

  // the cells the conflict takes keys from, ringed in amber
  const holders = editing?.state === "answered" && editing.answer.kind === "taken" ? editing.answer.by : [];
  const held = (cell: KeyCell) => holders.some((h) => actionId(h.action) === actionId(cell.action) && h.keys === cell.keys);

  const pickScheme = (scheme: KeyScheme) => {
    if (locked || scheme === keys.scheme) return;
    if (keys.changes > 0) setAskScheme(scheme);
    else send("keymap_scheme", keymapScheme(scheme, true));
  };
  const exportKeys = () => {
    exportPath()
      .then((defaultPath) => saveFile({ defaultPath, filters: [{ name: "Raccourcis de Hold", extensions: ["json"] }] }))
      .then((path) => path && send("keymap_export", keymapExport(path)))
      .catch((error: unknown) => console.error("save dialog failed", error));
  };
  const pickImport = () => {
    openFile({ multiple: false, directory: false, filters: [{ name: "Raccourcis de Hold", extensions: ["json", "ini"] }] })
      .then((path) => {
        if (typeof path !== "string") return;
        setImporting(true);
        send("keymap_preview", keymapPreview(path));
      })
      .catch((error: unknown) => console.error("open dialog failed", error));
  };

  const notes = keymapNotes(ctx.notes);
  return (
    <>
      <div className="hold-set-head hold-keys-head">
        <div className="hold-keys-top">
          <div className="hold-keys-title">
            <h1>{ctx.title}</h1>
            <p>{ctx.lead}</p>
          </div>
          <button type="button" className="hold-keys-head-button" disabled={locked} onClick={pickImport}>
            Importer…
          </button>
          <button type="button" className="hold-keys-head-button" disabled={locked} onClick={exportKeys}>
            Exporter…
          </button>
        </div>
        <div className="hold-keys-bar">
          <label className="hold-keys-search" data-typed={searchText ? true : undefined} data-listening={listening || undefined}>
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              ref={searchRef}
              type="search"
              placeholder={listening ? "Appuyez sur la combinaison…" : "Rechercher une action ou une touche"}
              aria-label="Rechercher une action ou une touche"
              value={searchText}
              readOnly={byKey !== null || listening}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape" && (query || byKey !== null)) {
                  e.preventDefault();
                  setQuery("");
                  setByKey(null);
                } else if (byKey !== null && e.key === "Backspace") {
                  e.preventDefault();
                  setByKey(null);
                }
              }}
            />
            <button
              type="button"
              className="hold-keys-bykey"
              aria-pressed={byKey !== null || listening}
              onClick={() => {
                if (byKey !== null || listening) {
                  setByKey(null);
                  setListening(false);
                } else {
                  setEditing(null);
                  setQuery("");
                  setListening(true);
                }
                searchRef.current?.focus();
              }}
            >
              <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24">
                <rect x="2" y="6" width="20" height="12" rx="2" />
                <path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10" />
              </svg>
              Par touche
            </button>
          </label>
          <span className="hold-keys-label">Schéma</span>
          <span role="radiogroup" aria-label="Schéma de raccourcis" className="hold-set-seg">
            {(["hold", "explorer"] as const).map((s) => (
              <button
                key={s}
                type="button"
                role="radio"
                aria-checked={s === keys.scheme}
                disabled={locked}
                className="hold-set-seg-option hold-keys-seg"
                onClick={() => pickScheme(s)}
              >
                {SCHEME_NAMES[s]}
              </button>
            ))}
          </span>
          {keys.changes > 0 && <span className="hold-keys-label">+ {changesText(keys.changes)}</span>}
          <span className="hold-keys-total">{keys.rows.length} actions</span>
          {/* under 1040 px the pills become this list, « Tout 131 ▾ », and the total goes (spec 0.8.1) */}
          <Select
            className="hold-keys-catselect"
            label="Catégorie"
            choices={[
              { value: "all", text: "Tout", count: keys.rows.length },
              ...keys.categories.map((c) => ({ value: c.id, text: c.label, count: c.count })),
            ]}
            value={category ?? "all"}
            onPick={(v) => setCategory(v === "all" ? null : v)}
          />
        </div>
        <div role="group" aria-label="Catégories" className="hold-keys-cats">
          <Pill on={category === null} name="Tout" count={keys.rows.length} onClick={() => setCategory(null)} />
          {keys.categories.map((c) => (
            <Pill key={c.id} on={category === c.id} name={c.label} count={c.count} onClick={() => setCategory(c.id)} />
          ))}
        </div>
      </div>
      {(notes.others.length > 0 || notes.quit) && (
        <div role="status" className="hold-set-banner hold-keys-banner" data-tone="warn">
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
            <circle cx="12" cy="12" r="9" />
            <path d="M12 8v5M12 16h.01" />
          </svg>
          <span className="hold-set-banner-text">
            {notes.others.length > 0 && (
              <>
                <span className="hold-set-banner-title">
                  {notes.others.length > 1
                    ? `${notes.others.length} entrées de keymap dans settings.json n’ont pas été comprises ; elles restent dans le fichier.`
                    : "1 entrée de keymap dans settings.json n’a pas été comprise ; elle reste dans le fichier."}
                </span>
                <span className="hold-set-banner-detail">{notes.others.join(" · ")}</span>
              </>
            )}
            {notes.quit && <span className={notes.others.length ? "hold-set-banner-detail" : "hold-set-banner-title"}>{QUIT_GETS_ALT_F4}</span>}
          </span>
          <button type="button" className="hold-set-banner-button" onClick={ctx.openFile}>
            Ouvrir settings.json
          </button>
          {notes.others.length > 0 && (
            <button
              type="button"
              className="hold-set-banner-button"
              data-quiet
              disabled={locked}
              onClick={() => send("keymap_drop_unread", keymapDropUnread())}
            >
              Retirer ces entrées
            </button>
          )}
        </div>
      )}
      <div className="hold-keys-cols" aria-hidden="true">
        <span>Action</span>
        <span>Raccourci</span>
        <span>Autre combinaison</span>
        <span />
      </div>
      <div className="hold-keys-table" data-locked={locked || undefined}>
        {groups.map((g) => (
          <section key={g.category.id} className="hold-keys-group" aria-label={g.category.label}>
            <h2 className="hold-set-cap hold-keys-cap">{g.category.label}</h2>
            {g.rows.map((row) => (
              <KeyLine
                key={actionId(row.action)}
                row={row}
                locked={locked}
                editing={editing && actionId(editing.row.action) === actionId(row.action) ? editing : null}
                held={held}
                onEdit={(cell) => {
                  setListening(false);
                  setEditing({ row, cell, state: "capture" });
                }}
                onCancel={() => setEditing(null)}
                onRetry={() => editing && setEditing({ row: editing.row, cell: editing.cell, state: "capture" })}
                onResolve={(resolve) => {
                  if (editing?.state !== "answered") return;
                  setEditing(null);
                  send("keymap_set", keymapSet(editing.cell.action, editing.cell.slot, editing.keys, resolve));
                }}
              />
            ))}
          </section>
        ))}
        {groups.length === 0 && (
          <div className="hold-keys-empty">
            <span className="hold-keys-empty-title">Aucune action ne correspond à « {searchText.trim()} ».</span>
            <span>Cherchez un mot de l’action (« onglet », « copier ») ou cliquez sur « Par touche » et appuyez sur la combinaison.</span>
          </div>
        )}
      </div>
      {askScheme && (
        <SchemeDialog
          keys={keys}
          scheme={askScheme}
          onCancel={() => setAskScheme(null)}
          onPick={(keep) => {
            setAskScheme(null);
            send("keymap_scheme", keymapScheme(askScheme, keep));
          }}
        />
      )}
      {importing && keys.preview && (
        <ImportDialog
          preview={keys.preview}
          changes={keys.changes}
          scheme={keys.scheme}
          onCancel={() => setImporting(false)}
          onOther={pickImport}
          onImport={(path) => {
            setImporting(false);
            send("keymap_import", keymapImport(path));
          }}
        />
      )}
    </>
  );
}

/**
 * A category's pill: its name and its number of lines.
 * @param props - `on`, chosen; `name`; `count`; `onClick`.
 * @returns The pill.
 */
function Pill({ on, name, count, onClick }: { on: boolean; name: string; count: number; onClick: () => void }) {
  return (
    <button type="button" aria-pressed={on} className="hold-keys-pill" onClick={onClick}>
      {name} <span className="hold-keys-pill-count">{count}</span>
    </button>
  );
}

/**
 * A combination's caps.
 * @param props - `keys`, `shown`; `alt`, the second cell's quieter caps; `ring`, amber (held by a conflict) or coral.
 * @returns The caps.
 */
function Caps({ keys, shown, alt = false }: { keys: string; shown: string; alt?: boolean }) {
  return (
    <>
      {capsOf(keys, shown).map((k, i) => (
        <kbd key={i} className="hold-keys-kbd" data-alt={alt || undefined}>
          {k}
        </kbd>
      ))}
    </>
  );
}

/**
 * A line of the table (mockup `Raccourcis.dc.html`): the action (a coral dot once changed, « Pas encore dans Hold »
 * greyed), its two cells, its Rétablir; under it, while its cell was answered, the conflict or refusal banner.
 * @param props - The line, what is being edited on it, and what to do.
 * @returns The line.
 */
function KeyLine({
  row,
  locked,
  editing,
  held,
  onEdit,
  onCancel,
  onRetry,
  onResolve,
}: {
  row: KeyRow;
  locked: boolean;
  editing: Editing | null;
  held: (cell: KeyCell) => boolean;
  onEdit: (cell: KeyCell) => void;
  onCancel: () => void;
  onRetry: () => void;
  onResolve: (resolve: "take" | "swap") => void;
}) {
  const cells: (KeyCell | null)[] = [row.cells[0] ?? null, row.cells[1] ?? null];
  const answer = editing?.state === "answered" ? editing.answer : null;
  return (
    <>
      <div
        className="hold-keys-row"
        data-action={actionId(row.action)}
        data-editing={editing ? true : undefined}
        data-not-yet={row.notYet || undefined}
      >
        <span className="hold-keys-name">
          <span className="hold-keys-label-text">{row.label}</span>
          {row.notYet && <span className="hold-keys-notyet">Pas encore dans Hold</span>}
          {row.changed && <span className="hold-keys-dot" title="Modifié" />}
          {row.notYet && (
            <span role="tooltip" className="hold-keys-tip">
              Cette action viendra dans un prochain lot. Ses touches restent réservées : les prendre pour une autre action demande confirmation.
            </span>
          )}
        </span>
        {cells.map((cell, i) => {
          if (!cell)
            return (
              <span key={i} className="hold-keys-cell hold-keys-none">
                {i === 1 ? "—" : ""}
              </span>
            );
          const mine = editing !== null && actionId(editing.cell.action) === actionId(cell.action) && editing.cell.slot === cell.slot;
          const label = i === 0 ? "Raccourci" : "Autre combinaison";
          let content: ReactNode;
          if (mine && editing?.state === "capture") {
            content = (
              <span className="hold-keys-capture">
                {row.parametric === "tabGo"
                  ? "Modificateur et un chiffre…"
                  : row.parametric === "quickJump"
                    ? "Modificateur et une lettre…"
                    : "Appuyez sur la combinaison…"}
              </span>
            );
          } else if (mine && answer) {
            content =
              answer.kind === "refused" ? (
                <span className="hold-keys-shown">{answer.shown}</span>
              ) : (
                <Caps keys={editing.state === "answered" ? editing.keys : ""} shown={answer.shown} />
              );
          } else if (cell.keys !== null && cell.shown !== null) {
            // (« ou » shows only on two lines, under 1040 px: the second combination after the first)
            content = (
              <>
                {i === 1 && <span className="hold-keys-or">ou</span>}
                <Caps keys={cell.keys} shown={cell.shown} alt={i === 1} />
              </>
            );
          } else {
            // (under 1040 px an empty second one reads « ou — », where to click to add one: owner's decision A, 2026-12-24)
            content = (
              <>
                {i === 1 && <span className="hold-keys-or">ou</span>}
                <span className="hold-keys-none">{i === 0 ? "Non attribué" : "—"}</span>
              </>
            );
          }
          return (
            <button
              key={i}
              type="button"
              className="hold-keys-cell"
              aria-label={`${row.label}, ${label} : ${cell.shown ?? "non attribué"}`}
              data-ring={mine ? "coral" : held(cell) ? "warn" : undefined}
              data-first={i === 0 || undefined}
              disabled={locked || row.notYet}
              onClick={() => onEdit(cell)}
            >
              {content}
            </button>
          );
        })}
        <button
          type="button"
          className="hold-keys-reset"
          aria-label="Rétablir la touche par défaut"
          disabled={locked || !row.changed}
          hidden={row.notYet}
          onClick={() => send("keymap_reset", keymapReset(row.action))}
        >
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
            <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
            <path d="M3 3v5h5" />
          </svg>
        </button>
      </div>
      {answer && editing?.state === "answered" && (
        <AnswerBanner answer={answer} row={row} cell={editing.cell} onCancel={onCancel} onRetry={onRetry} onResolve={onResolve} />
      )}
    </>
  );
}

/**
 * The banner under a line whose combination is taken (`Conflit.dc.html`) or refused (`Reservee.dc.html`). Nothing is
 * saved before a choice.
 * @param props - What `keymapTry` answered, the line and its cell, and the choices.
 * @returns The banner.
 */
function AnswerBanner({
  answer,
  row,
  cell,
  onCancel,
  onRetry,
  onResolve,
}: {
  answer: KeyTry;
  row: KeyRow;
  cell: KeyCell;
  onCancel: () => void;
  onRetry: () => void;
  onResolve: (resolve: "take" | "swap") => void;
}) {
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => first.current?.focus(), []);
  let title: string;
  let text = "";
  let buttons: ReactNode;
  if (answer.kind === "refused") {
    ({ title, text } = refusedText(answer.reason, answer.shown, row.parametric));
    buttons = (
      <>
        <button ref={first} type="button" className="hold-set-banner-button" data-primary onClick={onRetry}>
          Réessayer
        </button>
        <button type="button" className="hold-set-banner-button" data-quiet onClick={onCancel}>
          Annuler
        </button>
      </>
    );
  } else if (answer.kind === "taken" && answer.by.length > 1) {
    // a block's keys: « Ctrl 1…9 recoupe 2 touches déjà prises : … » (« Dernier passage »), no Échanger
    title = `${answer.shown} recoupe ${answer.by.length} touches déjà prises : ${answer.by.map((h) => `${h.shown} (« ${h.label} »)`).join(", ")}.`;
    buttons = (
      <>
        <button ref={first} type="button" className="hold-set-banner-button" data-primary onClick={() => onResolve("take")}>
          Prendre les touches
        </button>
        <button type="button" className="hold-set-banner-button" data-quiet onClick={onCancel}>
          Annuler
        </button>
      </>
    );
  } else if (answer.kind === "taken") {
    const holder = answer.by[0];
    title = holder ? `${answer.shown} est déjà pris par « ${holder.label} ».` : `${answer.shown} est déjà pris.`;
    if (answer.swap && cell.shown) text = `Échanger lui donne ${cell.shown}.`;
    buttons = (
      <>
        <button ref={first} type="button" className="hold-set-banner-button" data-primary onClick={() => onResolve("take")}>
          Prendre la touche
        </button>
        {answer.swap && (
          <button type="button" className="hold-set-banner-button" onClick={() => onResolve("swap")}>
            Échanger
          </button>
        )}
        <button type="button" className="hold-set-banner-button" data-quiet onClick={onCancel}>
          Annuler
        </button>
      </>
    );
  } else {
    return null;
  }
  return (
    <div role="alert" className="hold-set-banner hold-keys-answer" data-tone="coral">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        <path d="M12 9v4M12 17h.01" />
        <path d="M10.3 3.9L1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" />
      </svg>
      <span className="hold-set-banner-text">
        <span className="hold-set-banner-title">{title}</span>
        {text && <span className="hold-keys-answer-text">{text}</span>}
      </span>
      {buttons}
    </div>
  );
}

/**
 * A dialog over the window for Raccourcis clavier (mockups `Schema.dc.html`, `Importer.dc.html`): Tab turns between
 * its buttons, Échap closes it.
 * @param props - Its width, title, text, items, the note at its foot, and its buttons.
 * @returns The dialog.
 */
function KeysDialog({
  width,
  title,
  text,
  children,
  note,
  buttons,
  onCancel,
}: {
  width: number;
  title: string;
  text: string;
  children: ReactNode;
  note: string;
  buttons: ReactNode;
  onCancel: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => ref.current?.querySelector<HTMLButtonElement>("[data-primary]:not(:disabled)")?.focus(), []);
  return (
    <div className="hold-set-veil">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        ref={ref}
        className="hold-set-dialog"
        style={{ width }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onCancel();
          } else if (e.key === "Tab") {
            const all = [...(ref.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
            const i = all.indexOf(document.activeElement as HTMLButtonElement);
            e.preventDefault();
            all[(i + (e.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
          }
        }}
      >
        <div className="hold-set-dialog-head">
          <span className="hold-set-dialog-title">{title}</span>
          <span className="hold-set-dialog-text">{text}</span>
        </div>
        <div className="hold-set-dialog-items">{children}</div>
        <div className="hold-set-dialog-foot">
          <span className="hold-set-dialog-note">{note}</span>
          {buttons}
        </div>
      </div>
    </div>
  );
}

/**
 * « Passer au schéma Explorateur ? » (`Schema.dc.html`): what the scheme changes, the user's changes, then Annuler,
 * Les abandonner, Les garder.
 * @param props - The section, the scheme asked for, and the choices.
 * @returns The dialog.
 */
function SchemeDialog({
  keys,
  scheme,
  onCancel,
  onPick,
}: {
  keys: KeysView;
  scheme: KeyScheme;
  onCancel: () => void;
  onPick: (keep: boolean) => void;
}) {
  const changed = keys.rows.filter((r) => r.changed);
  const text =
    scheme === "explorer"
      ? "Le schéma Explorateur ajoute les touches de l’Explorateur de Windows qui ne prennent la place d’aucune autre : Alt ↑ remonte au parent, Ctrl Maj N crée un dossier, Ctrl Maj 6 et Ctrl Maj 2 changent la vue. F5 copie toujours, Retour arrière remonte toujours."
      : "Le schéma Hold retire les touches de l’Explorateur de Windows : Alt ↑, Ctrl Maj N, Ctrl Maj 6 et Ctrl Maj 2 n’ont plus d’action.";
  const list = changed
    .map(
      (r) =>
        `${r.label} (${
          r.cells
            .map((c) => c.shown)
            .filter(Boolean)
            .join(", ") || "non attribué"
        })`,
    )
    .join(", ");
  return (
    <KeysDialog
      width={560}
      title={`Passer au schéma ${SCHEME_NAMES[scheme]} ?`}
      text={text}
      note="Le schéma se change à tout moment ; Hold garde vos changements à part."
      onCancel={onCancel}
      buttons={
        <>
          <button type="button" className="hold-set-dialog-button" onClick={onCancel}>
            Annuler
          </button>
          <button type="button" className="hold-set-dialog-button" data-raised onClick={() => onPick(false)}>
            Les abandonner
          </button>
          <button type="button" className="hold-set-dialog-button" data-primary onClick={() => onPick(true)}>
            Les garder
          </button>
        </>
      }
    >
      <div className="hold-set-dialog-item">
        <span aria-hidden="true" className="hold-set-dialog-mark" data-tone="warn">
          !
        </span>
        <span className="hold-set-dialog-name">{`Vos ${changesText(keys.changes)}`}</span>
        <span className="hold-set-dialog-sum">{list}</span>
      </div>
    </KeysDialog>
  );
}

/**
 * « Importer des raccourcis » (`Importer.dc.html`): the file (« Autre fichier… »), its scheme, its changes and the new
 * ones, the keys they take (amber), what is left out; Importer replaces the user's changes, Annuler changes nothing.
 * @param props - The preview, the user's changes and scheme, and the choices.
 * @returns The dialog.
 */
function ImportDialog({
  preview,
  changes,
  scheme,
  onCancel,
  onOther,
  onImport,
}: {
  preview: KeymapPreview;
  changes: number;
  scheme: KeyScheme;
  onCancel: () => void;
  onOther: () => void;
  onImport: (path: string) => void;
}) {
  const ready = preview.state === "ready" ? preview : null;
  const canImport = ready !== null && ready.new > 0;
  let text = "Ce fichier remplace vos changements par les siens. Rien n’est appliqué avant « Importer ».";
  if (preview.state === "notKeymap") text = "Ce fichier n’est pas un fichier de raccourcis de Hold.";
  if (preview.state === "unreadable") text = `Impossible de lire ${preview.path} : ${preview.reason}.`;
  if (preview.state === "totalCommander")
    text = "Ce fichier est le wincmd.ini de Total Commander : il passe par « Importer depuis Total Commander », dans Général.";
  const note = ready && ready.new > 0 && changes > 0 ? `Vos ${changesText(changes)} actuels sont remplacés.` : "";
  return (
    <KeysDialog
      width={640}
      title="Importer des raccourcis"
      text={text}
      note={note}
      onCancel={onCancel}
      buttons={
        <>
          <button type="button" className="hold-set-dialog-button" onClick={onCancel}>
            Annuler
          </button>
          <button type="button" className="hold-set-dialog-button" data-primary disabled={!canImport} onClick={() => ready && onImport(ready.path)}>
            Importer
          </button>
        </>
      }
    >
      <div className="hold-keys-file">
        <span className="hold-keys-file-path">{preview.path}</span>
        <button type="button" className="hold-set-button" onClick={onOther}>
          Autre fichier…
        </button>
      </div>
      {ready && (
        <>
          {ready.newer && (
            <p className="hold-keys-import-note">{`Ce fichier vient d’une version plus récente de Hold : ${ready.ignored.length > 1 ? `${ready.ignored.length} entrées ignorées` : `${ready.ignored.length} entrée ignorée`}.`}</p>
          )}
          <ImportItem
            mark="✓"
            tone="ok"
            name="Schéma"
            sum={
              ready.scheme === scheme
                ? `${SCHEME_NAMES[ready.scheme]}, comme le vôtre`
                : `${SCHEME_NAMES[ready.scheme]} ; le vôtre est ${SCHEME_NAMES[scheme]}`
            }
          />
          <ImportItem
            mark={ready.new > 0 ? "✓" : "–"}
            tone={ready.new > 0 ? "ok" : "quiet"}
            name={changesText(ready.changes.length)}
            sum={
              ready.new === 0
                ? `Rien de nouveau : ${ready.changes.length > 1 ? `ces ${ready.changes.length} changements sont déjà les vôtres` : "ce changement est déjà le vôtre"}.`
                : `dont ${ready.new} ${ready.new > 1 ? "nouveaux" : "nouveau"} pour vous`
            }
          >
            {ready.changes.map((c) => {
              const taken = ready.taken.filter((t) => actionId(t.action) === actionId(c.action));
              return (
                <span key={actionId(c.action)} className="hold-keys-detail" data-tone={taken.length ? "warn" : c.new ? undefined : "quiet"}>
                  <span className="hold-keys-detail-a">{c.keys.join(", ") || "non attribué"}</span>
                  <span>
                    {c.label}
                    {c.new ? "" : " · déjà ainsi"}
                    {taken.map((t) => ` · prend ${t.keys} à « ${t.fromLabel} »`).join("")}
                  </span>
                </span>
              );
            })}
          </ImportItem>
          {ready.ignored.length > 0 && (
            <ImportItem mark="–" tone="warn" name={ready.ignored.length > 1 ? `${ready.ignored.length} ignorés` : "1 ignoré"} sum="">
              {ready.ignored.map((g, i) => (
                <span key={i} className="hold-keys-detail" data-tone="quiet">
                  <span className="hold-keys-detail-a">{g.keys ?? g.entry}</span>
                  <span>{SKIP_TEXTS[g.reason]}</span>
                </span>
              ))}
            </ImportItem>
          )}
        </>
      )}
    </KeysDialog>
  );
}

/**
 * A line of the import's preview: a mark, its name, a summary, and its details under it.
 * @param props - `mark`, `tone`, `name`, `sum`, `children`.
 * @returns The line.
 */
function ImportItem({
  mark,
  tone,
  name,
  sum,
  children,
}: {
  mark: string;
  tone: "ok" | "warn" | "quiet";
  name: string;
  sum: string;
  children?: ReactNode;
}) {
  return (
    <div className="hold-set-dialog-item hold-keys-import-item">
      <span className="hold-keys-import-line">
        <span aria-hidden="true" className="hold-set-dialog-mark" data-tone={tone}>
          {mark}
        </span>
        <span className="hold-set-dialog-name">{name}</span>
        <span className="hold-set-dialog-sum">{sum}</span>
      </span>
      {children && <span className="hold-keys-details">{children}</span>}
    </div>
  );
}
