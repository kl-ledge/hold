import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { advancedStart, advancedStop } from "../lib/ipc";
import { send } from "../lib/send";
import type { Advanced, AdvancedWindow, DateRule, SizeRule } from "../lib/snapshot";
import { modalKey } from "./modalKeys";

/** « Dans » set to all the indexed drives: the name alone, through the index. */
export const INDEXED = "Tous les lecteurs indexés";
/** The units of « Taille », by 1024. */
const UNITS = ["o", "Ko", "Mo", "Go"] as const;
type SizeUnit = (typeof UNITS)[number];

/** The window's fields, as typed: the rule is made of them at « Rechercher ». */
interface Fields {
  text: string;
  places: string;
  content: string;
  case: boolean;
  wholeWords: boolean;
  regex: boolean;
  size: "any" | "over" | "under";
  sizeCount: string;
  sizeUnit: SizeUnit;
  date: "any" | "since" | "last";
  since: string;
  lastCount: string;
  lastUnit: "days" | "months";
  subfolders: boolean;
  inArchives: boolean;
  hidden: boolean;
  folders: boolean;
}

/**
 * A size in bytes as the window shows it: the largest unit that divides it.
 * @param bytes - The size.
 * @returns The count and its unit.
 */
function sizeFields(bytes: number): [string, SizeUnit] {
  for (let n = UNITS.length - 1; n > 0; n--) {
    const unit = 1024 ** n;
    if (bytes % unit === 0) return [String(bytes / unit), UNITS[n]!];
  }
  return [String(bytes), "o"];
}

/**
 * A day in the local calendar, as `<input type="date">` writes it.
 * @param ms - Unix milliseconds.
 * @returns `2026-12-01`.
 */
