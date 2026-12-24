import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";

/**
 * Buttons for one choice among two to four (mockup `Parametres.dc.html`, `seg`): the chosen one raised.
 * @param props - `label`, the row's label for screen readers; `options`, each value and its text; `value`, the chosen
 * one; `onPick`, called with a value other than the chosen one; `disabled`, nothing can be picked.
 * @returns The radio group.
 */
export function Segmented<T extends string>({
  label,
  options,
  value,
  onPick,
  disabled = false,
}: {
  label: string;
  options: readonly (readonly [T, string])[];
  value: T;
  onPick: (value: T) => void;
  disabled?: boolean;
}) {
  return (
    <span role="radiogroup" aria-label={label} className="hold-set-seg">
      {options.map(([v, text]) => (
        <button
          key={v}
          type="button"
          role="radio"
          aria-checked={v === value}
          disabled={disabled}
          className="hold-set-seg-option"
          onClick={() => v !== value && onPick(v)}
        >
          {text}
        </button>
      ))}
    </span>
  );
}

/**
 * The switch for yes or no (mockup `toggle`).
 * @param props - `label`, the row's label for screen readers; `on`, its state; `onFlip`, called with the other state.
 * @returns The switch.
 */
export function Toggle({ label, on, onFlip, disabled = false }: { label: string; on: boolean; onFlip: (on: boolean) => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={on}
      disabled={disabled}
      className="hold-set-toggle"
      onClick={() => onFlip(!on)}
    >
      <span className="hold-set-toggle-knob" />
    </button>
  );
}

/**
 * A check box for a one-line option (mockup `check`).
 * @param props - `text`, the option; `on`, ticked; `onFlip`, called with the other state.
 * @returns The box and its text.
 */
export function Check({ text, on, onFlip, disabled = false }: { text: string; on: boolean; onFlip: (on: boolean) => void; disabled?: boolean }) {
  return (
    <button type="button" role="checkbox" aria-checked={on} disabled={disabled} className="hold-set-check" onClick={() => onFlip(!on)}>
      <span aria-hidden="true" className="hold-set-check-box">
        {on && (
          <svg width="11" height="11" viewBox="0 0 24 24">
            <path d="M5 12.5l4.5 4.5L19 7.5" />
          </svg>
        )}
      </span>
      {text}
    </button>
  );
}

/**
 * A plain button of a row (mockup `button`: Effacer, Parcourir…).
 * @param props - `children`, its text; `onClick`; `disabled`, greyed.
 * @returns The button.
 */
export function RowButton({ children, onClick, disabled = false }: { children: ReactNode; onClick: () => void; disabled?: boolean }) {
  return (
    <button type="button" className="hold-set-button" disabled={disabled} onClick={onClick}>
      {children}
    </button>
  );
}

/** One of the accent swatches. */
export interface Swatch<T extends string> {
  value: T;
  /** Its name, the tooltip and the screen reader's. */
  name: string;
  /** `#rrggbb`. */
  color: string;
}

/**
 * The accent swatches (mockup `swatches`): the chosen one ringed.
 * @param props - `label`, the row's label; `swatches`; `value`, the chosen one; `onPick`; `disabled`, greyed (Berth's
 * accent wins).
 * @returns The radio group.
 */
export function Swatches<T extends string>({
  label,
  swatches,
  value,
  onPick,
  disabled = false,
}: {
  label: string;
  swatches: readonly Swatch<T>[];
  value: T;
  onPick: (value: T) => void;
  disabled?: boolean;
}) {
  return (
    <span role="radiogroup" aria-label={label} aria-disabled={disabled || undefined} className="hold-set-swatches">
      {swatches.map((s) => (
        <button
          key={s.value}
          type="button"
          role="radio"
          aria-checked={s.value === value}
          aria-label={s.name}
          title={s.name}
          disabled={disabled}
          className="hold-set-swatch"
          style={{ background: s.color }}
          onClick={() => s.value !== value && onPick(s.value)}
        />
      ))}
    </span>
  );
}

/** An entry of a drop-down list. */
export interface Choice<T extends string> {
  value: T;
  text: string;
  /** No longer on this PC: grey italics and « (introuvable) ». */
  missing?: boolean;
}

