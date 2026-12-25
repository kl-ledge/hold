import { open as openFolder } from "@tauri-apps/plugin-dialog";
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefCallback } from "react";
import { advancedStart, advancedStop } from "../lib/ipc";
import { send } from "../lib/send";
import type { Advanced, AdvancedWindow, DateRule, PlaceChoice, SizeRule } from "../lib/snapshot";
import { keepFocus, modalKey } from "./modalKeys";

/** « Dans » set to all the indexed drives: the name alone, through the index. */
export const INDEXED = "Tous les lecteurs indexés";
/** The units of « Taille », by 1024. */
const UNITS = ["o", "Ko", "Mo", "Go"] as const;
type SizeUnit = (typeof UNITS)[number];
/** The refusals the window writes itself (spec lot 5, Partie 2; `search/messages.rs`). */
export const SIZE_INVALID = "Taille invalide : écrivez un nombre, par exemple 1,5.";
export const DATE_INVALID = "Date invalide : choisissez une date.";
export const COUNT_INVALID = "Nombre invalide : écrivez un nombre de jours ou de mois.";

/**
 * A number as typed: digits, a decimal comma or point (« 1,5 »).
 * @param text - The field.
 * @returns The number, or `null`.
 */
export function numberOf(text: string): number | null {
  const t = text.trim();
  return /^\d+([.,]\d+)?$/.test(t) ? Number(t.replace(",", ".")) : null;
}

/** The largest `count` Rust's `DateRule::Last` holds (a `u32`). */
const U32_MAX = 4_294_967_295;

/**
 * A count of « Ces derniers »: a whole number above 0, a `u32`, and not so many days or months that
 * it goes back before 1970 (Rust's `since_ms` would not be above 0).
 * @param text - The field.
 * @param unit - Days or months.
 * @param now - Now, in Unix milliseconds.
 * @returns The count, or `null`.
 */
export function countOf(text: string, unit: "days" | "months", now = Date.now()): number | null {
  const t = text.trim();
  if (!/^\d+$/.test(t)) return null;
  const n = Number(t);
  if (n < 1 || n > U32_MAX) return null;
  const back = new Date(now);
  if (unit === "days") back.setTime(now - n * 86_400_000);
  else back.setMonth(back.getMonth() - n);
  return back.getTime() > 0 ? n : null;
}

/**
 * The bytes of « Taille »: its number times its unit, whole, and no more than a number carries
 * exactly to Rust's `u64` (2^53 − 1, 8 Po). A number that rounds to 0 byte (« 0,0001 o ») is no
 * size, nor « Moins de 0 » that nothing passes.
 * @param count - The field.
 * @param unit - Its unit.
 * @param kind - « Plus de » or « Moins de ».
 * @returns The bytes, or `null`.
 */
function bytesOf(count: string, unit: SizeUnit, kind: "over" | "under"): number | null {
  const n = numberOf(count);
  if (n === null) return null;
  const bytes = Math.round(n * 1024 ** UNITS.indexOf(unit));
  if (bytes === 0 && (n > 0 || kind === "under")) return null;
  return bytes <= Number.MAX_SAFE_INTEGER ? bytes : null;
}

/**
 * The day of « Depuis », at 0:00 in the local calendar: a real date of years 1 to 9999 (the year
 * set as is: `new Date(50, 0, 1)` would be 1950).
 * @param text - The field, `2026-12-01`.
 * @returns Unix milliseconds, or `null`.
 */
function dayMs(text: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const day = new Date(2000, 0, 1);
  day.setFullYear(y, mo - 1, d);
  return y >= 1 && day.getFullYear() === y && day.getMonth() === mo - 1 && day.getDate() === d ? day.getTime() : null;
}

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
 * A size in bytes as the window shows it: the largest unit it fills with at most two decimals
 * (« 1,5 » Go as typed, not 1536 Mo).
 * @param bytes - The size.
 * @returns The count and its unit.
 */
