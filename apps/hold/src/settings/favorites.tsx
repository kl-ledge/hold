import { open as openFolder } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState, type DragEvent, type KeyboardEvent } from "react";
import type { FavoriteAddress, FavoriteEdit, FavoriteRow } from "../lib/snapshot";
import { RowButton } from "./controls";
import { favoritesText, rowAt } from "./footer";
import type { Row, SectionContext } from "./sections";

/** What Favoris reads and sends beyond the settings. */
export interface FavoritesContext {
  /** The row chosen, its card under the tree. */
  selected: FavoriteAddress | null;
  select: (at: FavoriteAddress | null) => void;
  /** The row whose name is a field (F2, « Nouveau groupe »). */
  editing: FavoriteAddress | null;
  setEditing: (at: FavoriteAddress | null) => void;
  /** Sends a change (`favorite_edit`). */
  edit: (edit: FavoriteEdit) => void;
  /** Suppr on a group that holds favourites: the window asks first. */
  askRemoveGroup: (row: FavoriteRow) => void;
}

/** A row of the tree as it shows: its depth and the list it is in. */
interface Line {
  row: FavoriteRow;
  depth: number;
  siblings: readonly FavoriteRow[];
}

/**
 * The tree's rows top to bottom, each group followed by its own.
 * @param rows - A list of the tree.
 * @param depth - Its depth.
 * @returns The lines.
 */
export function flatten(rows: readonly FavoriteRow[], depth = 0): Line[] {
  return rows.flatMap((row) => [{ row, depth, siblings: rows }, ...(row.items ? flatten(row.items, depth + 1) : [])]);
}

/**
 * How many favourites a group holds, its sub-groups' with them (design-ux, from the validated mockup).
 * @param rows - Its rows.
 * @returns The count.
 */
export function favoriteCount(rows: readonly FavoriteRow[]): number {
  return rows.reduce((n, r) => n + (r.items ? favoriteCount(r.items) : 1), 0);
}

const last = (at: FavoriteAddress) => at[at.length - 1] ?? 0;
const same = (a: FavoriteAddress | null, b: FavoriteAddress | null) => a !== null && b !== null && a.join("/") === b.join("/");

/**
 * Where Alt ↑, Alt ↓, Alt → or Alt ← moves a row (spec, « Favoris »): over the row above or under the row below in its
 * list, at the end of the group just above it, or out of its group just after it. Indexes are those of the list as
 * written (`move`).
 * @param line - The row and its list.
 * @param key - The arrow.
 * @returns The change, or `null` when it cannot go that way.
 */
export function moveOf(line: Line, key: string): FavoriteEdit | null {
  const { row, siblings } = line;
  const i = siblings.indexOf(row);
  const parent = row.at.slice(0, -1);
  if (key === "ArrowUp") {
    const above = siblings[i - 1];
    return above ? { op: "move", at: row.at, to: parent, index: last(above.at) } : null;
  }
  if (key === "ArrowDown") {
    const below = siblings[i + 1];
    return below ? { op: "move", at: row.at, to: parent, index: last(below.at) + 1 } : null;
  }
  if (key === "ArrowRight") {
    const above = siblings[i - 1];
    if (!above?.items) return null;
    const end = above.items[above.items.length - 1];
    return { op: "move", at: row.at, to: above.at, index: end ? last(end.at) + 1 : 0 };
  }
  if (key === "ArrowLeft") {
    if (parent.length === 0) return null;
    return { op: "move", at: row.at, to: parent.slice(0, -1), index: last(parent) + 1 };
  }
  return null;
}

/**
 * Where a row dropped on another goes: before it (top half), after it (bottom half), or into a group (its middle).
 * @param dragged - The row dragged.
 * @param target - The row under the pointer.
 * @param zone - Where on it.
 * @returns The change.
 */
export function dropOf(dragged: FavoriteAddress, target: FavoriteRow, zone: Zone): FavoriteEdit {
  if (zone === "into" && target.items) {
    const end = target.items[target.items.length - 1];
    return { op: "move", at: dragged, to: target.at, index: end ? last(end.at) + 1 : 0 };
  }
  return { op: "move", at: dragged, to: target.at.slice(0, -1), index: last(target.at) + (zone === "after" ? 1 : 0) };
}

