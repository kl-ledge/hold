import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { folderName, isWithin, shownPath } from "../lib/folders";
import { intents, settingsApply, favoriteEdit } from "../lib/ipc";
import { send } from "../lib/send";
import { kindWords, shownConnections } from "../lib/remote";
import type {
  ConnectionsView,
  ConnectionView,
  DriveView,
  FavoriteView,
  FolderId,
  RemoteKind,
  SectionId,
  SidebarChange,
  SidebarView,
  TabId,
} from "../lib/snapshot";
import { KIND_ICONS } from "./DrivesMenu";

/** The sections' titles (mockup `SECTIONS`). */
export const SECTION_TITLES: Record<SectionId, string> = {
  favorites: "Favoris",
  folders: "Dossiers",
  drives: "Lecteurs",
  recents: "Récents",
  connections: "Connexions",
};
/** The bar's width by default, and its bounds, in px at 100 %. */
const WIDTH = { usual: 220, least: 160, most: 360, step: 10 };

const FOLDER = "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
const CHEVRON = "M2 3.5l3 3 3-3";
const TICK = "M5 12.5l4.5 4.5L19 7.5";
const PLUS = "M12 5v14M5 12h14";
const DOTS = "M5 12h.01M12 12h.01M19 12h.01";
/** Windows' folders' icons (mockup `PLACES`). */
const PLACE_ICONS: Record<FolderId, ReactNode> = {
  desktop: (
    <>
      <rect x="3" y="4" width="18" height="13" rx="2" />
      <path d="M8 21h8M12 17v4" />
    </>
  ),
  documents: <path d="M6 3h8l4 4v14H6zM9 12h6M9 16h6" />,
  downloads: <path d="M12 4v11M7 10.5l5 5 5-5M5 20h14" />,
  pictures: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <circle cx="8.5" cy="9.5" r="1.5" />
      <path d="M4 18l5-5 4 4 3-3 4 4" />
    </>
  ),
  music: (
    <>
      <circle cx="7" cy="18" r="2.5" />
      <circle cx="17" cy="16" r="2.5" />
      <path d="M9.5 18V6l10-2v12" />
    </>
  ),
  videos: (
    <>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="M10 9l5 3-5 3z" />
    </>
  ),
};
/** The drives' icons (mockup `DRIVE_ICONS`). */
const DRIVE_ICONS: Record<DriveView["kind"], ReactNode> = {
  disk: (
    <>
      <rect x="3" y="7" width="18" height="10" rx="2" />
      <path d="M7 12h.01M11 12h6" />
    </>
  ),
  usb: (
    <>
      <rect x="7" y="9" width="10" height="12" rx="2" />
      <path d="M9 9V4h6v5M11 6.5h.01M13 6.5h.01" />
    </>
  ),
  net: (
    <>
      <rect x="3" y="4" width="18" height="9" rx="2" />
      <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
    </>
  ),
  wsl: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M7 9l3 3-3 3M12.5 15H17" />
    </>
  ),
};

/** A 24 px line icon drawn at `size`. */
const Line = ({ children, size = 16 }: { children: ReactNode; size?: number }) => (
  <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" className="is-line">
    {children}
  </svg>
);
const Folder = () => (
  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="is-folder">
    <path d={FOLDER} />
  </svg>
);
const Chevron = ({ size }: { size: number }) => (
  <svg aria-hidden="true" width={size} height={size} viewBox="0 0 10 10" className="hold-side-chevron">
    <path d={CHEVRON} />
  </svg>
);
const Act = ({ d, wide }: { d: string; wide?: boolean }) => (
  <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
    <path d={d} strokeWidth={wide ? 3 : undefined} />
  </svg>
);

/** Two paths as Windows compares them: case and a last `\` aside. */
const same = (a: string, b: string) => a.replace(/\\+$/, "").toLowerCase() === b.replace(/\\+$/, "").toLowerCase();

/**
 * Where the favourite of folder `path` is in the tree, the first one.
 * @param rows - The favourites.
 * @param path - A folder.
 * @param trail - The address of `rows`.
 * @returns Its address, or `null`.
 */
