import { useState, type ReactNode } from "react";
import { iconUrl } from "../lib/icons";
import type { Action, ShortcutView } from "../lib/snapshot";

/** The functions with a picture of their own; the others share one. */
const PICTURES: Partial<Record<string, ReactNode>> = {
  multiRename: <path d="M4 20h4L19 9l-4-4L4 16zM13 7l4 4" />,
  diskUsage: (
    <>
      <path d="M12 3a9 9 0 1 0 9 9h-9z" />
      <path d="M16 3.5A9 9 0 0 1 20.5 8H16z" />
    </>
  ),
  compareFolders: <path d="M8 5L4 9l4 4M4 9h12M16 11l4 4-4 4M20 15H8" />,
  compress: <path d="M4 8l8-4 8 4v8l-8 4-8-4zM4 8l8 4 8-4M12 12v8" />,
};

/** A line picture of 16 px. */
const Picture = ({ children }: { children: ReactNode }) => (
  <span className="sc-pic">
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
      {children}
    </svg>
  </span>
);

/**
 * A function's picture, on the toolbar and in the window that adds one.
 * @param props - `action`.
 * @returns The picture.
 */
export function FunctionIcon({ action }: { action: Action | null }) {
  const own = typeof action === "string" ? PICTURES[action] : undefined;
  return (
    <Picture>
      {own ?? (
        <>
          <circle cx="12" cy="12" r="8" />
          <path d="M10 9l4 3-4 3" />
        </>
      )}
    </Picture>
  );
}

/** « + ». */
export const PlusIcon = () => (
  <Picture>
    <path d="M12 5v14M5 12h14" />
  </Picture>
);

/** « » ». */
export const MoreIcon = () => (
  <Picture>
    <path d="M6 7l5 5-5 5M13 7l5 5-5 5" />
  </Picture>
);

/**
 * A shortcut's picture: a function's, or the program's own icon, a plain window until it comes or when it has none.
 * @param props - `item`, the shortcut.
 * @returns The picture.
 */
export function ShortcutIcon({ item }: { item: ShortcutView }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (item.kind === "function") return <FunctionIcon action={item.action} />;
  if (item.icon === null || item.icon === failed) {
    return (
      <Picture>
        <path d="M5 5h14v14H5zM5 10h14" />
      </Picture>
    );
  }
  return (
    <span className="sc-pic is-app">
      <img alt="" width={16} height={16} draggable={false} src={iconUrl(item.icon, window.devicePixelRatio)} onError={() => setFailed(item.icon)} />
    </span>
  );
}
