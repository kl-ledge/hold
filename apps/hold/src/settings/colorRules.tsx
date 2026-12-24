import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import {
  ATTRIBUTE_LETTERS,
  ATTRIBUTE_NAMES,
  cleanMasks,
  COLOR_ATTRIBUTES,
  firstRule,
  isHexColor,
  isValidRule,
  previewSamples,
  proposedName,
  readableColor,
  RULE_SWATCHES,
  shadowText,
  useWornTheme,
} from "../lib/fileColors";
import type { ColorAttribute, ColorRule, ColorRules } from "../lib/snapshot";
import { Segmented, Swatches } from "./controls";
import { GripDots } from "./favorites";
import type { ChangeDetail } from "./footer";
import type { SectionContext } from "./sections";

/**
 * The rules once one moved before or after another; `null` when nothing would change.
 * @param rules - The rules.
 * @param from - The rule moved.
 * @param to - The rule it falls next to.
 * @param after - It falls after `to`, else before.
 * @returns The new list, or `null`.
 */
export function moveRule(rules: readonly ColorRule[], from: number, to: number, after: boolean): ColorRule[] | null {
  if (from === to || !rules[from] || !rules[to]) return null;
  const rest = rules.filter((_, i) => i !== from);
  const at = rest.indexOf(rules[to]) + (after ? 1 : 0);
  const next = [...rest.slice(0, at), rules[from], ...rest.slice(at)];
  return next.every((r, i) => r === rules[i]) ? null : next;
}

/** The dialog open: a new rule, or the rule at `at`. */
type Editing = { at: number } | { at: null };

/**
 * Affichage › Couleurs des fichiers, under the switch (mockup `affichage.png`): the rules in order, each with its
 * colour, its masks or name, and its name or attribute; dragged by its row or moved with Alt ↑ ↓; a click picks one,
 * a double click or Entrée opens it. « Ajouter une règle » and « Modifier… » open the dialog.
 * @param props - `ctx`.
 * @returns The list and its buttons, and the dialog when open.
 */
export function ColorRulesList({ ctx }: { ctx: SectionContext }) {
  const value = ctx.settings.values.display.colorRules;
  const { rules } = value;
  const [picked, setPicked] = useState(0);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [drag, setDrag] = useState<{ from: number; over: number | null; after: boolean } | null>(null);
  const theme = useWornTheme();
  const chosen = Math.min(picked, rules.length - 1);
  const send = (next: ColorRules, rule: ChangeDetail["rule"]) => {
    if (ctx.locked) return;
    ctx.note({ rule });
    // (only valid rules go: any other makes the back refuse the whole change)
    ctx.apply({ key: "colorRules", value: { enabled: next.enabled, rules: next.rules.filter(isValidRule) } });
  };
  const move = (from: number, to: number, after: boolean) => {
    const next = moveRule(rules, from, to, after);
    if (!next) return;
    setPicked(next.indexOf(rules[from]!));
    send({ ...value, rules: next }, { kind: "moved", name: rules[from]!.name || proposedName(rules[from]!) });
  };
  const onKeyDown = (e: KeyboardEvent, i: number) => {
    if (e.key === "Enter") {
      e.preventDefault();
      setEditing({ at: i });
    } else if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      const to = e.key === "ArrowUp" ? i - 1 : i + 1;
      move(i, to, e.key === "ArrowDown");
    }
  };
  return (
    <>
      {rules.length === 0 && <p className="hold-set-empty">Aucune règle pour l’instant.</p>}
      {rules.length > 0 && (
        <div className="hold-set-list hold-set-colors" role="listbox" aria-label="Règles de couleur">
          {rules.map((rule, i) => (
            <div
              key={`${i}:${rule.name}:${rule.masks ?? rule.attribute}`}
              role="option"
              tabIndex={0}
              aria-selected={i === chosen}
              className="hold-set-item"
              data-drop={drag?.over === i ? (drag.after ? "after" : "before") : undefined}
              draggable={!ctx.locked}
              onClick={() => setPicked(i)}
              onDoubleClick={() => setEditing({ at: i })}
              onKeyDown={(e) => onKeyDown(e, i)}
              onDragStart={(e) => {
                e.dataTransfer.effectAllowed = "move";
                setDrag({ from: i, over: null, after: false });
              }}
              onDragOver={(e) => {
                if (!drag) return;
                e.preventDefault();
                const box = e.currentTarget.getBoundingClientRect();
                const after = e.clientY > box.top + box.height / 2;
                if (drag.over !== i || drag.after !== after) setDrag({ ...drag, over: i, after });
              }}
              onDragEnd={() => setDrag(null)}
              onDrop={(e) => {
                e.preventDefault();
                if (drag?.over != null) move(drag.from, drag.over, drag.after);
                setDrag(null);
              }}
            >
              <GripDots />
              <span aria-hidden="true" className="hold-set-rule-dot" style={{ background: readableColor(rule.color, theme) }} />
              <span className="hold-set-item-a" data-mono style={{ flexBasis: 260 }}>
                {rule.attribute ? rule.name || proposedName(rule) : rule.masks}
              </span>
              <span className="hold-set-item-b">{rule.attribute ? `Attribut ${ATTRIBUTE_LETTERS[rule.attribute]}` : rule.name}</span>
            </div>
          ))}
        </div>
      )}
      <div className="hold-set-list-buttons">
        <button type="button" className="hold-set-button" disabled={ctx.locked} onClick={() => setEditing({ at: null })}>
          Ajouter une règle
        </button>
        <button type="button" className="hold-set-button" disabled={ctx.locked || rules.length === 0} onClick={() => setEditing({ at: chosen })}>
          Modifier…
        </button>
      </div>
      {editing && (
        <RuleDialog
          rules={rules}
          at={editing.at}
          theme={theme}
          onCancel={() => setEditing(null)}
          onSave={(rule) => {
            const next = editing.at === null ? [...rules, rule] : rules.map((r, i) => (i === editing.at ? rule : r));
            setEditing(null);
            if (editing.at === null) setPicked(next.length - 1);
            send({ ...value, rules: next }, { kind: editing.at === null ? "added" : "changed", name: rule.name });
          }}
          onRemove={() => {
            const at = editing.at;
            setEditing(null);
            if (at === null) return;
            send({ ...value, rules: rules.filter((_, i) => i !== at) }, { kind: "removed", name: rules[at]!.name || proposedName(rules[at]!) });
          }}
        />
      )}
    </>
  );
}