export function favoriteAt(rows: readonly FavoriteView[], path: string, trail: number[] = []): number[] | null {
  for (const [i, row] of rows.entries()) {
    if (row.path !== null && same(row.path, path)) return [...trail, i];
    const inner = row.items ? favoriteAt(row.items, path, [...trail, i]) : null;
    if (inner) return inner;
  }
  return null;
}

/** The short room of a drive: `188,0 Go` of `188,0 Go libres sur 1,0 To`. */
const roomOf = (free: string | null) => (free === null ? null : free.split(" libres")[0]!);

/** How a row opens: in the active pane, in a new tab, in the other pane. */
export type OpenIn = "here" | "tab" | "other";

/** The bar's menu: a row's (its folder) or the bar's (a section's when from its title). */
type Menu =
  { x: number; y: number; path: string } | { x: number; y: number; connection: string } | { x: number; y: number; section: SectionId | null };

/**
 * Sends a change of the sidebar's settings.
 * @param change - The change.
 */
const apply = (change: SidebarChange) => send("settings_apply", settingsApply(change));

/**
 * The sidebar (spec `2026-12-25-hold-barre-laterale-design.md`, mockup `barre-laterale`): the sections shown, in their
 * order, each under a title that folds it; one row lit, `view.lit`; the edge that sets the width. A click opens a row in
 * the active pane, Ctrl click or the middle button in a new tab; the right button opens a row's menu, or the bar's.
 * The rows are out of Tab's way (Tab changes pane): they keep the keyboard where it was.
 * @param props - `view`, the snapshot's sidebar; `favorites` and `drives`, the snapshot's; `tab`, the active pane's tab;
 * `other`, the other pane's tab with two panes, else `null`; `over`, drawn over the panes (a narrow window);
 * `onDone`, a row or an item chosen (the narrow window's bar closes); `onHide`, « Masquer la barre latérale »;
 * `onSettings`, « Tous les réglages… »; `connections` and `offeredKinds`, the snapshot's, for Connexions (sources
 * distantes, PR 6: a click opens the connection in the active pane at its start folder, Ctrl click or the middle button
 * in a new tab, a right click gives its menu); `onNewConnection`, its « + » (Paramètres › Connexions), drawn with the
 * section only; `null` for none.
 * @returns The bar.
 */
