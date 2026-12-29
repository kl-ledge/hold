import { FLAT_TIP } from "../lib/flat";
import { type CSSProperties, type Ref, useLayoutEffect, useRef, useState } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Action, Copied, TabView } from "../lib/snapshot";
import { remotePlace } from "../lib/remote";
import { CopiedLight } from "./CopiedLight";
import { KIND_ICONS } from "./DrivesMenu";

/** The 14 px stroke icons of the path line. */
const ICONS = {
  back: <path d="M15 18l-6-6 6-6" />,
  forward: <path d="M9 18l6-6-6-6" />,
  parent: <path d="M12 19V5M5 12l7-7 7 7" />,
};

/**
 * A 26 px navigation button, greyed when it leads nowhere.
 * @param props - `label` (its name), `icon`, `enabled`, `onClick`.
 * @returns The button.
 */
function NavButton({ label, icon, enabled, onClick }: { label: string; icon: keyof typeof ICONS; enabled: boolean; onClick: () => void }) {
  return (
    <button type="button" className="hold-nav" aria-label={label} title={label} disabled={!enabled} onClick={onClick}>
      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
        {ICONS[icon]}
      </svg>
    </button>
  );
}

/**
 * Ctrl L: the path line as a field holding the path, all selected. Enter goes to what is typed
 * (Rust expands `%NAME%`, reads `d:`, refuses a relative path); Escape, the « Annuler » button or
 * leaving it for another place in the window give the path line back. While it has the focus
 * the key table's keys do not run (see `keyboard.ts`), but for Enter and Escape which are its own.
 * @param props - `tab`, the active tab's view.
 * @returns The field.
 */
function PathField({ tab }: { tab: TabView }) {
  const ref = useRef<HTMLInputElement>(null);
  const [text, setText] = useState(tab.path);
  useLayoutEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  const cancel = () => send("cancel_edit", intents.cancelEdit(tab.id));
  return (
    <label className="hold-pathfield">
      <input
        ref={ref}
        type="text"
        aria-label="Chemin"
        spellCheck={false}
        autoComplete="off"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            send("navigate", intents.navigate(tab.id, text));
          } else if (e.key === "Escape") {
            e.preventDefault();
            cancel();
          }
        }}
        onBlur={() => {
          // (the window losing the focus keeps the field, as Alt Tab and back)
          if (document.hasFocus()) cancel();
        }}
      />
      <button type="button" className="hold-pathfield-esc" onMouseDown={(e) => e.preventDefault()} onClick={cancel}>
        Annuler
      </button>
    </label>
  );
}

/**
 * The pane's path line, 38 px, left to right: Précédent, Suivant, Parent, the favourites' star
 * (full when the folder is a favourite; it opens the favourites menu), the path in Geist
 * Mono with each segment a link to its folder (the last one in full ink, and the last to be
 * cut when the pane is narrow) and `*.*` (a field instead with Ctrl L), the free space (inside an archive, what it is), and the view switch (Détails, Icônes). The first
 * segment, the drive (`D:`, `\\nas\partage`), is a chip with a chevron that opens the drives
 * popup.
 * @param props - `tab` (the active tab's view), `act` (runs an action on the active pane),
 * `drivesOpen` (the drives popup is open), `onDrives` (opens or closes it), `chipRef` (the
 * drive's chip, which the popup hangs under), `favoritesOpen` (the favourites menu is open),
 * `onFavorites` (opens or closes it), `starRef` (the star, which the menu hangs under), `flash` (what was just copied as
 * text from the tab: the path lights up when it is the folder), `lost` (the pane's connection is lost: a coral dot on the chip).
 * @returns The path line.
 */
