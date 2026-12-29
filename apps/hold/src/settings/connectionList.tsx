import {
  Fragment,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
} from "react";
import { blocksOf, canDrop, dropIndex, folderName, isWithin, parentOf, shownPath } from "../lib/folders";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { ConnectionsView, ConnectionView, RemoteKind } from "../lib/snapshot";
import { FolderIcon, FolderMenu, FolderNameField, type FolderMenuAt, type Folds } from "./folderActions";
import { BastionIcon, Chevron } from "./formParts";

/** The kind's word at the end of a row. */
const KIND_NAMES: Record<RemoteKind, string> = { smb: "SMB", sftp: "SFTP", ftp: "FTP", s3: "S3" };
/** Without any connection (owner, mockup connexions-vide, B). */
const NONE_TITLE = "Aucune connexion";
const NONE_TEXT =
  "Une connexion garde un serveur, son compte et son dossier de départ. Elle s’ouvre ensuite sous la puce du lecteur (Alt F1, Alt F2).";
/** Under the kinds' cards, and without any connection. */
export const ONCE = "Pour ouvrir un serveur une seule fois, tapez son adresse dans la ligne du chemin du volet : rien n’est enregistré.";
const NO_MATCH = "Aucune connexion ne correspond.";
const EMPTY_FOLDER = "Dossier vide. Glissez-y une connexion.";

/** The two lists of Paramètres › Connexions. */
export type ConnectionsTab = "connections" | "bastions";

/**
 * The tabs « Connexions · 8 » and « Bastions · 2 »: ← → go from one to the other.
 * @param props - `tab`, the one shown; `counts`; `panel`, the id of what they show; `onTab`.
 * @returns The tabs.
 */
export function ConnectionTabs({
  tab,
  counts,
  panel,
  onTab,
}: {
  tab: ConnectionsTab;
  counts: Record<ConnectionsTab, number>;
  panel: string;
  onTab: (tab: ConnectionsTab) => void;
}) {
  const other = tab === "connections" ? "bastions" : "connections";
  const onKey = (e: KeyboardEvent) => {
    if ((e.key !== "ArrowLeft" && e.key !== "ArrowRight") || e.altKey || e.ctrlKey) return;
    e.preventDefault();
    onTab(other);
  };
  const one = (id: ConnectionsTab, text: string) => (
    <button
      type="button"
      role="tab"
      id={`${panel}-${id}`}
      aria-selected={id === tab}
      aria-controls={id === tab ? panel : undefined}
      tabIndex={id === tab ? 0 : -1}
      className="hold-set-seg-option"
      onClick={() => id !== tab && onTab(id)}
    >
      {`${text} · ${counts[id]}`}
    </button>
  );
  return (
    <div role="tablist" aria-label="Connexions et bastions" className="hold-set-seg" onKeyDown={onKey}>
      {one("connections", "Connexions")}
      {one("bastions", "Bastions")}
    </div>
  );
}

/**
 * The head of a list: the section's title, then the tabs and the filter.
 * @param props - `action`, at right of the title; `tabs`; `filter`, at right of the tabs.
 * @returns The head.
 */
export function ListHead({ action, tabs, filter }: { action?: ReactNode; tabs: ReactNode; filter?: ReactNode }) {
  return (
    <>
      <div className="hold-conn-top">
        <h1>Connexions</h1>
        {action}
      </div>
      <div className="hold-conn-tools">
        {tabs}
        {filter}
      </div>
    </>
  );
}

/** What the keyboard goes to once the snapshot shows a folder's change: its name to edit, its heading, or, once
 * the folder `gone` is no longer there (`null`: it went by itself, nothing to wait for), its parent's heading, else the
 * `at`-th one. */
type Goal = { to: "name"; path: string } | { to: "heading"; path: string } | { to: "near"; parent: string | null; at: number; gone: string | null };

/** What a drag started here carries. The end of one whose row or heading went meanwhile is told to nobody: `dragged` alone
 * would then be taken for a later drag's, from anywhere. */
