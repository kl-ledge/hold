import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";

/** One line of a `Combo`'s list: `value` is what `onPick` gives, `detail` stands after `text` (`mono`: in Geist Mono), `icon` before. */
export interface ComboOption {
  value: string;
  text: string;
  detail?: string;
  mono?: boolean;
  icon?: ReactNode;
}

/**
 * A text field that suggests: what is typed is free, the list under it is what the caller gives for that text. It opens
 * on a click, on typing and on ↓ ↑, which then go through it; Entrée or a click picks; Échap, Tab and leaving the field
 * close it without picking.
 * @param props - `label`, its name; `text`, what it shows; `options`; `selected`, the value active as the list opens and
 * as the text changes (`null`: none, Entrée keeps the text); `placeholder`; `disabled`; `refused`; `clearLabel`, the
 * cross's name; `note`, under the options; `describedBy`, the id of the hint or refusal under the field; `icon`, in the
 * field, before the text; `whole`, the list opens with the text selected, so typing replaces it; `fieldRef`, set to the
 * field; `onText`, what is typed; `onPick`; `onClear`, the cross is there with it; `onLeave`, the keyboard left the field;
 * `onEnter`, an Entrée that picks nothing, the list closed or without an active option; `onEscape`, Échap, the list open or
 * not: it is then never the page's.
 * @returns The field and its list.
 */
export function Combo({
  label,
  text,
  options,
  selected,
  placeholder,
  disabled,
  refused,
  clearLabel,
  note,
  describedBy,
  icon,
  whole,
  fieldRef: given,
  onText,
  onPick,
  onClear,
  onLeave,
  onEnter,
  onEscape,
}: {
  label: string;
  text: string;
  options: readonly ComboOption[];
  selected: string | null;
  placeholder?: string;
  disabled: boolean;
  refused?: boolean;
  clearLabel?: string;
  note?: string;
  describedBy?: string;
  icon?: ReactNode;
  whole?: boolean;
  fieldRef?: RefObject<HTMLInputElement | null>;
  onText: (text: string) => void;
  onPick: (value: string) => void;
  onClear?: () => void;
  onLeave?: () => void;
  onEnter?: (() => void) | undefined;
  onEscape?: (() => void) | undefined;
}) {
  const [open, setOpen] = useState(false);
  // the option the keyboard or the mouse went to; `null`: `selected`'s
  const [hot, setHot] = useState<number | null>(null);
  if (open && disabled) setOpen(false);
  const boxRef = useRef<HTMLSpanElement>(null);
  const own = useRef<HTMLInputElement>(null);
  const fieldRef = given ?? own;
  const menuRef = useRef<HTMLDivElement>(null);
  const id = useId();
  const shown = open && !disabled && (options.length > 0 || Boolean(note));
  const active = hot !== null && hot < options.length ? hot : options.findIndex((o) => o.value === selected);

  useEffect(() => {
    if (!shown) return;
    // (the page scrolls: the list in sight)
    menuRef.current?.scrollIntoView?.({ block: "nearest" });
    const away = (e: MouseEvent) => !boxRef.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [shown]);
  useEffect(() => {
    if (shown) menuRef.current?.querySelector("[data-hot]")?.scrollIntoView?.({ block: "nearest" });
  }, [shown, active]);

  const show = () => {
    if (open || disabled) return;
    setHot(null);
    setOpen(true);
    if (whole) fieldRef.current?.select();
  };
  const pick = (value: string) => {
    setOpen(false);
    fieldRef.current?.focus();
    onPick(value);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!shown) return show();
      const down = e.key === "ArrowDown";
      if (options.length) setHot(active < 0 && !down ? options.length - 1 : (active + (down ? 1 : -1) + options.length) % options.length);
    } else if (e.key === "Enter" && (shown || onEnter)) {
      e.preventDefault();
      const option = shown ? options[active] : undefined;
      if (option) return pick(option.value);
      setOpen(false);
      // (not one held since a button that gave the field the keyboard)
      if (!e.repeat) onEnter?.();
    } else if (e.key === "Escape" && (shown || onEscape)) {
      // (taken: the page does not leave)
      e.preventDefault();
      setOpen(false);
      onEscape?.();
    } else if (e.key === "Tab") setOpen(false);
  };

  return (
    <span
      ref={boxRef}
      className="hold-combo"
      onBlur={(e) => {
        if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
        setOpen(false);
        onLeave?.();
      }}
    >
      {icon && <span className="hold-combo-icon">{icon}</span>}
      <input
        ref={fieldRef}
        className="hold-set-input hold-conn-input"
        role="combobox"
        aria-label={label}
        aria-expanded={shown}
        aria-controls={shown ? `${id}l` : undefined}
        aria-activedescendant={shown && active >= 0 ? `${id}${active}` : undefined}
        aria-autocomplete="list"
        aria-invalid={refused || undefined}
        aria-describedby={describedBy}
        autoComplete="off"
        spellCheck={false}
        data-wrong={refused || undefined}
        data-clear={onClear ? true : undefined}
        data-icon={icon ? true : undefined}
        placeholder={placeholder}
        value={text}
        disabled={disabled}
        onClick={show}
        onKeyDown={onKey}
        onChange={(e) => {
          setHot(null);
          setOpen(true);
          onText(e.target.value);
        }}
      />
      {onClear && !disabled && (
        <button
          type="button"
          className="hold-combo-clear"
          aria-label={clearLabel}
          title={clearLabel}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            fieldRef.current?.focus();
            onClear();
          }}
        >
          ×
        </button>
      )}
      {shown && (
        // (a press in the list keeps the field's focus: it is picked before the field is left)
        <div ref={menuRef} className="hold-menu hold-set-menu hold-combo-menu" onMouseDown={(e) => e.preventDefault()}>
          <div role="listbox" id={`${id}l`} aria-label={label}>
            {options.map((o, i) => (
              <div
                key={o.value}
                id={`${id}${i}`}
                role="option"
                aria-selected={o.value === selected}
                className="hold-menu-item hold-set-option"
                data-hot={i === active || undefined}
                // (not `mouseenter`: a line that typing brings under a still mouse would be the one Entrée takes)
                onMouseMove={() => setHot(i)}
                onClick={() => pick(o.value)}
              >
                {o.icon}
                <span className="hold-set-option-text">{o.text}</span>
                {o.detail !== undefined && <span className={o.mono ? "hold-via-address" : "hold-combo-detail"}>{o.detail}</span>}
              </div>
            ))}
          </div>
          {note && <p className="hold-combo-note">{note}</p>}
        </div>
      )}
    </span>
  );
}