export function Sidebar({
  view,
  favorites,
  drives,
  tab,
  other,
  onDone = () => {},
  onHide,
  onSettings,
  connections = null,
  offeredKinds = [],
  onNewConnection = null,
}: {
  view: SidebarView;
  favorites: readonly FavoriteView[];
  drives: readonly DriveView[];
  tab: TabId | null;
  other: TabId | null;
  onDone?: () => void;
  onHide: () => void;
  onSettings: () => void;
  connections?: ConnectionsView | null;
  offeredKinds?: readonly RemoteKind[];
  onNewConnection?: (() => void) | null;
}) {
  const { settings, lit } = view;
  // the favourites' groups unfolded, by address: for the session, folded at launch (plan, decision 5)
  const [open, setOpen] = useState<ReadonlySet<string>>(() => new Set());
  // the connections' folders folded, by path: unfolded each time the bar shows, so that every connection does
  const [closed, setClosed] = useState<ReadonlySet<string>>(() => new Set());
  const [menu, setMenu] = useState<Menu | null>(null);
  // the width while the edge is dragged; Rust has it once let go
  const [dragged, setDragged] = useState<number | null>(null);
  const width = dragged ?? settings.width;
  const shown = settings.sections.filter((s) => s.shown);

  const openRow = (path: string, how: OpenIn) => {
    if (tab === null) return;
    if (how === "tab") send("tab_open", intents.tabOpen(tab, path));
    else send("navigate", intents.navigate(how === "other" && other !== null ? other : tab, path));
    onDone();
  };
  const onRow = (path: string) => ({
    onClick: (event: MouseEvent) => openRow(path, event.ctrlKey ? "tab" : "here"),
    onAuxClick: (event: MouseEvent) => {
      if (event.button === 1) openRow(path, "tab");
    },
  });
  // a connection opens where a folder would (spec of the sidebar l.54, review PR 6)
  const openConnection = (id: string, how: OpenIn) => {
    if (tab === null) return;
    if (how === "tab") send("connection_open_tab", intents.connectionOpenTab(tab, id));
    else send("connection_open", intents.connectionOpen(how === "other" && other !== null ? other : tab, id));
    onDone();
  };
  const isLit = (key: string) => (lit === key ? " is-current" : "");

  // (`label`: a name of its own for a row that says more than its name, a drive and its room)
  const row = (key: string, path: string, name: string, icon: ReactNode, depth = 0, more: ReactNode = null, className = "", label?: string) => (
    <button
      key={key}
      type="button"
      tabIndex={-1}
      className={`hold-side-row${className}${isLit(key)}`}
      title={label ?? path}
      aria-label={label}
      data-open={path}
      style={{ paddingLeft: 8 + depth * 18 }}
      {...onRow(path)}
    >
      {icon}
      <span className="hold-side-name">{name}</span>
      {more}
    </button>
  );
  /** A set with `key` in it, or without it when it was. */
  const toggled = (now: ReadonlySet<string>, key: string): ReadonlySet<string> => {
    const next = new Set(now);
    if (!next.delete(key)) next.add(key);
    return next;
  };
  const groupRow = (key: string, name: string, tip: string, unfolded: boolean, stands: boolean, depth: number, onFold: () => void) => (
    <button
      key={key}
      type="button"
      tabIndex={-1}
      className={`hold-side-row${stands ? " is-current" : ""}`}
      aria-expanded={unfolded}
      title={tip}
      style={{ paddingLeft: 8 + depth * 18 }}
      onClick={onFold}
    >
      <Chevron size={12} />
      <span className="hold-side-name">{name}</span>
    </button>
  );
  const tree = (rows: readonly FavoriteView[], depth: number, trail: string): ReactNode[] =>
    rows.flatMap((f, i) => {
      const at = `${trail}${i}`;
      if (f.items === null) return f.path === null ? [] : [row(`favorite:${at}`, f.path, f.name, <Folder />, depth)];
      const unfolded = open.has(at);
      // folded, the group stands for the favourite lit in it
      const stands = !unfolded && lit?.startsWith(`favorite:${at}/`) === true;
      return [
        groupRow(`group:${at}`, f.name, f.tip, unfolded, stands, depth, () => setOpen((now) => toggled(now, at))),
        ...(unfolded ? tree(f.items, depth + 1, `${at}/`) : []),
      ];
    });
  const empty = (text: string) => <p className="hold-side-empty">{text}</p>;
  const body: Record<SectionId, () => ReactNode> = {
    favorites: () => (favorites.length ? tree(favorites, 0, "") : empty("Aucun favori. « + » ajoute le dossier du volet actif.")),
    folders: () =>
      Object.values(settings.folders).some(Boolean)
        ? view.folders.map((f) => row(`folder:${f.id}`, f.path, f.name, <Line>{PLACE_ICONS[f.id]}</Line>))
        : empty("Aucun dossier choisi."),
    drives: () =>
      drives.map((d) => {
        const free = roomOf(d.free);
        const room = settings.driveSpace === "none" ? null : free;
        return row(
          `drive:${d.root}`,
          d.root,
          d.name,
          <Line>{DRIVE_ICONS[d.kind]}</Line>,
          0,
          room && (
            <>
              <span className="hold-side-free">{room}</span>
              {settings.driveSpace === "gauge" && (
                <span className="hold-gauge">
                  <span style={{ width: `${d.used * 100}%` }} />
                </span>
              )}
            </>
          ),
          " hold-side-drive",
          free === null ? d.name : `${d.name}, ${free} libres`,
        );
      }),
    recents: () =>
      view.recents.length ? view.recents.map((r, i) => row(`recent:${i}`, r.path, r.name, <Folder />)) : empty("Aucun dossier récent."),
    connections: () => {
      const list = connections === null ? [] : shownConnections(connections, offeredKinds);
      // (design-ux, PR 6: the « + » is the bar's only way to make one, as for Favoris)
      if (connections === null || list.length === 0) return empty("Aucune connexion. « + » en crée une.");
      const connection = (c: ConnectionView, depth: number) => (
        <button
          key={`connection:${c.id}`}
          type="button"
          tabIndex={-1}
          className={`hold-side-row${isLit(`connection:${c.id}`)}`}
          title={`${c.name} · ${c.address}`}
          data-connection={c.id}
          style={{ paddingLeft: 8 + depth * 18 }}
          onClick={(event) => openConnection(c.id, event.ctrlKey ? "tab" : "here")}
          onAuxClick={(event) => {
            if (event.button === 1) openConnection(c.id, "tab");
          }}
        >
          <Line>{KIND_ICONS[c.kind]}</Line>
          <span className="hold-side-name">{c.name}</span>
          <span className="hold-side-free">{kindWords(c)}</span>
        </button>
      );
      // (Rust's order: those without a folder, then the folders, a parent before its children; a folder with nothing
      // to show at any depth has no row, and a folded one hides all that is inside it)
      const shownIn = (folder: string) => list.filter((c) => c.group !== null && isWithin(c.group, folder));
      return [
        ...list.filter((c) => c.group === null).map((c) => connection(c, 0)),
        ...connections.groups.flatMap((folder) => {
          const inside = shownIn(folder);
          if (inside.length === 0 || [...closed].some((f) => f !== folder && isWithin(folder, f))) return [];
          const depth = folder.split("/").length - 1;
          const unfolded = !closed.has(folder);
          // (folded, it stands for the connection lit in it, as a favourites' group does)
          const stands = !unfolded && inside.some((c) => lit === `connection:${c.id}`);
          const fold = () => setClosed((now) => toggled(now, folder));
          return [
            groupRow(`connections:${folder}`, folderName(folder), shownPath(folder), unfolded, stands, depth, fold),
            ...(unfolded ? inside.filter((c) => c.group === folder).map((c) => connection(c, depth + 1)) : []),
          ];
        }),
      ];
    },
  };

  const openMenu = (x: number, y: number, more: { path: string } | { connection: string } | { section: SectionId | null }) =>
    setMenu({ x, y, ...more });
  const onMenu = (event: MouseEvent) => {
    event.preventDefault();
    const target = event.target as Element;
    const path = target.closest<HTMLElement>("[data-open]")?.dataset.open;
    const connection = target.closest<HTMLElement>("[data-connection]")?.dataset.connection;
    const section = (target.closest<HTMLElement>("[data-section]")?.dataset.section ?? null) as SectionId | null;
    openMenu(event.clientX, event.clientY, path !== undefined ? { path } : connection !== undefined ? { connection } : { section });
  };

  // ---- the edge ----
  const widen = (px: number) => Math.round(Math.max(WIDTH.least, Math.min(WIDTH.most, px)));
  const setWidth = (px: number) => {
    const to = widen(px);
    if (to !== settings.width) apply({ key: "sidebarWidth", value: to });
  };
  const right = settings.side === "right";
  const onEdgeDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const edge = event.currentTarget;
    const from = event.clientX;
    const was = settings.width;
    edge.setPointerCapture?.(event.pointerId);
    edge.classList.add("is-dragged");
    let now = was;
    edge.onpointermove = (m) => {
      now = widen(was + (m.clientX - from) * (right ? -1 : 1));
      setDragged(now);
    };
    edge.onpointerup = edge.onpointercancel = () => {
      edge.onpointermove = edge.onpointerup = edge.onpointercancel = null;
      edge.classList.remove("is-dragged");
      setDragged(null);
      // (sent once let go, not at each move: plan, PR 4)
      setWidth(now);
    };
  };
  const onEdgeKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (by === undefined && event.key !== "Home") return;
    event.preventDefault();
    // (the keys are the edge's: not the panes')
    event.stopPropagation();
    setWidth(by === undefined ? WIDTH.usual : settings.width + by * WIDTH.step * (right ? -1 : 1));
  };

  return (
    <aside
      className="hold-side"
      aria-label="Barre latérale"
      style={{ "--hold-side": `${width}px` } as CSSProperties}
      onContextMenu={onMenu}
      // (a press keeps the keyboard where it is: in the pane; the edge takes it, for its keys)
      onMouseDown={(event) => {
        if (!(event.target as Element).closest(".hold-side-edge")) event.preventDefault();
      }}
    >
      <div className="hold-side-scroll">
        {shown.length === 0
          ? empty("Aucune section choisie. Un clic droit ici en ajoute.")
          : shown.map(({ id, folded }) => {
              const title = SECTION_TITLES[id];
              const menuOn = menu !== null && "section" in menu && menu.section === id;
              return (
                <section key={id} className="hold-side-section" aria-label={title}>
                  <div className="hold-side-head" data-section={id}>
                    <button
                      type="button"
                      tabIndex={-1}
                      className="hold-side-fold"
                      aria-expanded={!folded}
                      onClick={() => apply({ key: "sidebarSectionFolded", value: { id, on: !folded } })}
                    >
                      <Chevron size={10} />
                      <span className="hold-side-name">{title}</span>
                    </button>
                    {id === "favorites" && (
                      <button
                        type="button"
                        tabIndex={-1}
                        className="hold-side-act"
                        aria-label="Ajouter le dossier du volet actif"
                        title="Ajouter le dossier du volet actif"
                        onClick={() => tab !== null && send("favorite_add", intents.favoriteAdd(tab))}
                      >
                        <Act d={PLUS} />
                      </button>
                    )}
                    {id === "connections" && onNewConnection !== null && (
                      <button
                        type="button"
                        tabIndex={-1}
                        className="hold-side-act"
                        aria-label="Nouvelle connexion"
                        title="Nouvelle connexion"
                        onClick={onNewConnection}
                      >
                        <Act d={PLUS} />
                      </button>
                    )}
                    <button
                      type="button"
                      tabIndex={-1}
                      className="hold-side-act"
                      aria-haspopup="menu"
                      aria-expanded={menuOn}
                      aria-label={`Régler la section ${title}`}
                      title="Régler"
                      onClick={(event) => {
                        if (menuOn) return setMenu(null);
                        const r = event.currentTarget.getBoundingClientRect();
                        openMenu(right ? r.right - 240 : r.left, r.bottom + 2, { section: id });
                      }}
                    >
                      <Act d={DOTS} wide />
                    </button>
                  </div>
                  {!folded && body[id]()}
                </section>
              );
            })}
      </div>
      <div
        className="hold-side-edge"
        role="separator"
        tabIndex={0}
        aria-orientation="vertical"
        aria-label="Largeur de la barre latérale"
        aria-valuemin={WIDTH.least}
        aria-valuemax={WIDTH.most}
        aria-valuenow={width}
        title="Tirer pour changer la largeur"
        onPointerDown={onEdgeDown}
        onDoubleClick={() => setWidth(WIDTH.usual)}
        onKeyDown={onEdgeKey}
      />
      {menu && (
        <SidebarMenu
          menu={menu}
          view={view}
          favorites={favorites}
          split={other !== null}
          onClose={() => setMenu(null)}
          onPick={(pick) => {
            setMenu(null);
            pick();
          }}
          openRow={openRow}
          openConnection={openConnection}
          onHide={onHide}
          onSettings={() => {
            onSettings();
            onDone();
          }}
        />
      )}
    </aside>
  );
}

