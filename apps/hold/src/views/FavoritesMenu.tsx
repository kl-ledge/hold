import { type RefObject, useEffect, useRef, useState } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { FavoriteView, TabView } from "../lib/snapshot";

/**
 * A name with its letter underlined.
 * @param props - `name`; `at`, the letter's index among its characters, or `null`.
 * @returns The name.
 */
function Accel({ name, at }: { name: string; at: number | null }) {
  const chars = Array.from(name);
  if (at === null || at >= chars.length) return <>{name}</>;
  return (
    <>
      {chars.slice(0, at).join("")}
      <u>{chars[at]}</u>
      {chars.slice(at + 1).join("")}
    </>
  );
}

/** A folder, filled for a favourite, drawn for a group alone (the ochre folder). */
const FOLDER = "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";

/** Whether a key closes the menu: Ctrl D, without AltGr. */
const ctrlD = (event: KeyboardEvent) => event.ctrlKey && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "d";

/**
 * The favourites menu of a pane, under its star (Ctrl D, or a click on the star): « FAVORIS »;
 * « Ajouter le dossier courant », or « Retirer des favoris » when the folder is a favourite; a
 * line; then the favourites and the groups, each group's submenu of 220 px opening on its right,
 * on as many levels as the tree has. A row: its folder (filled for a favourite, drawn for a group
 * alone), its name with its letter underlined, a check on the pane's folder, its drive, a chevron
 * for a submenu. ↑ ↓ move; → opens a submenu; ← or Échap go back up a level, Échap on the first
 * closes; Entrée or a letter chooses (`a` adds, `r` removes); Ctrl D closes. A click opens a
 * favourite, and opens or closes a group's submenu; a row both folder and group opens its folder
 * on a click and its submenu with → or under the mouse. A favourite opens in the pane's active
 * tab (a locked tab opens it in a new tab).
 * @param props - `favorites` (the tree), `tab` (the pane's active tab), `pane` (its index, for
 * the checks), `name` (« Volet gauche », « Volet droit »), `left` (its place in the pane, in
 * pixels), `anchor` (the star: a click there is the star's), `closes` (whether a key is the
 * menu's own, Ctrl D by default), `onClose`.
 * @returns The menu.
 */