type Zone = "before" | "after" | "into";

/**
 * Whether a move leaves the row where it is: into its own list, just before or just after itself.
 * @param edit - The move.
 * @returns It changes nothing.
 */
export function moveIsIdle(edit: FavoriteEdit): boolean {
  if (edit.op !== "move" || edit.at.slice(0, -1).join("/") !== edit.to.join("/")) return false;
  const here = last(edit.at);
  return edit.index === here || edit.index === here + 1;
}

/**
 * The row chosen once one is taken out: the one now in its place, else the last of its list, else its group.
 * @param rows - The tree now.
 * @param at - Where the row was.
 * @returns The address to choose, or `null` for none.
 */
export function afterRemoval(rows: readonly FavoriteRow[], at: FavoriteAddress): FavoriteAddress | null {
  if (rowAt(rows, at)) return at;
  const parent = at.slice(0, -1);
  const list = parent.length ? rowAt(rows, parent)?.items : rows;
  const end = list?.[list.length - 1];
  if (end) return end.at;
  return parent.length ? parent : null;
}

/**
 * The tree of Favoris (mockup `Favoris.dc.html`): favourites (yellow folder, name, path in Geist Mono, « introuvable »
 * when it is gone) and groups (chevron, name, how many favourites), 22 px deeper by level. ↑ ↓ choose, F2 renames,
 * Suppr takes out, Alt and an arrow moves the row; a row is dragged to its place or into a group. Its three buttons
 * under it.
 * @param props - `ctx`.
 * @returns The tree and its buttons.
 */