/**
 * A rule's dialog (mockups `Couleur.dc.html`, `CouleurClair.dc.html`, `CouleurAttribut.dc.html`): Nom (proposed from
 * the masks or the attribute while not changed), Par masque · Par attribut, the masks or the attribute, the colour (eight
 * swatches and a hexadecimal field), the preview in a pane. Enregistrer stays grey while the masks are empty or the
 * code is not `#RRGGBB`. Échap or Annuler closes it with nothing changed; Supprimer la règle asks nothing.
 * @param props - `rules`; `at`, the rule's place, `null` for a new one; `theme`; `onCancel`; `onSave`; `onRemove`.
 * @returns The dialog, over the window.
 */
export function RuleDialog({
  rules,
  at,
  theme,
  onCancel,
  onSave,
  onRemove,
}: {
  rules: readonly ColorRule[];
  at: number | null;
  theme: "light" | "dark";
  onCancel: () => void;
  onSave: (rule: ColorRule) => void;
  onRemove: () => void;
}) {
  const old = at === null ? undefined : rules[at];
  const [byAttribute, setByAttribute] = useState(old?.attribute !== undefined);
  const [masks, setMasks] = useState(old?.masks ?? "");
  const [attribute, setAttribute] = useState<ColorAttribute>(old?.attribute ?? "hidden");
  const [color, setColor] = useState(old?.color ?? RULE_SWATCHES[0]!.value);
  const [hex, setHex] = useState((old?.color ?? RULE_SWATCHES[0]!.value).toUpperCase());
  // (a new rule's name follows its masks or attribute until it is changed; a rule's own name is kept)
  const [name, setName] = useState<string | null>(old ? old.name : null);
  const dialogRef = useRef<HTMLDivElement>(null);
  const firstRef = useRef<HTMLInputElement>(null);
  useEffect(() => firstRef.current?.focus(), []);

  const kind = byAttribute ? { attribute } : { masks: cleanMasks(masks) };
  const shownName = name ?? proposedName(kind);
  const rule: ColorRule = { name: shownName.trim() || proposedName(kind), ...kind, color };
  const hexOk = isHexColor(hex);
  const ready = hexOk && isValidRule(rule);
  const place = at ?? rules.length;
  const all = at === null ? [...rules, rule] : rules.map((r, i) => (i === at ? rule : r));
  const shadow = shadowText(rules, place, kind);
  const adjusted = theme === "light" && readableColor(color, theme).toLowerCase() !== color.toLowerCase();
  const title = old ? `Modifier la règle « ${old.name || proposedName(old)} »` : "Nouvelle règle de couleur";

  const onKeyDown = (e: KeyboardEvent) => {
    // the dialog keeps the keyboard: Échap closes it, not the window; the window's keys wait
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      onCancel();
    } else if (e.key === "Enter" && (e.target as HTMLElement).tagName === "INPUT" && ready) {
      e.preventDefault();
      onSave(rule);
    }
  };
  const root = document.querySelector(".hold-settings") ?? document.body;
  return createPortal(
    <div className="hold-set-veil">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        ref={dialogRef}
        className="hold-set-dialog hold-set-rule"
        style={{ width: 600 }}
        onKeyDown={onKeyDown}
      >
        <div className="hold-set-dialog-head">
          <span className="hold-set-dialog-title">{title}</span>
          <span className="hold-set-dialog-text">
            Le nom des fichiers visés prend cette couleur ; le fond, le curseur et les fichiers marqués gardent l’accent.
          </span>
        </div>
        {/* (one body: under 560 px of height it alone scrolls, between the head and the buttons; settings.css) */}
        <div className="hold-set-dialog-body">
          <div className="hold-set-rule-form">
            <span className="hold-set-rule-label">Nom</span>
            <div className="hold-set-rule-cell">
              <input
                ref={firstRef}
                className="hold-set-input"
                style={{ width: 260 }}
                aria-label="Nom"
                value={shownName}
                spellCheck={false}
                onChange={(e) => setName(e.target.value)}
              />
              {name === null && old === undefined && (
                <span className="hold-set-hint">
                  {byAttribute ? "Proposé d’après l’attribut ; modifiable." : "Proposé d’après les masques ; modifiable."}
                </span>
              )}
            </div>
            <span className="hold-set-rule-label">Fichiers</span>
            <div className="hold-set-rule-cell">
              <Segmented
                label="Fichiers"
                options={[
                  [0, "Par masque"],
                  [1, "Par attribut"],
                ]}
                value={byAttribute ? 1 : 0}
                onPick={(v) => setByAttribute(v === 1)}
              />
            </div>
            {byAttribute ? (
              <>
                <span className="hold-set-rule-label">Attribut</span>
                <div className="hold-set-rule-cell">
                  <Segmented
                    label="Attribut"
                    options={COLOR_ATTRIBUTES.map((a) => [a, ATTRIBUTE_NAMES[a]] as const)}
                    value={attribute}
                    onPick={setAttribute}
                  />
                  {shadow && (
                    <span className="hold-set-hint" data-warn>
                      {shadow}
                    </span>
                  )}
                </div>
              </>
            ) : (
              <>
                <span className="hold-set-rule-label">Masques</span>
                <div className="hold-set-rule-cell">
                  <input
                    className="hold-set-input"
                    data-mono
                    style={{ width: "100%" }}
                    aria-label="Masques"
                    value={masks}
                    spellCheck={false}
                    onChange={(e) => setMasks(e.target.value)}
                  />
                  <span className="hold-set-hint">
                    Séparés par des espaces ; * et ? comme dans Total Commander. Un masque sans point (Makefile) vise un nom entier.
                  </span>
                  {shadow && (
                    <span className="hold-set-hint" data-warn>
                      {shadow}
                    </span>
                  )}
                </div>
              </>
            )}
            <span className="hold-set-rule-label">Couleur</span>
            <div className="hold-set-rule-cell">
              <div className="hold-set-controls">
                <Swatches
                  label="Couleur"
                  swatches={RULE_SWATCHES.map((s) => ({ ...s, color: readableColor(s.value, theme) }))}
                  value={RULE_SWATCHES.find((s) => s.value.toLowerCase() === color.toLowerCase())?.value ?? ""}
                  onPick={(v) => {
                    setColor(v);
                    setHex(v.toUpperCase());
                  }}
                />
                <input
                  className="hold-set-input"
                  data-mono
                  data-wrong={!hexOk || undefined}
                  style={{ flexBasis: 96 }}
                  aria-label="Code de la couleur"
                  aria-invalid={!hexOk}
                  value={hex}
                  spellCheck={false}
                  onChange={(e) => {
                    setHex(e.target.value);
                    if (isHexColor(e.target.value.trim())) setColor(e.target.value.trim());
                  }}
                />
              </div>
              {adjusted && <span className="hold-set-hint">Ajustée au thème clair pour rester lisible.</span>}
            </div>
          </div>
          <div className="hold-set-preview" role="group" aria-label="Aperçu dans un volet">
            <div className="hold-set-preview-cap">Aperçu dans un volet</div>
            {previewSamples(kind).map((s) => {
              const won = firstRule(all, s);
              const tint = won === null ? undefined : readableColor(all[won]!.color, theme);
              return (
                <div key={`${s.name}.${s.ext}`} className="hold-set-preview-row">
                  <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
                    <path d="M6 3h8l4 4v14H6z" />
                    <path d="M14 3v4h4" />
                  </svg>
                  <span className="hold-set-preview-name" style={tint ? { color: tint } : undefined}>
                    {s.name}
                  </span>
                  <span className="hold-set-preview-ext">{s.ext}</span>
                  <span className="hold-set-preview-size">{s.size}</span>
                </div>
              );
            })}
          </div>
        </div>
        <div className="hold-set-dialog-foot">
          {old ? (
            <button type="button" className="hold-set-dialog-button hold-set-rule-remove" onClick={onRemove}>
              Supprimer la règle
            </button>
          ) : (
            <span className="hold-set-dialog-note">La règle s’ajoute à la fin de la liste.</span>
          )}
          <span className="hold-set-rule-gap" />
          <button type="button" className="hold-set-dialog-button" onClick={onCancel}>
            Annuler
          </button>
          <button type="button" className="hold-set-dialog-button" data-primary disabled={!ready} onClick={() => onSave(rule)}>
            {old ? "Enregistrer" : "Ajouter"}
          </button>
        </div>
      </div>
    </div>,
    root,
  );
}