const DRAG_TYPE = "application/x-hold-connections";

/** What is dragged. */
type Dragged = { kind: "connection"; id: string } | { kind: "folder"; path: string };

/** The parents of a folder, from the root: `a/b/c` → `a`, `a/b`. */
function parentsOf(path: string): string[] {
  const up = parentOf(path);
  return up === null ? [] : [...parentsOf(up), up];
}

/**
 * The connections, full width (spec « La liste des connexions »; mockup `reglages-connexions`): those without a folder,
 * then a block for each folder under its path, which folds it. A click or Entrée opens a connection's page; ↑ ↓ go from a
 * row to the next, Alt ↑ ↓ move it in its folder. While the filter holds text nothing is folded, the blocks without a row
 * found go, and Alt ↑ ↓ move nothing: the row beside may be hidden.
 * A folder's menu opens by « … », a right click, or a parent in a path: one that only holds folders has no block. A
 * connection is dragged by its row, a folder by its heading: before a row (a folder: in its block), at the end of a block,
 * in a parent, elsewhere out of any folder.
 * @param props - `connections`; `filter` and `folds`, kept by the section while a page is open; `locked`, settings.json
 * does not read; `scroller`, what scrolls; `tabs`, beside the filter; `panel`, the id the tabs name; `onFilter`; `onOpen`;
 * `onNew`, a new connection in a folder (`null`: in none); `onLand`, a row dropped keeps the keyboard where it lands, or
 * (`null`) the list has it from now on.
 * @returns The list, its head included.
 */