export function FavoritesTree({ ctx }: { ctx: SectionContext }) {
  const f = ctx.favorites;
  const lines = flatten(ctx.settings.favorites);
  const chosen = lines.find((l) => same(l.row.at, f.selected));
  const [drag, setDrag] = useState<{ at: FavoriteAddress; over: FavoriteAddress | null; zone: Zone } | null>(null);
  const locked = ctx.locked;

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (locked || f.editing || !lines.length) return;
    const i = chosen ? lines.indexOf(chosen) : -1;
    if (e.altKey && e.key.startsWith("Arrow")) {
      e.preventDefault();
      const move = chosen && moveOf(chosen, e.key);
      if (move) f.edit(move);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = lines[Math.min(lines.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
      if (next) f.select(next.row.at);
    } else if (e.key === "F2" && chosen) {
      e.preventDefault();
      f.setEditing(chosen.row.at);
    } else if (e.key === "Delete" && chosen) {
      e.preventDefault();
      if (chosen.row.items && favoriteCount(chosen.row.items) > 0) f.askRemoveGroup(chosen.row);
      else f.edit({ op: "remove", at: chosen.row.at });
    }
  };

  const onDragOver = (e: DragEvent<HTMLDivElement>, row: FavoriteRow) => {
    if (!drag) return;
    e.preventDefault();
    const box = e.currentTarget.getBoundingClientRect();
    const y = (e.clientY - box.top) / (box.height || 1);
    const zone: Zone = row.items && y > 0.25 && y < 0.75 ? "into" : y < 0.5 ? "before" : "after";
    if (!same(drag.over, row.at) || drag.zone !== zone) setDrag({ ...drag, over: row.at, zone });
  };

  const add = (after: FavoriteAddress | null) => {
    openFolder({ directory: true }).then(
      (picked) => {
        if (typeof picked === "string") f.edit({ op: "add", path: picked, after });
      },
      (error: unknown) => console.error("Ajouter un dossier…", error),
    );
  };

  const buttons = (
    <div className="hold-set-list-buttons">
      <RowButton disabled={locked} onClick={() => add(f.selected)}>
        Ajouter un dossier…
      </RowButton>
      <RowButton disabled={locked} onClick={() => f.edit({ op: "newGroup", after: f.selected, name: "Nouveau groupe" })}>
        Nouveau groupe
      </RowButton>
      <RowButton disabled={locked || !ctx.pane} onClick={() => ctx.pane && f.edit({ op: "add", path: ctx.pane, after: f.selected })}>
        Ajouter le dossier du volet
      </RowButton>
    </div>
  );
  if (!lines.length) {
    return (
      <>
        <p className="hold-set-empty">{"Aucun favori : l’étoile ou Ctrl\u00a0D en ajoutent."}</p>
        {buttons}
      </>
    );
  }
  return (
    <>
      <div
        role="tree"
        aria-label="Favoris"
        tabIndex={0}
        className="hold-set-list hold-set-tree"
        aria-activedescendant={chosen ? `fav-${chosen.row.at.join("-")}` : undefined}
        onKeyDown={onKeyDown}
      >
        {lines.map(({ row, depth }) => {
          const group = row.items !== null;
          const count = row.items ? favoriteCount(row.items) : 0;
          const over = drag && same(drag.over, row.at) ? drag.zone : undefined;
          return (
            <div
              key={row.at.join("/")}
              id={`fav-${row.at.join("-")}`}
              role="treeitem"
              aria-level={depth + 1}
              aria-selected={same(row.at, f.selected)}
              aria-label={row.name}
              className="hold-set-item"
              data-group={group || undefined}
              data-drop={over}
              style={{ paddingLeft: 10 + depth * 22 }}
              draggable={!locked && !same(row.at, f.editing)}
              onClick={() => f.select(row.at)}
              onDoubleClick={() => !locked && f.setEditing(row.at)}
              onDragStart={(e) => {
                e.dataTransfer.effectAllowed = "move";
                setDrag({ at: row.at, over: null, zone: "before" });
              }}
              onDragOver={(e) => onDragOver(e, row)}
              onDragEnd={() => setDrag(null)}
              onDrop={(e) => {
                e.preventDefault();
                if (drag && drag.over) {
                  const target = rowAt(ctx.settings.favorites, drag.over);
                  const move = target && !same(drag.at, target.at) ? dropOf(drag.at, target, drag.zone) : null;
                  // (a drop where the row already is sends nothing)
                  if (move && !moveIsIdle(move)) f.edit(move);
                }
                setDrag(null);
              }}
            >
              <GripDots />
              {group ? (
                <svg aria-hidden="true" className="hold-set-chevron" width="10" height="10" viewBox="0 0 10 10">
                  <path d="M2 3.5l3 3 3-3" />
                </svg>
              ) : (
                <svg aria-hidden="true" className="hold-set-folder" width="15" height="15" viewBox="0 0 24 24">
                  <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" />
                </svg>
              )}
              <span className="hold-set-item-a" style={{ flexBasis: 280 - depth * 22 }}>
                {same(row.at, f.editing) ? <NameField row={row} ctx={ctx} /> : row.name}
              </span>
              <span className="hold-set-item-b" data-mono={!group || undefined} data-missing={row.missing || undefined}>
                {group ? (count ? favoritesText(count) : "Aucun favori") : row.path}
              </span>
              {row.missing && <span className="hold-set-tag">introuvable</span>}
            </div>
          );
        })}
      </div>
      {buttons}
    </>
  );
}

/**
 * Whether the row chosen is a group (its card is « Groupe choisi », with Nom alone).
 * @param ctx - The section's context.
 * @returns It is a group.
 */
export function chosenIsGroup(ctx: SectionContext): boolean {
  const f = ctx.favorites.selected;
  return f !== null && rowAt(ctx.settings.favorites, f)?.items != null;
}

// the grip's dots: two columns of three, where the mockup's « ⋮⋮ » puts them (favoris.png); drawn rather than typed,
// because WebView2 takes the glyph from a wider font and the second column then falls under the first (review-qa F2)
const GRIP_DOTS = [4.5, 13.5].flatMap((x) => [0, 3.5, 7].map((y) => [x, y] as const));

/**
 * The drag grip of a favourites row, in an 8 px box its right column overflows, as the mockup's.
 * @returns The grip.
 */
export function GripDots() {
  return (
    <svg aria-hidden="true" className="hold-set-handle" width="8" height="8" viewBox="0 0 8 8">
      {GRIP_DOTS.map(([x, y]) => (
        <rect key={`${x}-${y}`} x={x} y={y} width="1" height="1" />
      ))}
    </svg>
  );
}

/**
 * A row's name as a field (F2, « Nouveau groupe »): its text selected; Entrée keeps what is typed, Échap keeps the
 * name as it was (spec, « Compléments pour la PR 4 »). Leaving it keeps what is typed too.
 * @param props - `row`; `ctx`.
 * @returns The field.
 */
function NameField({ row, ctx }: { row: FavoriteRow; ctx: SectionContext }) {
  const ref = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  const finish = (keep: boolean) => {
    if (done.current) return;
    done.current = true;
    const name = ref.current?.value.trim() ?? "";
    if (keep && name && name !== row.name) ctx.favorites.edit({ op: "rename", at: row.at, name });
    ctx.favorites.setEditing(null);
  };
  return (
    <input
      ref={ref}
      className="hold-rename hold-set-rename"
      aria-label="Nom"
      defaultValue={row.name}
      onClick={(e) => e.stopPropagation()}
      onBlur={() => finish(true)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter" || e.key === "Escape") {
          e.preventDefault();
          finish(e.key === "Enter");
          ref.current?.closest<HTMLElement>("[role=tree]")?.focus();
        }
      }}
    />
  );
}