/**
 * The bar's menu (mockup `menuHtml()`): a row's (Ouvrir, Ouvrir dans un nouvel onglet, Ouvrir dans l'autre volet with
 * two panes, Ajouter aux favoris or Retirer des favoris), or the bar's (Monter and Descendre from a title, the sections
 * to check, the side, Masquer la barre latérale, Tous les réglages…). ↑ ↓ move in it, Échap or a press out of it closes it.
 */
function SidebarMenu({
  menu,
  view,
  favorites,
  split,
  onClose,
  onPick,
  openRow,
  openConnection,
  onHide,
  onSettings,
}: {
  menu: Menu;
  view: SidebarView;
  favorites: readonly FavoriteView[];
  split: boolean;
  onClose: () => void;
  onPick: (pick: () => void) => void;
  openRow: (path: string, how: OpenIn) => void;
  openConnection: (id: string, how: OpenIn) => void;
  onHide: () => void;
  onSettings: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: menu.x, top: menu.y });
  // (inside the window, as the mockup puts it)
  useLayoutEffect(() => {
    const r = box.current?.getBoundingClientRect();
    if (!r) return;
    setPlace({ left: Math.max(0, Math.min(menu.x, window.innerWidth - r.width)), top: Math.max(0, Math.min(menu.y, window.innerHeight - r.height)) });
    box.current?.querySelector<HTMLElement>('[role^="menuitem"]:not([aria-disabled="true"])')?.focus({ preventScroll: true });
  }, [menu]);
  useEffect(() => {
    const out = (event: Event) => {
      const target = event.target as Element | null;
      if (box.current?.contains(target)) return;
      // (the « ⋯ » that opened it closes it by its own click)
      if (target?.closest('.hold-side-act[aria-expanded="true"]')) return;
      onClose();
    };
    document.addEventListener("mousedown", out, true);
    return () => document.removeEventListener("mousedown", out, true);
  }, [onClose]);
  const onKey = (event: KeyboardEvent) => {
    const items = [...(box.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const by = event.key === "ArrowDown" ? 1 : -1;
      items[(at + by + items.length) % items.length]?.focus();
    }
  };
  const item = (text: string, run: () => void, disabled = false) => (
    <button
      key={text}
      type="button"
      role="menuitem"
      className="hold-menu-item"
      aria-disabled={disabled || undefined}
      onClick={() => !disabled && onPick(run)}
    >
      {text}
    </button>
  );
  const sep = (key: string) => <div key={key} className="hold-menu-sep" role="separator" />;
  let items: ReactNode[];
  if ("path" in menu) {
    const { path } = menu;
    const at = favoriteAt(favorites, path);
    items = [
      item("Ouvrir", () => openRow(path, "here")),
      item("Ouvrir dans un nouvel onglet", () => openRow(path, "tab")),
      ...(split ? [item("Ouvrir dans l’autre volet", () => openRow(path, "other"))] : []),
      sep("s1"),
      at
        ? item("Retirer des favoris", () => send("favorite_edit", favoriteEdit({ op: "remove", at })))
        : item("Ajouter aux favoris", () => send("favorite_edit", favoriteEdit({ op: "add", path, after: null }))),
    ];
  } else if ("connection" in menu) {
    // (a connection's: where it opens, review PR 6)
    const { connection } = menu;
    items = [
      item("Ouvrir", () => openConnection(connection, "here")),
      item("Ouvrir dans un nouvel onglet", () => openConnection(connection, "tab")),
      ...(split ? [item("Ouvrir dans l’autre volet", () => openConnection(connection, "other"))] : []),
    ];
  } else {
    const { section } = menu;
    const sections = view.settings.sections;
    const at = section === null ? -1 : sections.findIndex((s) => s.id === section);
    items = [
      ...(section !== null
        ? [
            item("Monter", () => apply({ key: "sidebarMove", value: { id: section, to: "up" } }), at <= 0),
            item("Descendre", () => apply({ key: "sidebarMove", value: { id: section, to: "down" } }), at >= sections.length - 1),
            sep("s0"),
          ]
        : []),
      ...sections.map((s) => (
        <button
          key={s.id}
          type="button"
          role="menuitemcheckbox"
          aria-checked={s.shown}
          className="hold-menu-item"
          onClick={() => onPick(() => apply({ key: "sidebarSectionShown", value: { id: s.id, on: !s.shown } }))}
        >
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" className="hold-side-tick">
            <path d={TICK} />
          </svg>
          {SECTION_TITLES[s.id]}
        </button>
      )),
      sep("s1"),
      view.settings.side === "right"
        ? item("Placer à gauche", () => apply({ key: "sidebarSide", value: "left" }))
        : item("Placer à droite", () => apply({ key: "sidebarSide", value: "right" })),
      item("Masquer la barre latérale", onHide),
      item("Tous les réglages…", onSettings),
    ];
  }
  return (
    <div
      ref={box}
      role="menu"
      aria-label={"path" in menu ? "Dossier" : "connection" in menu ? "Connexion" : "Barre latérale"}
      className="hold-menu hold-side-menu"
      style={{ position: "fixed", ...place }}
      onKeyDown={onKey}
      onMouseDown={(event) => event.stopPropagation()}
    >
      {items}
    </div>
  );
}