function sizeFields(bytes: number): [string, SizeUnit] {
  for (let n = UNITS.length - 1; n > 0; n--) {
    // (1,1 Go is not a whole number of hundredths in binary: rounded, it must give the bytes back)
    const count = Math.round((bytes / 1024 ** n) * 100) / 100;
    if (count >= 1 && Math.round(count * 1024 ** n) === bytes) return [String(count).replace(".", ","), UNITS[n]!];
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
  return `${String(d.getFullYear()).padStart(4, "0")}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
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
 * The rule of the fields (checked first by `refusals`). A size or a date without a number is no rule; the places are split on
 * `;` (Rust says « Choisissez où chercher. » when none is left).
 * @param f - The fields.
 * @returns The rule sent with « Rechercher ».
 */
export function ruleOf(f: Fields): Advanced {
  const bytes = f.size === "any" ? null : bytesOf(f.sizeCount, f.sizeUnit, f.size);
  const size: SizeRule | null = f.size !== "any" && bytes !== null ? { kind: f.size, bytes } : null;
  const lastCount = countOf(f.lastCount, f.lastUnit);
  const since = dayMs(f.since);
  const modified: DateRule | null =
    f.date === "since" && since !== null
      ? { kind: "since", ms: since }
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
 * What the window refuses itself, before anything goes to Rust: a size that is no number or too
 * large, « Depuis » without its day, « Ces derniers » empty, at 0 or going back before 1970.
 * @param f - The fields.
 * @param now - Now, in Unix milliseconds.
 * @returns The lines under « Taille » and « Modifié », or `null`.
 */
export function refusals(f: Fields, now = Date.now()): { size: string | null; date: string | null } {
  return {
    size: f.size !== "any" && bytesOf(f.sizeCount, f.sizeUnit, f.size) === null ? SIZE_INVALID : null,
    date:
      f.date === "since" && dayMs(f.since) === null
        ? DATE_INVALID
        : f.date === "last" && countOf(f.lastCount, f.lastUnit, now) === null
          ? COUNT_INVALID
          : null,
  };
}

/**
 * A field with its list under it (▾, or ↓ in the field): ↑ ↓ go through it, the active line kept in
 * sight, Entrée or a click takes a line, Échap or a key typed closes it. The list has the keys while
 * it is open.
 * @param props - The field's `id`, `value`, `onChange`, `inputRef`; `items`, the lines; `label`,
 * the list's name; `invalid`, the field's error.
 * @returns The field and its list.
 */
function Combo({
  id,
  value,
  onChange,
  inputRef,
  items,
  label,
  invalid,
}: {
  id: string;
  value: string;
  onChange: (text: string) => void;
  inputRef: RefCallback<HTMLInputElement>;
  items: readonly Pick<PlaceChoice, "text" | "note">[];
  label: string;
  invalid: boolean;
}) {
  const [at, setAt] = useState<number | null>(null);
  const field = useRef<HTMLInputElement | null>(null);
  const option = (n: number) => `${id}-option-${n}`;
  useEffect(() => {
    if (at !== null) document.getElementById(option(at))?.scrollIntoView?.({ block: "nearest" });
    // (the id is the field's, fixed)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at]);
  const take = (n: number) => {
    // (the list may have grown shorter while open)
    const item = items[n];
    if (item) onChange(item.text);
    setAt(null);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || items.length === 0) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      setAt((old) => (old === null ? 0 : Math.min(items.length - 1, Math.max(0, old + step))));
    } else if (at !== null && event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      take(at);
    } else if (at !== null && event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      setAt(null);
    }
  };
  // (a press on a text of the window leaves the focus here: the list closes all the same)
  const open = at !== null;
  useEffect(() => {
    if (!open) return;
    const close = (event: MouseEvent) => {
      if (!field.current?.parentElement?.contains(event.target as Node)) setAt(null);
    };
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);
  return (
    <span className="hold-adv-combo">
      <input
        id={id}
        ref={(node) => {
          field.current = node;
          inputRef(node);
        }}
        role="combobox"
        aria-expanded={at !== null}
        aria-controls={at !== null ? `${id}-list` : undefined}
        aria-activedescendant={at !== null && at < items.length ? option(at) : undefined}
        className="hold-adv-input is-mono"
        spellCheck={false}
        autoComplete="off"
        aria-invalid={invalid}
        value={value}
        onChange={(e) => {
          setAt(null);
          onChange(e.target.value);
        }}
        onKeyDown={onKeyDown}
        onBlur={() => setAt(null)}
      />
      {items.length > 0 && (
        <button
          type="button"
          tabIndex={-1}
          aria-label={label}
          className="hold-adv-chevron"
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            field.current?.focus();
            setAt((old) => (old === null ? 0 : null));
          }}
        >
          <Chevron />
        </button>
      )}
      {at !== null && (
        <span role="listbox" id={`${id}-list`} aria-label={label} className="hold-adv-list">
          {items.map((item, n) => (
            <span
              key={`${n}:${item.text}`}
              id={option(n)}
              role="option"
              aria-selected={n === at}
              className={`hold-adv-option${n === at ? " is-active" : ""}`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => take(n)}
            >
              <span className="hold-adv-option-text">{item.text}</span>
              {item.note && <span className="hold-adv-option-note">{item.note}</span>}
            </span>
          ))}
        </span>
      )}
    </span>
  );
}

/** The mockup's chevron, 10 px, in the second ink. */
function Chevron() {
  return (
    <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10" className="hold-adv-chevron-icon">
      <path d="M2 3.5l3 3 3-3" />
    </svg>
  );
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

/** The fields an access letter goes to (Alt + letter), from the mockup `Avancee`; the numbers a refusal goes back to. */
type Target =
  | "text"
  | "places"
  | "browse"
  | "content"
  | "case"
  | "wholeWords"
  | "regex"
  | "size"
  | "date"
  | "subfolders"
  | "inArchives"
  | "hidden"
  | "folders"
  | "clear"
  | "sizeCount"
  | "since"
  | "lastCount";
const LETTERS: Readonly<Record<string, Target>> = {
  KeyR: "text",
  KeyD: "places",
  KeyP: "browse",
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
 * « Dans » and « Rechercher » have their lists (`places`, `names`); « Parcourir… » asks Windows for
 * a folder. A size or a date the window cannot send is refused under its line, and Tab stays in
 * the window.
 * « Effacer » puts back in « Dans » the folder Rust gives (`home`).
 * @param props - `window`, the window as the snapshot gives it.
 * @returns The window.
 */
export function AdvancedSearch({ window: win }: { window: AdvancedWindow }) {
  const [f, setF] = useState<Fields>(() => fieldsOf(win.rule));
  // the lines the window writes itself, until the line they refuse changes
  const [refused, setRefused] = useState<{ size: string | null; date: string | null }>({ size: null, date: null });
  const set = (patch: Partial<Fields>) => {
    setF((old) => ({ ...old, ...patch }));
    const keys = Object.keys(patch);
    if (keys.some((k) => k.startsWith("size"))) setRefused((old) => ({ ...old, size: null }));
    if (keys.some((k) => ["date", "since", "lastCount", "lastUnit"].includes(k))) setRefused((old) => ({ ...old, date: null }));
  };
  // « Effacer » silences Rust's lines too, until the next « Rechercher » asks it again
  const [quiet, setQuiet] = useState(false);
  const placeError = quiet ? null : win.placeError;
  const contentError = quiet ? null : win.contentError;
  const dateError = quiet ? null : win.dateError;
  const dialog = useRef<HTMLDivElement>(null);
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
  const start = () => {
    const no = refusals(f);
    setRefused(no);
    if (no.size || no.date) {
      // the field at fault: the number, or the day
      refs.current[no.size ? "sizeCount" : f.date === "since" ? "since" : "lastCount"]?.focus();
      return;
    }
    setQuiet(false);
    send("advanced_start", advancedStart(ruleOf(f)));
  };
  // Windows' folder picker, in the first folder of the field; Annuler changes nothing
  const browse = () => {
    const first = f.places.split(";")[0]!.trim();
    const from = first !== "" && first !== INDEXED ? { defaultPath: first } : {};
    openFolder({ directory: true, ...from }).then(
      (picked) => {
        if (typeof picked === "string") set({ places: picked });
        refs.current.places?.focus();
      },
      (error: unknown) => console.error("Parcourir…", error),
    );
  };
  const cancel = () => send("advanced_stop", advancedStop());
  const clear = () => {
    setRefused({ size: null, date: null });
    setQuiet(true);
    setF((old) => ({
      ...fieldsOf({
        text: "",
        places: { kind: "folders", paths: win.home === "" ? [] : [win.home] },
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
  const onKeyDown = (event: KeyboardEvent) => {
    // Tab and Maj Tab go round the window
    if (event.key === "Tab" && !event.altKey && !event.ctrlKey && dialog.current) {
      const stops = [...dialog.current.querySelectorAll<HTMLElement>("input, select, button:not([tabindex='-1'])")];
      const at = stops.indexOf(document.activeElement as HTMLElement);
      const next = event.shiftKey ? (at <= 0 ? stops.length - 1 : at - 1) : at === stops.length - 1 ? 0 : at + 1;
      event.preventDefault();
      stops[next]?.focus();
      return;
    }
    if (event.altKey && !event.ctrlKey && !event.metaKey) {
      const target = LETTERS[event.code];
      if (target) {
        event.preventDefault();
        if (target === "clear") clear();
        else if (target === "browse") browse();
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
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-label="Recherche avancée"
        tabIndex={-1}
        className="hold-modal hold-adv"
        onKeyDown={onKeyDown}
      >
        <div className="hold-modal-title">Recherche avancée</div>
        <Line
          label="&Rechercher"
          id="hold-adv-text"
          under={<span className="hold-adv-hint">Mots et jokers, comme Ctrl F. Vide : tous les fichiers.</span>}
        >
          <Combo
            id="hold-adv-text"
            inputRef={ref("text")}
            value={f.text}
            onChange={(text) => set({ text })}
            items={win.names.map((text) => ({ text, note: null }))}
            label="Derniers noms cherchés"
            invalid={false}
          />
        </Line>
        <Line label="&Dans" id="hold-adv-places" under={placeError && <span className="hold-adv-error">{placeError}</span>}>
          <Combo
            id="hold-adv-places"
            inputRef={ref("places")}
            value={f.places}
            onChange={(places) => set({ places })}
            items={win.places}
            label="Où chercher"
            invalid={placeError !== null}
          />
          <button ref={ref("browse")} type="button" className="hold-modal-button hold-adv-browse" onClick={browse}>
            <Access text="&Parcourir…" />
          </button>
        </Line>
        <Line label="&Contenu" id="hold-adv-content" under={contentError && <span className="hold-adv-error">{contentError}</span>}>
          <input
            id="hold-adv-content"
            ref={ref("content")}
            className="hold-adv-input"
            spellCheck={false}
            aria-invalid={contentError !== null}
            value={f.content}
            onChange={(e) => set({ content: e.target.value })}
          />
        </Line>
        <Line label="" under={<span className="hold-adv-hint">L'encodage est reconnu seul : UTF-8, UTF-16, page de code de Windows.</span>}>
          {check("case", "Respecter la c&asse")}
          {check("wholeWords", "&Mots entiers")}
          {check("regex", "E&xpression régulière")}
        </Line>
        <Line label="&Taille" id="hold-adv-size" under={refused.size && <span className="hold-adv-error">{refused.size}</span>}>
          <span className="hold-adv-pick is-kind">
            <select
              id="hold-adv-size"
              ref={ref("size")}
              className="hold-adv-select"
              value={f.size}
              onChange={(e) => set({ size: e.target.value as Fields["size"] })}
            >
              <option value="any">Toute taille</option>
              <option value="over">Plus de</option>
              <option value="under">Moins de</option>
            </select>
            <Chevron />
          </span>
          {f.size !== "any" && (
            <>
              <input
                ref={ref("sizeCount")}
                aria-label="Taille"
                aria-invalid={refused.size !== null}
                className="hold-adv-input is-mono is-count"
                inputMode="decimal"
                value={f.sizeCount}
                onChange={(e) => set({ sizeCount: e.target.value })}
              />
              <span className="hold-adv-pick is-unit">
                <select
                  aria-label="Unité"
                  className="hold-adv-select"
                  value={f.sizeUnit}
                  onChange={(e) => set({ sizeUnit: e.target.value as SizeUnit })}
                >
                  {UNITS.map((u) => (
                    <option key={u} value={u}>
                      {u}
                    </option>
                  ))}
                </select>
                <Chevron />
              </span>
            </>
          )}
        </Line>
        <Line
          label="Mod&ifié"
          id="hold-adv-date"
          under={(refused.date ?? dateError) && <span className="hold-adv-error">{refused.date ?? dateError}</span>}
        >
          <span className="hold-adv-pick is-kind">
            <select
              id="hold-adv-date"
              ref={ref("date")}
              className="hold-adv-select"
              value={f.date}
              onChange={(e) => set({ date: e.target.value as Fields["date"] })}
            >
              <option value="any">Toute date</option>
              <option value="since">Depuis</option>
              <option value="last">Ces derniers</option>
            </select>
            <Chevron />
          </span>
          {f.date === "since" && (
            <input
              ref={ref("since")}
              aria-label="Depuis le"
              aria-invalid={refused.date !== null}
              type="date"
              className="hold-adv-input is-mono is-day"
              value={f.since}
              onChange={(e) => set({ since: e.target.value })}
            />
          )}
          {f.date === "last" && (
            <>
              <input
                ref={ref("lastCount")}
                aria-label="Nombre"
                aria-invalid={(refused.date ?? dateError) !== null}
                className="hold-adv-input is-mono is-count"
                inputMode="numeric"
                value={f.lastCount}
                onChange={(e) => set({ lastCount: e.target.value })}
              />
              <span className="hold-adv-pick is-unit is-wide">
                <select
                  aria-label="Jours ou mois"
                  className="hold-adv-select"
                  value={f.lastUnit}
                  onChange={(e) => set({ lastUnit: e.target.value as Fields["lastUnit"] })}
                >
                  <option value="days">jours</option>
                  <option value="months">mois</option>
                </select>
                <Chevron />
              </span>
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