/**
 * A field of the card that sends what is typed on Entrée or when it is left, if it changed and is not empty.
 * @param props - `label`; `value`; `mono`, in Geist Mono; `width`; `disabled`; `onCommit`.
 * @returns The field.
 */
function CardField({
  label,
  value,
  mono,
  width,
  disabled,
  onCommit,
}: {
  label: string;
  value: string;
  mono?: boolean;
  width: number;
  disabled: boolean;
  onCommit: (text: string) => void;
}) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const commit = () => {
    const t = text.trim();
    if (t && t !== value) onCommit(t);
    else setText(value);
  };
  return (
    <input
      className="hold-set-input"
      data-mono={mono || undefined}
      aria-label={label}
      style={{ flexBasis: width }}
      value={text}
      disabled={disabled}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          commit();
        } else if (e.key === "Escape" && text !== value) {
          e.preventDefault();
          setText(value);
        }
      }}
    />
  );
}

/**
 * The card of the row chosen (« Favori choisi »): Nom, then for a favourite Dossier and Parcourir….
 * @param ctx - The section's context.
 * @returns Its rows; none while nothing is chosen.
 */
export function cardRows(ctx: SectionContext): Row[] {
  const f = ctx.favorites;
  const row = f.selected ? rowAt(ctx.settings.favorites, f.selected) : undefined;
  if (!row) return [];
  const rows: Row[] = [
    {
      id: "favoriteName",
      label: "Nom",
      hint: "La lettre soulignée dans le menu est choisie par Hold, la première libre du nom.",
      controls: (
        <CardField
          key={`name-${row.at.join("/")}`}
          label="Nom"
          value={row.name}
          width={360}
          disabled={ctx.locked}
          onCommit={(name) => f.edit({ op: "rename", at: row.at, name })}
        />
      ),
    },
  ];
  if (row.path !== null) {
    const path = row.path;
    rows.push({
      id: "favoritePath",
      label: "Dossier",
      controls: (
        <>
          <CardField
            key={`path-${row.at.join("/")}`}
            label="Dossier"
            value={path}
            mono
            width={360}
            disabled={ctx.locked}
            onCommit={(p) => f.edit({ op: "setPath", at: row.at, path: p })}
          />
          <RowButton
            disabled={ctx.locked}
            onClick={() =>
              openFolder({ directory: true, defaultPath: path }).then(
                (picked) => {
                  if (typeof picked === "string") f.edit({ op: "setPath", at: row.at, path: picked });
                },
                (error: unknown) => console.error("Parcourir…", error),
              )
            }
          >
            Parcourir…
          </RowButton>
        </>
      ),
    });
  }
  return rows;
}