/**
 * A drop-down list (mockup `select`, open as `Liste.dc.html`): closed, its value and a chevron; open, Hold's menu
 * (`.hold-menu`) under it, a coral tick after the chosen entry. ↑ ↓ move, Entrée or a click picks, Échap closes it
 * without closing the window.
 * @param props - `label`, the row's label; `choices`; `value`; `width`, the mockup's; `onPick`; `disabled`.
 * @returns The list.
 */
export function Select<T extends string>({
  label,
  choices,
  value,
  width,
  onPick,
  disabled = false,
}: {
  label: string;
  choices: readonly Choice<T>[];
  value: T;
  width: number;
  onPick: (value: T) => void;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [hot, setHot] = useState(0);
  const boxRef = useRef<HTMLButtonElement>(null);
  const chosen = choices.find((c) => c.value === value);
  const close = () => {
    setOpen(false);
    boxRef.current?.focus();
  };
  const pick = (c: Choice<T>) => {
    close();
    if (c.value !== value) onPick(c.value);
  };
  const onKey = (e: KeyboardEvent<HTMLElement>) => {
    if (!open) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        setHot(
          Math.max(
            0,
            choices.findIndex((c) => c.value === value),
          ),
        );
        setOpen(true);
      }
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setHot((h) => (h + (e.key === "ArrowDown" ? 1 : -1) + choices.length) % choices.length);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      const c = choices[hot];
      if (c) pick(c);
    } else if (e.key === "Escape" || e.key === "Tab") {
      if (e.key === "Escape") e.preventDefault();
      setOpen(false);
    }
  };
  return (
    <span className="hold-set-select-wrap" style={{ flexBasis: `${width}px` }} onKeyDown={onKey}>
      <button
        ref={boxRef}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={label}
        disabled={disabled}
        className="hold-set-select"
        data-missing={chosen?.missing || undefined}
        onClick={() => {
          setHot(
            Math.max(
              0,
              choices.findIndex((c) => c.value === value),
            ),
          );
          setOpen(!open);
        }}
        onBlur={(e) => {
          if (!e.currentTarget.parentElement?.contains(e.relatedTarget as Node | null)) setOpen(false);
        }}
      >
        <span className="hold-set-select-text">{chosen ? choiceText(chosen) : ""}</span>
        <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
          <path d="M2 3.5l3 3 3-3" />
        </svg>
      </button>
      {open && (
        <div role="listbox" aria-label={label} className="hold-menu hold-set-menu">
          {choices.map((c, i) => (
            <div
              key={c.value}
              role="option"
              aria-selected={c.value === value}
              className="hold-menu-item hold-set-option"
              data-hot={i === hot || undefined}
              data-missing={c.missing || undefined}
              onMouseEnter={() => setHot(i)}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => pick(c)}
            >
              <span className="hold-set-option-text">{choiceText(c)}</span>
              {c.value === value && (
                <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
                  <path d="M5 12.5l4.5 4.5L19 7.5" />
                </svg>
              )}
            </div>
          ))}
        </div>
      )}
    </span>
  );
}

/**
 * An entry's text: « (introuvable) » after one no longer on this PC (validated by the owner).
 * @param choice - The entry.
 * @returns Its text.
 */
function choiceText(choice: Choice<string>): string {
  return choice.missing ? `${choice.text} (introuvable)` : choice.text;
}

/**
 * A drop-down list, closed (mockup `select`): its value and a chevron.
 * @param props - `label`, the row's label; `text`, what is chosen; `width`, the mockup's; `missing`, the choice is no
 * longer on this PC (« (introuvable) », in grey italics).
 * @returns The closed list.
 */
export function SelectBox({ label, text, width, missing = false }: { label: string; text: string; width: number; missing?: boolean }) {
  return (
    <button
      type="button"
      aria-haspopup="listbox"
      aria-label={label}
      className="hold-set-select"
      data-missing={missing || undefined}
      style={{ flexBasis: `${width}px` }}
    >
      <span className="hold-set-select-text">{missing ? `${text} (introuvable)` : text}</span>
      <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
        <path d="M2 3.5l3 3 3-3" />
      </svg>
    </button>
  );
}