export function PathLine({
  tab,
  act,
  drivesOpen = false,
  onDrives = () => {},
  chipRef,
  favoritesOpen = false,
  onFavorites = () => {},
  starRef,
  flash = null,
  lost = false,
}: {
  tab: TabView;
  act: (action: Action) => void;
  drivesOpen?: boolean;
  onDrives?: () => void;
  chipRef?: Ref<HTMLButtonElement>;
  favoritesOpen?: boolean;
  onFavorites?: () => void;
  starRef?: Ref<HTMLButtonElement>;
  flash?: Copied | null;
  lost?: boolean;
}) {
  const light = flash?.what.kind === "folder" ? <CopiedLight key={flash.seq} /> : null;
  const [root, ...folders] = tab.crumbs;
  // a remote folder: the kind's icon in the chip, `/` between the segments (sources distantes)
  const place = remotePlace(tab.path);
  const sep = place ? "/" : "\\";
  const last = folders.at(-1);
  // too long a path: the folders between the drive and the last one give way, the first ones first
  // (each shrinks a hundred times more than the next), down to a letter and « … »
  const between = folders.slice(0, -1);
  const note = tab.archive ?? tab.free;
  const folder = (c: TabView["crumbs"][number], more: string, style?: CSSProperties) => (
    <button
      type="button"
      className={`hold-crumb${more}`}
      style={style}
      title={`Aller à ${c.path}`}
      onClick={() => send("navigate", intents.navigate(tab.id, c.path))}
    >
      {c.name}
    </button>
  );
  return (
    <div className="hold-pathline">
      <div role="group" aria-label="Navigation" className="hold-navs">
        <NavButton label="Précédent" icon="back" enabled={tab.canBack} onClick={() => act("back")} />
        <NavButton label="Suivant" icon="forward" enabled={tab.canForward} onClick={() => act("forward")} />
        <NavButton label="Dossier parent" icon="parent" enabled={tab.canParent} onClick={() => act("parent")} />
      </div>
      <button
        ref={starRef}
        type="button"
        className={`hold-nav hold-star${tab.favorite ? " is-favorite" : ""}${favoritesOpen ? " is-open" : ""}`}
        aria-label="Favoris"
        title="Favoris"
        aria-haspopup="menu"
        aria-expanded={favoritesOpen}
        onClick={onFavorites}
      >
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
          <path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z" />
        </svg>
      </button>
      {tab.editing ? (
        <PathField key={tab.id} tab={tab} />
      ) : tab.results ? (
        // a search's results: the magnifier and « Résultats » in the chip, the search in words
        <span className="hold-crumbs">
          {light}
          <button
            ref={chipRef}
            type="button"
            className={`hold-crumb is-root is-results${drivesOpen ? " is-open" : ""}`}
            aria-haspopup="menu"
            aria-expanded={drivesOpen}
            title="Résultats de recherche"
            onClick={onDrives}
          >
            <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" className="hold-crumb-glass">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <span className="hold-crumb-name">Résultats</span>
            <svg aria-hidden="true" width="8" height="8" viewBox="0 0 10 10" className="hold-crumb-chevron">
              <path d="M2 3.5l3 3 3-3" />
            </svg>
          </button>
          <span className="hold-results-line" title={tab.results.line}>
            {tab.results.line}
          </span>
        </span>
      ) : (
        <span
          className="hold-crumbs"
          onClick={(e) => {
            // the empty area right of the segments, and the *.* ending the path: Ctrl L's field
            const target = e.target as HTMLElement;
            if (target === e.currentTarget || target.classList.contains("hold-crumb-tail")) act("editPath");
          }}
        >
          {light}
          {tab.flat && (
            <span className="hold-flat-chip" role="img" aria-label={FLAT_TIP} title={FLAT_TIP}>
              <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24">
                <path d="M4 6h16M4 12h16M4 18h16" />
              </svg>
              <span>À plat</span>
            </span>
          )}
          {root && (
            <>
              <button
                ref={chipRef}
                type="button"
                className={`hold-crumb is-root${place ? " is-remote" : ""}${drivesOpen ? " is-open" : ""}`}
                aria-haspopup="menu"
                aria-expanded={drivesOpen}
                title={place ? `Lecteurs et connexions · ${root.name}` : "Lecteurs"}
                style={{ minWidth: `calc(${Math.min(root.name.length, 6)}ch + 11px)` }}
                onClick={onDrives}
              >
                {place && (
                  <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" className="hold-crumb-kind">
                    {KIND_ICONS[place.kind]}
                  </svg>
                )}
                <span className="hold-crumb-name">{root.name}</span>
                {lost && <span role="img" aria-label="Connexion perdue" className="hold-crumb-lost" />}
                <svg aria-hidden="true" width="8" height="8" viewBox="0 0 10 10" className="hold-crumb-chevron">
                  <path d="M2 3.5l3 3 3-3" />
                </svg>
              </button>
              <span className="hold-crumb-sep">{sep}</span>
            </>
          )}
          {between.length > 0 && (
            <span
              className="hold-crumbs-between"
              // (the web view leaves a folder seen in part where it is)
              onFocus={(e) => e.target.scrollIntoView?.({ block: "nearest", inline: "nearest" })}
            >
              {between.map((c, n) => (
                <span key={c.path} className="hold-crumb-wrap">
                  {folder(c, "", { flexShrink: 100 ** Math.min(between.length - 1 - n, 15), minWidth: `${Math.min(c.name.length, 2)}ch` })}
                  <span className="hold-crumb-sep">{sep}</span>
                </span>
              ))}
            </span>
          )}
          {last && (
            <>
              {folder(last, " is-last")}
              <span className="hold-crumb-sep">{sep}</span>
            </>
          )}
          <span className="hold-crumb-sep hold-crumb-tail">{tab.flat ? "**\\*.*" : "*.*"}</span>
        </span>
      )}
      {note !== null && (
        <span className="hold-free" title={note}>
          {note}
        </span>
      )}
      <div role="group" aria-label="Affichage" className="hold-views">
        <button
          type="button"
          className="hold-view"
          aria-pressed={tab.view === "details"}
          aria-label="Vue détails"
          title="Détails"
          onClick={() => act("viewDetails")}
        >
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" strokeLinecap="round">
            <path d="M9 6h12M9 12h12M9 18h12" />
            <path d="M4 6h.01M4 12h.01M4 18h.01" strokeWidth="3" />
          </svg>
        </button>
        <button
          type="button"
          className="hold-view"
          aria-pressed={tab.view === "icons"}
          aria-label="Vue icônes"
          title="Icônes"
          onClick={() => act("viewIcons")}
        >
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" strokeLinejoin="round">
            <rect x="3" y="3" width="7" height="7" rx="1.5" />
            <rect x="14" y="3" width="7" height="7" rx="1.5" />
            <rect x="3" y="14" width="7" height="7" rx="1.5" />
            <rect x="14" y="14" width="7" height="7" rx="1.5" />
          </svg>
        </button>
      </div>
    </div>
  );
}
