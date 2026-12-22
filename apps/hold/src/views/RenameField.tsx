import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { renameCancel, renameCommit } from "../lib/ipc";
import { send } from "../lib/send";
import type { RenameView, TabId } from "../lib/snapshot";

/**
 * The rename field in the list (Maj F6, spec « Maj F5 dupliquer, Maj F6 renommer »): over the
 * name of the cursor's row, filled with the whole name, the stem selected (a folder's whole
 * name), in the list's font on `--at-well` with a coral edge. Entrée renames, Tab renames and
 * goes on with the next row, Échap or a press anywhere else leaves the name as it was. A name
 * refused (`rename.refusal`) shows in a bubble under the field, which stays open with what was
 * typed. A press in it never reaches the row (the cursor stays).
 * @param props - `tab`, the tab whose row it is; `rename`, the snapshot's.
 * @returns The field and its bubble.
 */
export function RenameField({ tab, rename }: { tab: TabId; rename: RenameView }) {
  const [text, setText] = useState(rename.value);
  const field = useRef<HTMLInputElement>(null);
  const [from, to] = rename.select;
  useLayoutEffect(() => {
    field.current?.focus();
    field.current?.setSelectionRange(from, to);
    // (once, as the field opens)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // a press outside the field cancels
  useEffect(() => {
    const away = (event: MouseEvent) => {
      if (event.target instanceof Node && field.current?.parentElement?.contains(event.target)) return;
      send("rename_cancel", renameCancel(tab));
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [tab]);
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.ctrlKey || event.altKey) return;
    if (event.key === "Enter" || (event.key === "Tab" && !event.shiftKey)) {
      event.preventDefault();
      event.stopPropagation();
      send("rename_commit", renameCommit(tab, text, event.key === "Tab"));
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      send("rename_cancel", renameCancel(tab));
    }
  };
  return (
    <span className="hold-rename-place" onMouseDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
      <input
        ref={field}
        aria-label="Nouveau nom"
        className="hold-rename"
        value={text}
        spellCheck={false}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={onKeyDown}
      />
      {rename.refusal !== null && (
        <span role="alert" className="hold-rename-refusal">
          {rename.refusal}
        </span>
      )}
    </span>
  );
}
