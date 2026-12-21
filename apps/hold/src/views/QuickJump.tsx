/**
 * The quick jump's badge, at the bottom left of its pane above the list (Ctrl Alt lettre, or a
 * letter with `letters: "quickJump"`): « Saut rapide » in secondary ink, then the text typed in
 * Geist Mono and a caret line. The keys are the window's (`lib/keyboard.ts`); Rust moves the
 * cursor.
 * @param props - `text`, the text typed.
 * @returns The badge.
 */
export function QuickJump({ text }: { text: string }) {
  return (
    <div role="status" aria-label="Saut rapide" className="hold-jump">
      <span className="hold-jump-label">Saut rapide</span>
      <span className="hold-jump-text">{text}</span>
      <span aria-hidden="true" className="hold-jump-caret" />
    </div>
  );
}
