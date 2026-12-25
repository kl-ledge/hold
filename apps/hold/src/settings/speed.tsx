import { useEffect, useRef, useState } from "react";
import { Segmented } from "./controls";
import type { SectionContext } from "./sections";

/** The last limit of the session, offered again when « Limitée » is picked after « Sans limite ». */
let lastLimit: number | null = null;

/** The limit « Limitée » offers when the session had none (design-ux, from the validated mockup). */
const FIRST_LIMIT = 20;

/**
 * A limit typed in the Mo/s field: digits only, 1 to 10 000 (spec, « Compléments pour les PR 6 à 12 »).
 * @param text - What is typed.
 * @returns The limit, or `null` when it is not one.
 */
export function limitOf(text: string): number | null {
  if (!/^\d+$/.test(text.trim())) return null;
  const n = Number(text.trim());
  return n >= 1 && n <= 10000 ? n : null;
}

/**
 * Vitesse (mockup `Copies`): « Sans limite » or « Limitée » and its Mo/s. Under « Sans limite » the field is empty and
 * does nothing; « Limitée » sends the last limit of the session (else 20) and puts the focus in the field. A field
 * empty, at 0 or above 10 000 turns red and saves nothing, without a message.
 * @param props - `ctx`.
 * @returns The controls.
 */
export function Speed({ ctx }: { ctx: SectionContext }) {
  const limit = ctx.settings.values.copies.speedLimit;
  if (limit !== null) lastLimit = limit;
  const [text, setText] = useState(limit === null ? "" : String(limit));
  const [wrong, setWrong] = useState(false);
  const [was, setWas] = useState(limit);
  if (was !== limit) {
    setWas(limit);
    setText(limit === null ? "" : String(limit));
    setWrong(false);
  }
  const field = useRef<HTMLInputElement>(null);
  const [focus, setFocus] = useState(false);
  useEffect(() => {
    if (!focus) return;
    field.current?.focus();
    field.current?.select();
    setFocus(false);
  }, [focus, limit]);
  const limited = limit !== null;
  const pick = (mode: "none" | "limited") => {
    if (mode === "none") return ctx.apply({ key: "speedLimit", value: null });
    const n = lastLimit ?? FIRST_LIMIT;
    setText(String(n));
    setFocus(true);
    ctx.apply({ key: "speedLimit", value: n });
  };
  const commit = () => {
    const n = limitOf(text);
    setWrong(n === null);
    if (n !== null && n !== limit) ctx.apply({ key: "speedLimit", value: n });
  };
  return (
    <>
      <Segmented
        label="Vitesse"
        options={[
          ["none", "Sans limite"],
          ["limited", "Limitée"],
        ]}
        value={limited ? "limited" : "none"}
        disabled={ctx.locked}
        onPick={pick}
      />
      <input
        ref={field}
        className="hold-set-input"
        data-mono
        data-wrong={wrong || undefined}
        aria-label="Mo/s"
        aria-invalid={wrong || undefined}
        inputMode="numeric"
        style={{ flexBasis: 120 }}
        value={limited ? text : ""}
        disabled={ctx.locked || !limited}
        onChange={(e) => {
          setText(e.target.value.replace(/\D/g, ""));
          setWrong(false);
        }}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commit();
          }
        }}
      />
      <span className="hold-set-note">Mo/s</span>
    </>
  );
}