export function FavoritesMenu({
  favorites,
  tab,
  pane,
  name,
  left,
  anchor,
  closes = ctrlD,
  onClose,
}: {
  favorites: readonly FavoriteView[];
  tab: TabView;
  pane: number;
  name: string;
  left: number;
  anchor?: RefObject<HTMLElement | null>;
  closes?: ((event: KeyboardEvent) => boolean) | undefined;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  // the row of each level open, the last one with the keyboard; on the first level, row 0 is
  // « Ajouter » or « Retirer » and the favourites follow
  const [stack, setStack] = useState<number[]>([0]);
  // the last row's submenu shows without the keyboard (the mouse over it, a click on a group)
  const [peek, setPeek] = useState(false);

  useEffect(() => {
    const away = (event: MouseEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return onClose();
      if (ref.current?.contains(target) || anchor?.current?.contains(target)) return;
      onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [anchor, onClose]);
  useEffect(() => {
    const at = stack.length - 1;
    ref.current?.querySelector<HTMLElement>(`[data-at="${at}-${stack[at]}"]`)?.focus();
  }, [stack]);

  /** The rows of level `level`, as far as the stack goes. */
  const rowsOf = (level: number): readonly FavoriteView[] => {
    let rows: readonly FavoriteView[] = favorites;
    for (let l = 0; l < level; l++) rows = (l === 0 ? rows[stack[0]! - 1] : rows[stack[l]!])?.items ?? [];
    return rows;
  };
  const nodeAt = (level: number, row: number): FavoriteView | undefined => (level === 0 ? favorites[row - 1] : rowsOf(level)[row]);
  const sizeOf = (level: number) => rowsOf(level).length + (level === 0 ? 1 : 0);
  const expanded = (level: number, row: number) => stack[level] === row && nodeAt(level, row)?.items != null && (level < stack.length - 1 || peek);

  const toggleHere = () => {
    send(tab.favorite ? "favorite_remove" : "favorite_add", tab.favorite ? intents.favoriteRemove(tab.id) : intents.favoriteAdd(tab.id));
    onClose();
  };
  const choose = (level: number, row: number, byKey: boolean) => {
    if (level === 0 && row === 0) return toggleHere();
    const node = nodeAt(level, row);
    if (!node) return;
    if (node.path !== null) {
      send("favorite_open", intents.favoriteOpen(tab.id, node.path));
      onClose();
    } else if (node.items) {
      const upTo = stack.slice(0, level);
      if (byKey) {
        setStack([...upTo, row, 0]);
        setPeek(false);
      } else if (expanded(level, row)) {
        setStack([...upTo, row]);
        setPeek(false);
      } else {
        setStack([...upTo, row]);
        setPeek(true);
      }
    }
  };
  const hover = (level: number, row: number) => {
    setStack([...stack.slice(0, level), row]);
    setPeek(nodeAt(level, row)?.items != null);
  };
  const focusOn = (level: number, row: number) => {
    // (the keyboard's own focus, or a row focused otherwise: the stack follows)
    if (stack.length !== level + 1 || stack[level] !== row) {
      setStack([...stack.slice(0, level), row]);
      setPeek(false);
    }
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    event.preventDefault();
    if (closes(event.nativeEvent)) return onClose();
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const level = stack.length - 1;
    const row = stack[level]!;
    const size = sizeOf(level);
    const up = stack.slice(0, level);
    switch (event.key) {
      case "Escape":
        if (level === 0) return onClose();
        setStack(up);
        setPeek(false);
        return;
      case "ArrowLeft":
        if (level > 0) {
          setStack(up);
          setPeek(false);
        }
        return;
      case "ArrowDown":
        setStack([...up, (row + 1) % size]);
        setPeek(false);
        return;
      case "ArrowUp":
        setStack([...up, (row + size - 1) % size]);
        setPeek(false);
        return;
      case "ArrowRight":
        if (nodeAt(level, row)?.items != null) {
          setStack([...stack, 0]);
          setPeek(false);
        }
        return;
      case "Enter":
        return choose(level, row, true);
    }
    if (Array.from(event.key).length !== 1) return;
    const letter = event.key.toLowerCase();
    if (level === 0 && letter === (tab.favorite ? "r" : "a")) return toggleHere();
    const rows = rowsOf(level);
    const at = rows.findIndex((f) => f.accel !== null && Array.from(f.name)[f.accel]?.toLowerCase() === letter);
    if (at >= 0) choose(level, at + (level === 0 ? 1 : 0), true);
  };

  const level = (rows: readonly FavoriteView[], depth: number) =>
    rows.map((f, i) => {
      const row = i + (depth === 0 ? 1 : 0);
      const open = expanded(depth, row);
      return (
        <div key={i} className="hold-fav-place">
          <button
            type="button"
            role="menuitem"
            tabIndex={-1}
            data-at={`${depth}-${row}`}
            className={`hold-menu-item hold-fav${open ? " is-open" : ""}`}
            title={f.tip}
            aria-haspopup={f.items ? "menu" : undefined}
            aria-expanded={f.items ? open : undefined}
            onClick={() => choose(depth, row, false)}
            onMouseEnter={() => hover(depth, row)}
            onFocus={() => focusOn(depth, row)}
          >
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" className={`hold-fav-icon${f.path === null ? " is-group" : ""}`}>
              <path d={FOLDER} />
            </svg>
            <span className="hold-fav-name">
              <Accel name={f.name} at={f.accel} />
            </span>
            {f.panes.includes(pane) && (
              <svg role="img" aria-label="Dossier du volet" width="14" height="14" viewBox="0 0 24 24" className="hold-fav-check">
                <path d="M5 12.5l4.5 4.5L19 7.5" />
              </svg>
            )}
            {f.drive && <span className="hold-fav-drive">{f.drive}</span>}
            {f.items && (
              <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" className="hold-fav-chevron">
                <path d="M9 6l6 6-6 6" />
              </svg>
            )}
          </button>
          {open && f.items && (
            <div role="menu" aria-label={f.name} className="hold-menu hold-fav-sub">
              {level(f.items, depth + 1)}
            </div>
          )}
        </div>
      );
    });

  const here = tab.crumbs[tab.crumbs.length - 1]?.name ?? tab.path;
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={`Favoris, ${name}`}
      className="hold-menu hold-favorites"
      style={{ left: `${left}px` }}
      onKeyDown={onKeyDown}
    >
      <div className="hold-menu-title">FAVORIS</div>
      <button
        type="button"
        role="menuitem"
        tabIndex={-1}
        data-at="0-0"
        className="hold-menu-item hold-fav"
        title={tab.favorite ? `Retirer ${tab.path} des favoris` : `Ajouter ${tab.path} aux favoris`}
        onClick={toggleHere}
        onMouseEnter={() => hover(0, 0)}
        onFocus={() => focusOn(0, 0)}
      >
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
          <path d={tab.favorite ? "M5 12h14" : "M12 5v14M5 12h14"} />
        </svg>
        <span className="hold-fav-name">
          {tab.favorite ? (
            <>
              <u>R</u>etirer des favoris
            </>
          ) : (
            <>
              <u>A</u>jouter le dossier courant
            </>
          )}
        </span>
        <span className="hold-fav-here">{here}</span>
      </button>
      {favorites.length > 0 && <div role="separator" className="hold-menu-sep" />}
      {level(favorites, 0)}
    </div>
  );
}