export function ConnectionList({
  connections,
  filter,
  folds,
  locked,
  scroller,
  tabs,
  panel,
  onFilter,
  onOpen,
  onNew,
  onLand,
}: {
  connections: ConnectionsView;
  filter: string;
  folds: Folds;
  locked: boolean;
  scroller: Ref<HTMLDivElement>;
  tabs: ReactNode;
  panel: string;
  onFilter: (text: string) => void;
  onOpen: (id: string) => void;
  onNew: (folder: string | null) => void;
  onLand: (row: { id: string; on: HTMLElement } | null) => void;
}) {
  const id = useId();
  // the row Tab goes to: the last one that had the keyboard
  const [stop, setStop] = useState<string | null>(null);
  const { list, groups, bastions } = connections;
  const q = fold(filter.trim());
  const hit = (c: ConnectionView) => {
    const folder = c.group === null ? [] : [c.group, shownPath(c.group)];
    return [c.name, c.address, KIND_NAMES[c.kind], c.via ?? "", ...folder].some((text) => fold(text).includes(q));
  };
  const blocks = q ? blocksOf(list.filter(hit), groups).filter((b) => b.rows.length > 0) : blocksOf(list, groups);
  const isFolded = (path: string | null) => !q && path !== null && folds.folded.has(path);
  // the rows on screen, in their order: none of a folded folder (review-qa2 m3)
  const onScreen = blocks.flatMap((b) => (isFolded(b.path) ? [] : b.rows));
  const tabStop = (onScreen.find((c) => c.id === stop) ?? onScreen[0])?.id;

  const toggle = (path: string) => {
    if (q) return;
    onLand(null);
    folds.toggle(path);
  };

  const onRowKey = (e: KeyboardEvent<HTMLElement>, c: ConnectionView) => {
    if (e.key === "Enter") {
      e.preventDefault();
      onOpen(c.id);
    }
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    const by = e.key === "ArrowUp" ? -1 : 1;
    if (e.altKey) {
      if (!locked && !q) send("connection_move", intents.connectionMove(c.id, by));
      return;
    }
    const next = onScreen[onScreen.indexOf(c) + by];
    if (next) e.currentTarget.closest(".hold-conn-blocks")?.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus();
  };

  const filterRef = useRef<HTMLInputElement>(null);
  const blocksRef = useRef<HTMLDivElement>(null);
  const headings = () => [...(blocksRef.current?.querySelectorAll<HTMLElement>("[data-path]") ?? [])];
  /** Where a folder is among the headings: its own, else the first path that shows it. */
  const headingAt = (path: string) => {
    const all = headings().map((h) => h.dataset.path ?? "");
    const own = all.indexOf(path);
    return own >= 0 ? own : all.findIndex((p) => isWithin(p, path));
  };
  const [menu, setMenu] = useState<(FolderMenuAt & { at: number }) | null>(null);
  const [edit, setEdit] = useState<{ path: string; at: number } | null>(null);
  const [goal, setGoal] = useState<Goal | null>(null);
  // the block whose path shows the field: the folder's own, else the first that names it
  const editIn =
    edit && (blocks.some((b) => b.path === edit.path) ? edit.path : blocks.find((b) => b.path !== null && isWithin(b.path, edit.path))?.path);

  // a folder gone, or settings.json that no longer reads: its menu and its name close
  useLayoutEffect(() => {
    for (const open of [menu, edit]) {
      if (!open || (!locked && groups.includes(open.path))) continue;
      setMenu(null);
      setEdit(null);
      if (!goal) setGoal({ to: "near", parent: null, at: open.at, gone: null });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- by the snapshot only
  }, [groups, locked]);

  // the keyboard follows a gesture once the snapshot shows it, before or after Rust's answer
  useLayoutEffect(() => {
    if (!goal) return;
    // (a removed folder's path may stay, taken by the folder of the same name that was in it: the keyboard then moves only
    // if what had it went)
    if (
      goal.to === "near" ? goal.gone !== null && groups.includes(goal.gone) && document.activeElement !== document.body : !groups.includes(goal.path)
    )
      return;
    setGoal(null);
    const panel = blocksRef.current;
    const other = () => panel?.parentElement?.querySelector<HTMLElement>(q ? ".hold-conn-filter input" : ".hold-conn-new-folder:not(:disabled)");
    if (goal.to === "name") setEdit({ path: goal.path, at: headingAt(goal.path) });
    else if (goal.to === "heading") {
      const parent = [...(panel?.querySelectorAll<HTMLElement>(".hold-conn-seg") ?? [])].find((s) => s.dataset.into === goal.path);
      (headings().find((h) => h.dataset.path === goal.path) ?? parent ?? other())?.focus();
    } else {
      // (a folder gone by itself takes the keyboard from nobody)
      if (goal.gone === null && document.activeElement !== document.body) return;
      const all = headings();
      const up = all.find((h) => h.dataset.path === goal.parent);
      (up ?? all[goal.at] ?? all.at(-1) ?? panel?.querySelector<HTMLElement>(".hold-conn-row") ?? other())?.focus();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- by what is shown only
  }, [goal, connections, filter]);

  /** The gesture `asked`, then where the keyboard goes: `next` of its answer, `null` for nowhere. */
  const after = <T,>(name: string, asked: Promise<T>, next: (answer: T) => Goal | null) => {
    onLand(null);
    setGoal(null);
    send(
      name,
      asked.then((answer) => setGoal(next(answer))),
    );
  };
  const create = (parent: string | null) => {
    if (q) onFilter(""); // (it would hide the folder, empty)
    after("connection_folder_create", intents.connectionFolderCreate(parent), (path) => (path ? { to: "name", path } : null));
  };
  const move = (path: string, into: string | null) =>
    after("connection_folder_move", folds.carry(path, intents.connectionFolderMove(path, into)), (to) =>
      to === null ? null : { to: "heading", path: to },
    );
  const remove = (path: string) => {
    const goal: Goal = { to: "near", parent: parentOf(path), at: Math.max(0, headingAt(path)), gone: path };
    after("connection_folder_remove", folds.drop(path, intents.connectionFolderRemove(path)), () => goal);
  };
  const renamed = (path: string, to: string | null) => {
    onLand(null);
    setEdit((now) => (now?.path === path ? null : now));
    if (to !== null) setGoal({ to: "heading", path: to });
  };
  const openMenu = (path: string, opener: HTMLElement, by: MouseEvent, right = false) => {
    const under = opener.getBoundingClientRect();
    const place = by.type === "contextmenu" ? { x: by.clientX, y: by.clientY } : { x: right ? under.right : under.left, y: under.bottom + 4 };
    setMenu(menu?.opener === opener && by.type === "click" ? null : { path, opener, right, at: headingAt(path), ...place });
  };
  /** A right click, or the menu's key, on a heading: its folder's menu, or that of the parent under it. */
  const onContextMenu = (e: MouseEvent<HTMLElement>, path: string) => {
    if (locked || !(e.target instanceof Element) || e.target.closest("input")) return;
    e.preventDefault();
    const on = e.target.closest<HTMLElement>("button:not([tabindex])");
    const opener = on ?? e.currentTarget.querySelector<HTMLElement>("[data-path]");
    if (opener) openMenu(on?.dataset.into ?? path, opener, e);
  };

  const dragged = useRef<Dragged | null>(null);
  // the target that takes what is over it, by its `data-drop`
  const [over, setOver] = useState<string | null>(null);
  const lit = (key: string) => ({ "data-drop": key, "data-over": over === key || undefined });
  /** The target under the pointer, `null` when it refuses what is dragged. */
  const targetOf = (e: DragEvent) => {
    const what = dragged.current;
    if (!what || locked || !e.dataTransfer.types.includes(DRAG_TYPE) || !(e.target instanceof Element)) return null;
    // (for a folder, a row is its block)
    const on = e.target.closest<HTMLElement>(what.kind === "folder" ? "[data-drop]:not([data-id])" : "[data-drop]");
    if (!on) return null;
    const before = on.dataset.id ?? null;
    const into = (before === null ? on.dataset.into : list.find((c) => c.id === before)?.group) || null;
    const takes =
      what.kind === "folder" ? groups.includes(what.path) && canDrop(what.path, into) : before !== what.id && list.some((c) => c.id === what.id);
    return takes ? { what, key: on.dataset.drop ?? null, into, before } : null;
  };
  const endDrag = () => {
    dragged.current = null;
    setOver(null);
  };
  const drags = (what: Dragged) => ({
    draggable: !locked && !edit,
    onDragStart: (e: DragEvent) => {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData(DRAG_TYPE, what.kind);
      setMenu(null);
      dragged.current = what;
    },
  });
  const drop = (e: DragEvent) => {
    if (!dragged.current) return;
    e.preventDefault();
    const target = targetOf(e);
    endDrag();
    if (!target) return;
    const { what, into, before } = target;
    if (what.kind === "folder") {
      move(what.path, into);
      return;
    }
    const others = list.filter((c) => c.id !== what.id);
    send("connection_place", intents.connectionPlace(what.id, into, dropIndex(others, into, before)));
    setGoal(null);
    const on = [...(blocksRef.current?.querySelectorAll<HTMLElement>(".hold-conn-row") ?? [])].find((r) => r.dataset.id === what.id);
    onLand(on ? { id: what.id, on } : null);
  };

  const row = (c: ConnectionView) => (
    <button
      key={c.id}
      type="button"
      data-id={c.id}
      tabIndex={c.id === tabStop ? 0 : -1}
      className="hold-conn-row"
      {...lit(`row ${c.id}`)}
      {...drags({ kind: "connection", id: c.id })}
      onFocus={() => setStop(c.id)}
      onClick={() => onOpen(c.id)}
      onKeyDown={(e) => onRowKey(e, c)}
    >
      <KindIcon kind={c.kind} />
      <span className="hold-conn-text">
        <span className="hold-conn-name">{c.name}</span>
        <span className="hold-conn-addr">{c.address}</span>
      </span>
      <span className="hold-conn-meta">
        <span className="hold-conn-kind">{KIND_NAMES[c.kind]}</span>
        {c.via !== null && (
          // (a bastion that is gone has nobody going through it: `via` is then the sentence that says so)
          <span className="hold-conn-via" title={c.via} data-refused={!bastions.some((b) => b.usedBy.includes(c.id)) || undefined}>
            <BastionIcon />
            <span>{c.via}</span>
          </span>
        )}
      </span>
      <GoIcon />
    </button>
  );

  /** A folder's name in its place in the path, edited there. */
  const field = (path: string) => (
    <FolderNameField
      key={path}
      path={path}
      onRename={(name) => folds.carry(path, intents.connectionFolderRename(path, name))}
      onDone={(to) => renamed(path, to)}
    />
  );
  // (a double click makes one)
  const once = (act: () => void) => (e: MouseEvent) => e.detail < 2 && act();

  return (
    <div
      ref={scroller}
      className="hold-conn-scroll"
      data-list
      data-into=""
      {...lit("nowhere")}
      onKeyDownCapture={() => goal && setGoal(null)}
      onPointerDownCapture={() => goal && setGoal(null)}
      onDragOver={(e) => {
        const target = targetOf(e);
        setOver(target?.key ?? null);
        if (!target) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
      }}
      onDragLeave={(e) => {
        if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) setOver(null);
      }}
      onDrop={drop}
      onDragEnd={endDrag}
    >
      <ListHead
        tabs={tabs}
        action={
          <>
            <button type="button" className="hold-conn-button hold-conn-new-folder" disabled={locked} onClick={once(() => create(null))}>
              Nouveau dossier
            </button>
            <button type="button" className="hold-conn-new" disabled={locked} onClick={() => onNew(null)}>
              Nouvelle connexion
            </button>
          </>
        }
        filter={
          <label className="hold-conn-filter">
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              ref={filterRef}
              type="search"
              placeholder="Nom, adresse, dossier ou bastion"
              aria-label="Filtrer"
              value={filter}
              onChange={(e) => onFilter(e.target.value)}
            />
            {filter && (
              <button
                type="button"
                aria-label="Effacer"
                className="hold-conn-filter-clear"
                onClick={() => {
                  onFilter("");
                  filterRef.current?.focus();
                }}
              >
                ×
              </button>
            )}
          </label>
        }
      />
      <div ref={blocksRef} role="tabpanel" id={panel} aria-labelledby={`${panel}-connections`} className="hold-conn-blocks">
        {list.length === 0 && (
          <div className="hold-conn-nothing">
            <span className="hold-conn-nothing-title">{NONE_TITLE}</span>
            <span>{NONE_TEXT}</span>
            <span className="hold-conn-once">{ONCE}</span>
          </div>
        )}
        {q && list.length > 0 && blocks.length === 0 && <p className="hold-conn-none">{NO_MATCH}</p>}
        {blocks.map(({ path, rows }, i) => {
          if (path === null)
            return (
              <div key="" className="hold-conn-card-list" data-into="" {...lit("none")}>
                {rows.map(row)}
              </div>
            );
          const title = `${id}-${i}`;
          const editing = edit !== null && editIn === path ? edit.path : null;
          return (
            <section key={path} aria-labelledby={title} data-into={path} {...lit(`folder ${path}`)}>
              <div className="hold-conn-folder-line" {...drags({ kind: "folder", path })} onContextMenu={(e) => onContextMenu(e, path)}>
                <h2 id={title} aria-label={shownPath(path)} className="hold-conn-folder">
                  {/* (the mouse's: the name after it does the same by the keyboard) */}
                  <button
                    type="button"
                    tabIndex={-1}
                    aria-hidden="true"
                    className="hold-conn-fold"
                    data-folded={isFolded(path) || undefined}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => toggle(path)}
                  >
                    <Chevron />
                  </button>
                  <FolderIcon name="folder" />
                  {parentsOf(path).map((up) => (
                    <Fragment key={up}>
                      {editing === up ? (
                        field(up)
                      ) : (
                        <button
                          type="button"
                          className="hold-conn-seg"
                          title="Actions sur ce dossier"
                          aria-label={`Actions sur ${shownPath(up)}`}
                          aria-haspopup="menu"
                          aria-expanded={menu?.path === up && menu.opener.dataset.drop === `parent ${up} ${path}`}
                          disabled={locked}
                          data-into={up}
                          {...lit(`parent ${up} ${path}`)}
                          onClick={(e) => openMenu(up, e.currentTarget, e)}
                        >
                          {folderName(up)}
                        </button>
                      )}
                      <span className="hold-conn-slash">{" / "}</span>
                    </Fragment>
                  ))}
                  {editing === path ? (
                    field(path)
                  ) : (
                    // (the filter unfolds all: the title folds nothing meanwhile)
                    <button
                      type="button"
                      className="hold-conn-own"
                      data-path={path}
                      aria-expanded={!isFolded(path)}
                      aria-disabled={q ? true : undefined}
                      aria-label={shownPath(path)}
                      title={shownPath(path)}
                      onClick={() => toggle(path)}
                    >
                      <span className="hold-conn-folder-name">{folderName(path)}</span>
                      <span className="hold-conn-folder-count">{rows.length}</span>
                    </button>
                  )}
                </h2>
                {/* (not while its path is being changed: they would act on the old one) */}
                {!locked && !(edit && isWithin(path, edit.path)) && (
                  <>
                    <button
                      type="button"
                      className="hold-conn-act hold-conn-sub"
                      aria-label={`Sous-dossier dans ${shownPath(path)}`}
                      onClick={once(() => create(path))}
                    >
                      <FolderIcon name="newFolder" />
                      Sous-dossier
                    </button>
                    <button
                      type="button"
                      className="hold-conn-act"
                      title="Autres actions"
                      aria-label={`Autres actions sur ${shownPath(path)}`}
                      aria-haspopup="menu"
                      aria-expanded={menu?.path === path}
                      onClick={(e) => openMenu(path, e.currentTarget, e, true)}
                    >
                      <FolderIcon name="more" />
                    </button>
                  </>
                )}
              </div>
              {!isFolded(path) &&
                (rows.length > 0 ? <div className="hold-conn-card-list">{rows.map(row)}</div> : <p className="hold-conn-empty">{EMPTY_FOLDER}</p>)}
            </section>
          );
        })}
        {menu && (
          <FolderMenu
            key={`${menu.path} ${menu.x} ${menu.y}`}
            at={menu}
            groups={groups}
            onClose={(back) => {
              setMenu(null);
              if (back) menu.opener.focus({ preventScroll: true });
            }}
            onNewFolder={() => create(menu.path)}
            onNewConnection={() => onNew(menu.path)}
            onRename={() => setEdit({ path: menu.path, at: menu.at })}
            onMove={(into) => move(menu.path, into)}
            onRemove={() => remove(menu.path)}
          />
        )}
      </div>
    </div>
  );
}

