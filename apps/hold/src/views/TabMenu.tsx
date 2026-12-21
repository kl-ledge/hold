import { useEffect, useRef } from "react";
import { intents } from "../lib/ipc";
import { useKey } from "../lib/keys";
import { send } from "../lib/send";
import type { TabTitle } from "../lib/snapshot";

/**
 * A tab's menu, opened by a right click on it: « Verrouiller l'onglet » or « Déverrouiller
 * l'onglet », then « Fermer l'onglet », greyed on a locked tab (with why) and on the only tab
 * left. The only menu of lot 1. Escape,
 * a click elsewhere or a choice closes it; ↑ and ↓ move between its items.
 * @param props - `tab` (the tab), `only` (it is the pane's only tab), `left` (its place in the
 * pane, in pixels), `onClose`.
 * @returns The menu.
 */
export function TabMenu({ tab, only, left, onClose }: { tab: TabTitle; only: boolean; left: number; onClose: () => void }) {
  const closeKey = useKey("tabClose");
  const closable = !tab.locked && !only;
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
    else if (event.key !== "Enter" && event.key !== " " && event.key !== "Tab") return;
    if (event.key !== "Enter" && event.key !== " ") event.preventDefault();
  };
  return (
    <div ref={ref} role="menu" aria-label={`Onglet ${tab.title}`} className="hold-menu" style={{ left: `${left}px` }} onKeyDown={onKeyDown}>
      <button
        type="button"
        role="menuitem"
        className="hold-menu-item"
        onClick={() => {
          send("tab_lock", intents.tabLock(tab.id));
          onClose();
        }}
      >
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
          <rect x="5" y="11" width="14" height="10" rx="2" />
          <path d={tab.locked ? "M8 11V7a4 4 0 0 1 7.5-2" : "M8 11V7a4 4 0 0 1 8 0v4"} />
        </svg>
        {tab.locked ? "Déverrouiller l'onglet" : "Verrouiller l'onglet"}
      </button>
      <button
        type="button"
        role="menuitem"
        className="hold-menu-item hold-menu-plain"
        aria-disabled={!closable}
        title={tab.locked ? "Un onglet verrouillé ne se ferme pas" : undefined}
        onClick={() => {
          if (!closable) return;
          send("tab_close", intents.tabClose(tab.id));
          onClose();
        }}
      >
        Fermer l'onglet{closeKey && <span className="hold-menu-key">{closeKey}</span>}
      </button>
    </div>
  );
}
