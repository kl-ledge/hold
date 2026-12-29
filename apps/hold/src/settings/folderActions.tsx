import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { canDrop, folderName, parentOf, rebased, shownPath } from "../lib/folders";

/** The folders folded in the list, and what moves them. */
export interface Folds {
  folded: ReadonlySet<string>;
  toggle: (path: string) => void;
  /**
   * Waits for Rust to rename or move the folder `path`: its fold and those inside it follow.
   * @returns What Rust answers, its new path (`null`: refused).
   */
  carry: <T extends string | null>(path: string, call: Promise<T>) => Promise<T>;
  /** Waits for Rust to remove the folder `path`: its fold goes, those inside it follow to its parent. */
  drop: (path: string, call: Promise<void>) => Promise<void>;
}

/**
 * The folders folded by a click on their title: the window's own, nothing is saved. One gone from the snapshot is
 * forgotten, unless Rust is about to say where it went: its answer and the snapshot travel separately.
 * @param groups - The folders, from the snapshot.
 * @returns The folds.
 */
export function useFolds(groups: readonly string[]): Folds {
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const asked = useRef(0);
  useEffect(() => {
    if (asked.current === 0) setFolded((f) => ([...f].every((g) => groups.includes(g)) ? f : new Set([...f].filter((g) => groups.includes(g)))));
  }, [groups]);
  const toggle = useCallback((path: string) => {
    setFolded((f) => {
      const next = new Set(f);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  }, []);
  const follow = async <T,>(call: Promise<T>, move: (folds: string[], answer: T) => string[]): Promise<T> => {
    asked.current += 1;
    try {
      const answer = await call;
      setFolded((f) => new Set(move([...f], answer)));
      return answer;
    } finally {
      asked.current -= 1;
    }
  };
  return {
    folded,
    toggle,
    carry: (path, call) => follow(call, (folds, to) => (to === null ? folds : folds.map((f) => rebased(f, path, to)))),
    drop: (path, call) => follow(call, (folds) => folds.filter((f) => f !== path).map((f) => rebased(f, path, parentOf(path)))),
  };
}

/** The menu's pictures (mockup `reglages-connexions`). */
const ICONS = {
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  newFolder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12 10.5v5M9.5 13h5",
  plus: "M12 5v14M5 12h14",
  pen: "M4 20h4L19 9l-4-4L4 16z",
  arrow: "M4 12h15M14 7l5 5-5 5",
  bin: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
  more: "M5 12h.01M12 12h.01M19 12h.01",
};

/**
 * One of the folders' pictures.
 * @param props - `name`.
 * @returns The picture.
 */
export function FolderIcon({ name }: { name: keyof typeof ICONS }) {
  return (
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
      <path d={ICONS[name]} />
    </svg>
  );
}

/** Where a folder's menu opens: under the button `opener`, by its right edge or not, or where the right click was. */
export interface FolderMenuAt {
  path: string;
  opener: HTMLElement;
  x: number;
  y: number;
  /** `x` is the menu's right edge. */
  right: boolean;
}

/** The room kept between the menu and the window's edge. */
const EDGE = 4;

/**
 * A folder's menu (spec « Les dossiers »); « Déplacer vers… » puts the places allowed in its entries' stead. ↑ ↓, Début
 * and Fin move, Échap or a click elsewhere closes it.
 * @param props - `at`; `groups`, the folders; `onClose`, `back` when the keyboard goes back to its button; `onNewFolder`,
 * `onNewConnection`, `onRename`, `onMove` (`null`: to the root) and `onRemove`, once it is closed.
 * @returns The menu.
 */
export function FolderMenu({
  at,
  groups,
  onClose,
  onNewFolder,
  onNewConnection,
  onRename,
  onMove,
  onRemove,
}: {
  at: FolderMenuAt;
  groups: readonly string[];
  onClose: (back: boolean) => void;
  onNewFolder: () => void;
  onNewConnection: () => void;
  onRename: () => void;
  onMove: (into: string | null) => void;
  onRemove: () => void;
}) {
  const { path, opener } = at;
  const ref = useRef<HTMLDivElement>(null);
  const [moving, setMoving] = useState(false);
  const [place, setPlace] = useState({ left: at.x, top: at.y });
  const places = [null, ...groups].filter((g) => canDrop(path, g));

  // in the window, whatever its size and what it shows
  useLayoutEffect(() => {
    const menu = ref.current;
    if (!menu) return;
    const { width, height } = menu.getBoundingClientRect();
    const within = (from: number, size: number, room: number) => Math.max(EDGE, Math.min(from, room - size - EDGE));
    setPlace({ left: within(at.right ? at.x - width : at.x, width, window.innerWidth), top: within(at.y, height, window.innerHeight) });
    menu.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  }, [at, moving]);

  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    // (its own button closes it by its click)
    const away = (e: Event) => {
      if (!(e.target instanceof Node) || !(ref.current?.contains(e.target) || opener.contains(e.target))) close.current(false);
    };
    // (the list scrolls under it, or the window changes: it is no longer by its folder)
    const wheel = (e: Event) => !ref.current?.contains(e.target as Node) && close.current(true);
    const resize = () => close.current(true);
    document.addEventListener("mousedown", away);
    document.addEventListener("wheel", wheel);
    window.addEventListener("resize", resize);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("wheel", wheel);
      window.removeEventListener("resize", resize);
    };
  }, [opener]);

  const onKeyDown = (e: KeyboardEvent) => {
    const all = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const on = all.indexOf(document.activeElement as HTMLElement);
    const to = { ArrowDown: on + 1, ArrowUp: on - 1 + all.length, Home: 0, End: all.length - 1 }[e.key];
    if (to !== undefined) {
      e.preventDefault();
      all[to % all.length]?.focus();
    } else if (e.key === "Escape") {
      e.preventDefault();
      onClose(true);
    } else if (e.key === "Tab") onClose(true); // (then Tab goes on from its button)
  };
  const entry = (icon: keyof typeof ICONS, text: string, act: () => void, off = false) => (
    <button
      key={text}
      type="button"
      role="menuitem"
      tabIndex={-1}
      className="hold-menu-item"
      title={moving ? text : undefined}
      aria-disabled={off || undefined}
      onClick={() => !off && act()}
    >
      <FolderIcon name={icon} />
      <span>{text}</span>
    </button>
  );
  /** Closes the menu, then acts. */
  const then = (act: () => void) => () => {
    onClose(true);
    act();
  };
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={moving ? `Déplacer ${folderName(path)} vers` : shownPath(path)}
      className="hold-menu hold-conn-menu"
      style={place}
      onKeyDown={onKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      {moving ? (
        places.map((g) =>
          entry(
            "folder",
            g === null ? "À la racine" : shownPath(g),
            then(() => onMove(g)),
          ),
        )
      ) : (
        <>
          {entry("newFolder", "Nouveau sous-dossier", then(onNewFolder))}
          {entry("plus", "Nouvelle connexion ici", then(onNewConnection))}
          <div role="separator" className="hold-menu-sep" />
          {entry("pen", "Renommer", then(onRename))}
          {entry("arrow", "Déplacer vers…", () => setMoving(true), places.length === 0)}
          <div role="separator" className="hold-menu-sep" />
          {entry("bin", "Supprimer le dossier", then(onRemove))}
        </>
      )}
    </div>
  );
}

