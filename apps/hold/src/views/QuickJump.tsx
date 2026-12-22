/** The badge's two modes: the cursor goes to the first name that starts with the text, or the list shows only the names that contain it. */
export type JumpMode = "jump" | "filter";

/** The badge's label in each mode. */
const LABELS: Readonly<Record<JumpMode, string>> = { jump: "Saut rapide", filter: "Filtre" };

/**
 * The badge of the quick jump and the quick filter, at the bottom left of its pane above the
 * list: « Saut rapide » (Ctrl Alt lettre, or a letter with `letters: "quickJump"`) or « Filtre »
 * (Ctrl S) in secondary ink, then the text typed in Geist Mono and a caret line. The keys are the
 * window's (`lib/keyboard.ts`); Rust moves the cursor and filters the list.
 * @param props - `text`, the text typed; `mode`, « Saut rapide » by default.
 * @returns The badge.
 */
export function QuickJump({ text, mode = "jump" }: { text: string; mode?: JumpMode }) {
  const label = LABELS[mode];
  return (
    <div role="status" aria-label={label} className="hold-jump">
      <span className="hold-jump-label">{label}</span>
      <span className="hold-jump-text">{text}</span>
      <span aria-hidden="true" className="hold-jump-caret" />
    </div>
  );
}
