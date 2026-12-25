import { useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";

/**
 * Buttons for one choice among two to four (mockup `Parametres.dc.html`, `seg`): the chosen one raised.
 * @param props - `label`, the row's label for screen readers; `options`, each value and its text; `value`, the chosen
 * one; `onPick`, called with a value other than the chosen one; `disabled`, nothing can be picked.
 * @returns The radio group.
 */
export function Segmented<T extends string | number>({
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
  const ref = useRef<HTMLSpanElement>(null);
  const column = useColumnWhenTooWide(ref);
  return (
    <span ref={ref} role="radiogroup" aria-label={label} className="hold-set-seg" data-column={column || undefined}>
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
 * Whether a choice is wider than its place, its options side by side (spec 0.8.1, « Le choix en colonne »): then they
 * go one under the other, in the same frame. Only such a choice does, not the others (review-qa C6); its width is the
 * one measured last in a row, the place's is followed as it is resized (the window, Taille de l'interface).
 * @param ref - The choice's frame.
 * @returns `true` while it does not fit (and where nothing is laid out, as in tests, `false`).
 */
function useColumnWhenTooWide(ref: RefObject<HTMLElement | null>): boolean {
  const [column, setColumn] = useState(false);
  const rowWidth = useRef(0);
  useLayoutEffect(() => {
    const seg = ref.current;
    const place = seg?.parentElement;
    if (!seg || !place || typeof ResizeObserver !== "function") return;
    const read = () => {
      if (!seg.hasAttribute("data-column")) rowWidth.current = seg.scrollWidth;
      const room = place.clientWidth;
      if (room > 0) setColumn(rowWidth.current > room);
    };
    read();
    const observer = new ResizeObserver(read);
    observer.observe(place);
    return () => observer.disconnect();
  }, [ref]);
  return column;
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
  /** A count after the text, in secondary ink (Raccourcis' categories, « Tout 131 »). */
  count?: number;
}

/**
 * A drop-down list (mockup `select`, open as `Liste.dc.html`): closed, its value and a chevron; open, Hold's menu
 * (`.hold-menu`) under it, a coral tick after the chosen entry. ↑ ↓ move, Entrée or a click picks, Échap closes it
 * without closing the window.
 * @param props - `label`, the row's label; `choices`; `value`; `width`, the mockup's, or none for the text's own;
 * `onPick`; `disabled`; `className`, the box's place.
 * @returns The list.
 */
export function Select<T extends string>({
  label,
  choices,
  value,
  width,
  onPick,
  disabled = false,
  className,
}: {
  label: string;
  choices: readonly Choice<T>[];
  value: T;
  width?: number;
  onPick: (value: T) => void;
  disabled?: boolean;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [hot, setHot] = useState(0);
  // a list open when the control is greyed (settings.json broken meanwhile) closes: nothing can be picked any more
  if (open && disabled) setOpen(false);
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
    <span
      className={className ? `hold-set-select-wrap ${className}` : "hold-set-select-wrap"}
      style={width === undefined ? undefined : { flexBasis: `${width}px` }}
      onKeyDown={onKey}
    >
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
        {chosen?.count !== undefined && <span className="hold-set-count">{chosen.count}</span>}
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
              {c.count !== undefined && <span className="hold-set-count">{c.count}</span>}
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