/**
 * A folder's name, edited in its place. Entrée keeps it, or shows Rust's refusal under it; leaving the field keeps it
 * too, or gives the old name back; Échap gives it back.
 * @param props - `path`; `onRename`, asks Rust, whose refusal is thrown; `onDone`, once it is over: the folder's path when
 * the keyboard is still there, `null` when it went elsewhere.
 * @returns The field.
 */
export function FolderNameField({
  path,
  onRename,
  onDone,
}: {
  path: string;
  onRename: (name: string) => Promise<string>;
  onDone: (path: string | null) => void;
}) {
  const id = useId();
  const ref = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(folderName(path));
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const left = useRef(false);
  const over = useRef(false);
  useLayoutEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  // (under the field, it may be under the window's edge)
  const refusalRef = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => refusalRef.current?.scrollIntoView?.({ block: "nearest" }), [refusal]);

  const done = (at: string) => {
    if (over.current) return;
    over.current = true;
    onDone(left.current ? null : at);
  };
  const keep = () => {
    if (over.current || busy) return;
    if (name.trim() === folderName(path)) {
      done(path);
      return;
    }
    setBusy(true);
    onRename(name).then(done, (error: unknown) => {
      const text = typeof error === "string" ? error : "";
      if (!text) console.error("connection_folder_rename failed", error);
      if (left.current || !text) {
        done(path);
        return;
      }
      setBusy(false);
      setRefusal(text);
    });
  };
  return (
    <span className="hold-conn-rename">
      <input
        ref={ref}
        className="hold-set-input"
        aria-label="Nom du dossier"
        aria-invalid={refusal !== null || undefined}
        aria-describedby={refusal !== null ? id : undefined}
        spellCheck={false}
        readOnly={busy}
        value={name}
        onChange={(e) => {
          setName(e.target.value);
          setRefusal(null);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            keep();
          } else if (e.key === "Escape") {
            e.preventDefault();
            if (!busy) done(path);
          }
        }}
        onBlur={(e) => {
          // (the whole window left: the field still has the keyboard)
          if (document.activeElement === e.currentTarget) return;
          left.current = true;
          keep();
        }}
      />
      {refusal !== null && (
        <span ref={refusalRef} id={id} role="alert" className="hold-conn-refusal">
          {refusal}
        </span>
      )}
    </span>
  );
}
