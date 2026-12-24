import { useEffect, useRef, type ReactNode, type RefObject } from "react";

/**
 * The command history « COMMANDES », over the command line: the commands run, the most recent
 * first and focused. ↑ ↓ then Entrée, or a click, puts a command back in the line; Échap or a
 * click elsewhere closes it.
 * @param props - `commands`, `onPick` (a command chosen), `onClose`.
 * @returns The list.
 */
function CommandHistory({ commands, onPick, onClose }: { commands: readonly string[]; onPick: (command: string) => void; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const onKeyDown = (event: React.KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") onClose();
    else if (event.key === "ArrowDown") items[(at + 1) % items.length]?.focus();
    else if (event.key === "ArrowUp") items[(at + items.length - 1) % items.length]?.focus();
    else if (event.key === "Enter") {
      const command = commands[at];
      if (command !== undefined) onPick(command);
    } else if (event.key !== "Tab") return;
    event.preventDefault();
  };
  return (
    <div ref={ref} role="menu" aria-label="Commandes" className="hold-menu hold-cmd-history" onKeyDown={onKeyDown}>
      <div className="hold-menu-title">COMMANDES</div>
      {commands.map((command, i) => (
        <button key={i} type="button" role="menuitem" tabIndex={-1} className="hold-menu-item hold-cmd-history-item" onClick={() => onPick(command)}>
          {command}
        </button>
      ))}
    </div>
  );
}

/**
 * The command line, under the panes and of their width: the prompt (the active pane's folder and
 * `>`) in secondary ink, then the field, its edge coral when it holds text. What is typed stays
 * in the view until Entrée, Tab or a command of the history; the keyboard rules are
 * `handleKey`'s (`lib/keyboard.ts`). `history` opens « COMMANDES » over it.
 * @param props - `prompt`; `value` and `onChange`, the line's text; `fieldRef`, its field;
 * `history`, the commands to show or `null`; `onPick`, a command chosen there; `onHistoryClose`; `status`, the active
 * pane's status line drawn at its right when the window is low.
 * @returns The line.
 */
export function CommandLine({
  prompt,
  value,
  onChange,
  fieldRef,
  history,
  onPick,
  onHistoryClose,
  status,
}: {
  prompt: string;
  value: string;
  onChange: (text: string) => void;
  fieldRef: RefObject<HTMLInputElement | null>;
  history: readonly string[] | null;
  onPick: (command: string) => void;
  onHistoryClose: () => void;
  /** The active pane's status line, under 480 px of height (spec 0.8.1): what is typed cuts it, then hides it. */
  status?: ReactNode;
}) {
  return (
    <div className="hold-cmdline-place">
      <div className={`hold-cmdline${value ? " has-text" : ""}`}>
        <label className="hold-cmdline-field">
          <span className="hold-cmdline-prompt">{prompt}</span>
          <input
            ref={fieldRef}
            aria-label="Ligne de commande"
            value={value}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => onChange(event.target.value)}
          />
        </label>
        {/* (out of the field's label, which a screen reader would read again at each change; what is typed comes
            first: it cuts the status line by its end, then sends it out of view, hold.css) */}
        {status}
      </div>
      {history && <CommandHistory commands={history} onPick={onPick} onClose={onHistoryClose} />}
    </div>
  );
}