function dayOf(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/**
 * The fields of a rule.
 * @param rule - The rule the window opens with.
 * @returns The fields.
 */
export function fieldsOf(rule: Advanced): Fields {
  const [sizeCount, sizeUnit] = rule.size ? sizeFields(rule.size.bytes) : ["", "Ko" as SizeUnit];
  const m = rule.modified;
  return {
    text: rule.text,
    places: rule.places.kind === "indexed" ? INDEXED : rule.places.paths.join(" ; "),
    content: rule.content?.text ?? "",
    case: rule.content?.case ?? false,
    wholeWords: rule.content?.wholeWords ?? false,
    regex: rule.content?.regex ?? false,
    size: rule.size?.kind ?? "any",
    sizeCount,
    sizeUnit,
    date: m?.kind ?? "any",
    since: m?.kind === "since" ? dayOf(m.ms) : "",
    lastCount: m?.kind === "last" ? String(m.count) : "",
    lastUnit: m?.kind === "last" ? m.unit : "days",
    subfolders: rule.subfolders,
    inArchives: rule.inArchives,
    hidden: rule.hidden,
    folders: rule.folders,
  };
}

/**
 * The rule of the fields. A size or a date without a number is no rule; the places are split on
 * `;` (Rust says « Choisissez où chercher. » when none is left).
 * @param f - The fields.
 * @returns The rule sent with « Rechercher ».
 */
export function ruleOf(f: Fields): Advanced {
  const count = (text: string) => (/^\d+$/.test(text.trim()) ? Number(text.trim()) : null);
  const sizeCount = count(f.sizeCount);
  const size: SizeRule | null =
    f.size !== "any" && sizeCount !== null ? { kind: f.size, bytes: sizeCount * 1024 ** UNITS.indexOf(f.sizeUnit) } : null;
  const lastCount = count(f.lastCount);
  const [y, mo, d] = f.since.split("-").map(Number);
  const modified: DateRule | null =
    f.date === "since" && y && mo && d
      ? { kind: "since", ms: new Date(y, mo - 1, d).getTime() }
      : f.date === "last" && lastCount !== null
        ? { kind: "last", count: lastCount, unit: f.lastUnit }
        : null;
  return {
    text: f.text,
    places:
      f.places.trim() === INDEXED
        ? { kind: "indexed" }
        : {
            kind: "folders",
            paths: f.places
              .split(";")
              .map((p) => p.trim())
              .filter((p) => p !== ""),
          },
    content: f.content === "" ? null : { text: f.content, case: f.case, wholeWords: f.wholeWords, regex: f.regex },
    size,
    modified,
    subfolders: f.subfolders,
    inArchives: f.inArchives,
    hidden: f.hidden,
    folders: f.folders,
  };
}

/**
 * A label with its access letter underlined (Alt + the letter): `Mod&ifié`.
 * @param props - `text`, the label with `&` before its letter.
 * @returns The label.
 */
function Access({ text }: { text: string }) {
  const at = text.indexOf("&");
  if (at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <u>{text[at + 1]}</u>
      {text.slice(at + 2)}
    </>
  );
}

/**
 * A line of the window: its label, its fields, the line under them.
 * @param props - `label` (with its `&`), `id` (the field the label names), `children`, `under`.
 * @returns The line.
 */
function Line({ label, id, children, under }: { label: string; id?: string; children: ReactNode; under?: ReactNode }) {
  return (
    <div className="hold-adv-line">
      {id ? (
        <label htmlFor={id} className="hold-adv-label">
          <Access text={label} />
        </label>
      ) : (
        <span className="hold-adv-label">
          <Access text={label} />
        </span>
      )}
      <div className="hold-adv-cells">
        <div className="hold-adv-row">{children}</div>
        {under}
      </div>
    </div>
  );
}

/** The fields an access letter goes to (Alt + letter), from the mockup `Avancee`. */
type Target =
  "text" | "places" | "content" | "case" | "wholeWords" | "regex" | "size" | "date" | "subfolders" | "inArchives" | "hidden" | "folders" | "clear";
const LETTERS: Readonly<Record<string, Target>> = {
  KeyR: "text",
  KeyD: "places",
  KeyC: "content",
  KeyA: "case",
  KeyM: "wholeWords",
  KeyX: "regex",
  KeyT: "size",
  KeyI: "date",
  KeyS: "subfolders",
  KeyH: "inArchives",
  KeyF: "hidden",
  KeyU: "folders",
  KeyE: "clear",
};
const CHECKS: readonly Target[] = ["case", "wholeWords", "regex", "subfolders", "inArchives", "hidden", "folders"];

/**
 * Alt F7's window, « Recherche avancée » (spec lot 5, Partie 2; mockup
 * `docs/mockups/lot-5/Avancee.dc.html`): 640 px, radius 16, on `--card`, over the veil.
 * Rechercher, Dans, Contenu and its three options, Taille, Modifié, the four options; « Effacer »,
 * « Annuler », « Rechercher » (Entrée). Alt + the underlined letter goes to each field and
 * ticks a box. The cursor starts in Rechercher, or in Contenu (Alt Maj F7). What cannot run is
 * Rust's to say: its line stays under « Dans » or « Contenu », and the window stays open.
 * @param props - `window`, the window as the snapshot gives it.
 * @returns The window.
 */
export function AdvancedSearch({ window: win }: { window: AdvancedWindow }) {
  const [f, setF] = useState<Fields>(() => fieldsOf(win.rule));
  const set = (patch: Partial<Fields>) => setF((old) => ({ ...old, ...patch }));
  const refs = useRef<Partial<Record<Target, HTMLInputElement | HTMLSelectElement | HTMLButtonElement | null>>>({});
  const ref = (target: Target) => (node: HTMLInputElement | HTMLSelectElement | HTMLButtonElement | null) => {
    refs.current[target] = node;
  };
  useLayoutEffect(() => {
    const first = refs.current[win.content ? "content" : "text"];
    first?.focus();
    if (first instanceof HTMLInputElement) first.select();
    // (once: the window opens with the cursor there)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const start = () => send("advanced_start", advancedStart(ruleOf(f)));
  const cancel = () => send("advanced_stop", advancedStop());
  const clear = () => {
    setF((old) => ({
      ...fieldsOf({
        text: "",
        places: { kind: "folders", paths: [] },
        content: null,
        size: null,
        modified: null,
        subfolders: true,
        inArchives: false,
        hidden: old.hidden,
        folders: true,
      }),
    }));
    refs.current.text?.focus();
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.altKey && !event.ctrlKey && !event.metaKey) {
      const target = LETTERS[event.code];
      if (target) {
        event.preventDefault();
        if (target === "clear") clear();
        else {
          refs.current[target]?.focus();
          if (CHECKS.includes(target)) setF((old) => ({ ...old, [target]: !old[target as keyof Fields] }));
        }
        return;
      }
    }
    modalKey(event, cancel, start);
  };
  const check = (target: Target & keyof Fields, label: string) => (
    <label className="hold-adv-check">
      <span className="hold-adv-box">
        <input
          ref={ref(target)}
          type="checkbox"
          checked={f[target] as boolean}
          onChange={(e) => set({ [target]: e.target.checked } as Partial<Fields>)}
        />
        <svg aria-hidden="true" width="10" height="10" viewBox="0 0 24 24">
          <path d="M5 12.5l4.5 4.5L19 7.5" />
        </svg>
      </span>
      <span>
        <Access text={label} />
      </span>
    </label>
  );
  return (
    <div className="hold-modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && e.preventDefault()}>
      <div role="dialog" aria-modal="true" aria-label="Recherche avancée" className="hold-modal hold-adv" onKeyDown={onKeyDown}>
        <div className="hold-modal-title">Recherche avancée</div>
        <Line
          label="&Rechercher"
          id="hold-adv-text"
          under={<span className="hold-adv-hint">Mots et jokers, comme Ctrl F. Vide : tous les fichiers.</span>}
        >
          <input
            id="hold-adv-text"
            ref={ref("text")}
            className="hold-adv-input is-mono"
            spellCheck={false}
            value={f.text}
            onChange={(e) => set({ text: e.target.value })}
          />
        </Line>
        <Line label="&Dans" id="hold-adv-places" under={win.placeError && <span className="hold-adv-error">{win.placeError}</span>}>
          <input
            id="hold-adv-places"
            ref={ref("places")}
            className="hold-adv-input is-mono"
            spellCheck={false}
            list="hold-adv-places-list"
            aria-invalid={win.placeError !== null}
            value={f.places}
            onChange={(e) => set({ places: e.target.value })}
          />
          <datalist id="hold-adv-places-list">
            <option value={INDEXED} />
          </datalist>
        </Line>
        <Line label="&Contenu" id="hold-adv-content" under={win.contentError && <span className="hold-adv-error">{win.contentError}</span>}>
          <input
            id="hold-adv-content"
            ref={ref("content")}
            className="hold-adv-input"
            spellCheck={false}
            aria-invalid={win.contentError !== null}
            value={f.content}
            onChange={(e) => set({ content: e.target.value })}
          />
        </Line>
        <Line label="" under={<span className="hold-adv-hint">L'encodage est reconnu seul : UTF-8, UTF-16, page de code de Windows.</span>}>
          {check("case", "Respecter la c&asse")}
          {check("wholeWords", "&Mots entiers")}
          {check("regex", "E&xpression régulière")}
        </Line>
        <Line label="&Taille" id="hold-adv-size">
          <select
            id="hold-adv-size"
            ref={ref("size")}
            className="hold-adv-select is-kind"
            value={f.size}
            onChange={(e) => set({ size: e.target.value as Fields["size"] })}
          >
            <option value="any">Toute taille</option>
            <option value="over">Plus de</option>
            <option value="under">Moins de</option>
          </select>
          {f.size !== "any" && (
            <>
              <input
                aria-label="Taille"
                className="hold-adv-input is-mono is-count"
                inputMode="numeric"
                value={f.sizeCount}
                onChange={(e) => set({ sizeCount: e.target.value })}
              />
              <select
                aria-label="Unité"
                className="hold-adv-select is-unit"
                value={f.sizeUnit}
                onChange={(e) => set({ sizeUnit: e.target.value as SizeUnit })}
              >
                {UNITS.map((u) => (
                  <option key={u} value={u}>
                    {u}
                  </option>
                ))}
              </select>
            </>
          )}
        </Line>
        <Line label="Mod&ifié" id="hold-adv-date">
          <select
            id="hold-adv-date"
            ref={ref("date")}
            className="hold-adv-select is-kind"
            value={f.date}
            onChange={(e) => set({ date: e.target.value as Fields["date"] })}
          >
            <option value="any">Toute date</option>
            <option value="since">Depuis</option>
            <option value="last">Ces derniers</option>
          </select>
          {f.date === "since" && (
            <input
              aria-label="Depuis le"
              type="date"
              className="hold-adv-input is-mono is-day"
              value={f.since}
              onChange={(e) => set({ since: e.target.value })}
            />
          )}
          {f.date === "last" && (
            <>
              <input
                aria-label="Nombre"
                className="hold-adv-input is-mono is-count"
                inputMode="numeric"
                value={f.lastCount}
                onChange={(e) => set({ lastCount: e.target.value })}
              />
              <select
                aria-label="Jours ou mois"
                className="hold-adv-select is-unit is-wide"
                value={f.lastUnit}
                onChange={(e) => set({ lastUnit: e.target.value as Fields["lastUnit"] })}
              >
                <option value="days">jours</option>
                <option value="months">mois</option>
              </select>
            </>
          )}
        </Line>
        <Line label="Options">
          {check("subfolders", "&Sous-dossiers")}
          {check("inArchives", "Dans les arc&hives")}
          {check("hidden", "&Fichiers cachés et système")}
          {check("folders", "Dossiers a&ussi")}
        </Line>
        <div className="hold-modal-buttons">
          <button ref={ref("clear")} type="button" className="hold-modal-button is-quiet is-left" onClick={clear}>
            <Access text="&Effacer" />
          </button>
          <button type="button" className="hold-modal-button" onClick={cancel}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-primary" onClick={start}>
            Rechercher
          </button>
        </div>
      </div>
    </div>
  );
}