/** The chevron at the end of a row that opens a page. */
export function GoIcon() {
  return (
    <svg aria-hidden="true" className="hold-conn-go" width="16" height="16" viewBox="0 0 24 24">
      <path d="M9 6l6 6-6 6" />
    </svg>
  );
}

/**
 * A kind's icon (mockup's list).
 * @param props - `kind`.
 * @returns The icon.
 */
export function KindIcon({ kind }: { kind: RemoteKind }) {
  const paths: Record<RemoteKind, ReactNode> = {
    smb: (
      <>
        <rect x="3" y="4" width="18" height="9" rx="2" />
        <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
      </>
    ),
    sftp: (
      <>
        <rect x="3" y="4" width="18" height="16" rx="2" />
        <path d="M7 9l3 3-3 3M13 15h4" />
      </>
    ),
    ftp: (
      <>
        <circle cx="12" cy="12" r="9" />
        <path d="M3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3z" />
      </>
    ),
    s3: (
      <>
        <ellipse cx="12" cy="6" rx="8" ry="3" />
        <path d="M4 6l2 12.5c.2 1.4 2.8 2.5 6 2.5s5.8-1.1 6-2.5L20 6" />
      </>
    ),
  };
  return (
    <span className="hold-conn-icon">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        {paths[kind]}
      </svg>
    </span>
  );
}

/**
 * Lower case without accents, for « Filtrer ».
 * @param text - The text.
 * @returns It folded.
 */
function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}
