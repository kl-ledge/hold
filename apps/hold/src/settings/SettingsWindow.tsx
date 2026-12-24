import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { filesFocus, settingsApply, settingsUndo } from "../lib/ipc";
import type { SettingChange, SettingsView, ThemeView } from "../lib/snapshot";
import { GEAR } from "./gear";
import { AT_REST, changeText, RELOADED, TOAST_MS } from "./footer";
import { rowMatches, SECTIONS, type Row, type SectionContext, type SectionId } from "./sections";

/**
 * Runs a call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}

/** What the bottom line shows for a while: a change, with Annuler when it can be undone, or the file read again. */
type Toast = { kind: "change"; text: string; undoable: boolean } | { kind: "reloaded" };

/**
 * The bottom line's toast: a change or a reading newer than the window's first snapshot shows for 8 s, or until the
 * next one.
 * @param settings - The settings.
 * @returns The toast, or `null` at rest.
 */
function useToast(settings: SettingsView): Toast | null {
  const lastSeq = settings.last?.seq ?? 0;
  const readSeq = settings.file.state === "reloaded" ? settings.file.seq : 0;
  const seen = useRef({ last: lastSeq, read: readSeq });
  const [toast, setToast] = useState<Toast | null>(null);
  useEffect(() => {
    let next: Toast | null = null;
    if (lastSeq > seen.current.last && settings.last) {
      next = { kind: "change", text: changeText(settings.last.change), undoable: settings.last.undoable };
    } else if (readSeq > seen.current.read) {
      next = { kind: "reloaded" };
    }
    seen.current = { last: lastSeq, read: readSeq };
    if (!next) return;
    setToast(next);
    const timer = window.setTimeout(() => setToast(null), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [lastSeq, readSeq, settings.last]);
  return toast;
}

/**
 * The Settings window (spec lot 6, « La fenêtre »; mockup `docs/mockups/lot-6/Parametres.dc.html`): its title bar, the
 * sections at left with « Chercher un réglage », the chosen section's form, and the bottom line. Every change is sent
 * at once (`settings_apply`); the bottom line says the last one with « Annuler » (`settings_undo`).
 * @param props - `settings` and `theme`, from the snapshot.
 * @returns The window's content.
 */
export function SettingsWindow({ settings, theme }: { settings: SettingsView; theme: ThemeView }) {
  const [current, setCurrent] = useState<SectionId>("general");
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const navRef = useRef<HTMLElement>(null);
  const mainRef = useRef<HTMLDivElement>(null);
  const toast = useToast(settings);

  const ctx: SectionContext = {
    settings,
    theme,
    locked: settings.file.state === "broken",
    apply: (change: SettingChange) => send("settings_apply", settingsApply(change)),
  };
  const built = SECTIONS.map((section) => ({
    section,
    blocks: section
      .blocks(ctx)
      .map((block) => ({ ...block, rows: block.rows.filter((row) => rowMatches(row, query)) }))
      .filter((block) => block.rows.length > 0),
  }));
  const found = new Set(built.filter((b) => b.blocks.length > 0).map((b) => b.section.id));
  const shown = built.find((b) => b.section.id === current);

  const go = (id: SectionId, focusNav = false) => {
    setCurrent(id);
    if (focusNav) navRef.current?.querySelector<HTMLElement>(`[data-section="${id}"]`)?.focus();
  };
  const step = (delta: number, focusNav: boolean) => {
    const i = SECTIONS.findIndex((s) => s.id === current);
    const next = SECTIONS[(i + delta + SECTIONS.length) % SECTIONS.length];
    if (next) go(next.id, focusNav);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && !e.altKey && e.key === "Tab") {
        e.preventDefault();
        step(e.shiftKey ? -1 : 1, document.activeElement?.closest("nav") != null);
      } else if (e.ctrlKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      } else if (e.key === "Escape" && !e.defaultPrevented) {
        e.preventDefault();
        send("close", getCurrentWindow().close());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  if (!shown) return null;

  const onNavKey = (e: ReactKeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      step(e.key === "ArrowDown" ? 1 : -1, true);
    }
  };
  const onSearchKey = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    const first = built.find((b) => b.blocks.length > 0);
    if (!first) return;
    setCurrent(first.section.id);
    // After the render that shows the section: the focus goes on its first found row.
    window.setTimeout(() => mainRef.current?.querySelector<HTMLElement>(".hold-set-row button:not(:disabled)")?.focus(), 0);
  };

  const footText = toast?.kind === "reloaded" ? RELOADED : toast?.kind === "change" ? toast.text : AT_REST;
  return (
    <div className="hold-settings">
      <SettingsTitleBar />
      <div className="hold-set-body">
        <nav ref={navRef} aria-label="Rubriques des paramètres" className="hold-set-nav" onKeyDown={onNavKey}>
          <label className="hold-set-search">
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              ref={searchRef}
              type="search"
              placeholder="Chercher un réglage"
              aria-label="Chercher un réglage"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={onSearchKey}
            />
          </label>
          {SECTIONS.map((s) => (
            <button
              key={s.id}
              type="button"
              data-section={s.id}
              aria-current={s.id === shown.section.id ? "page" : undefined}
              data-unfound={found.has(s.id) ? undefined : true}
              tabIndex={s.id === shown.section.id ? 0 : -1}
              className="hold-set-nav-item"
              onClick={() => go(s.id)}
            >
              {s.name}
            </button>
          ))}
        </nav>
        <main className="hold-set-main">
          <div className="hold-set-head">
            <h1>{shown.section.name}</h1>
            <p>{shown.section.lead}</p>
          </div>
          <div ref={mainRef} className="hold-set-form">
            {shown.blocks.map((block) => (
              <section key={block.name || "_"} className="hold-set-block">
                {block.name && <h2 className="hold-set-cap">{block.name}</h2>}
                {block.rows.map((row) => (
                  <SettingRow key={row.id} row={row} />
                ))}
              </section>
            ))}
          </div>
          <footer className="hold-set-foot">
            {toast && (
              <svg aria-hidden="true" className="hold-set-foot-ok" width="14" height="14" viewBox="0 0 24 24">
                <path d="M5 12.5l4.5 4.5L19 7.5" />
              </svg>
            )}
            <span className="hold-set-foot-text" data-toast={toast ? true : undefined} role="status">
              {footText}
            </span>
            {toast?.kind === "change" && toast.undoable && (
              <button type="button" className="hold-set-button" onClick={() => send("settings_undo", settingsUndo())}>
                Annuler
              </button>
            )}
          </footer>
        </main>
      </div>
    </div>
  );
}

/**
 * A form's line: its label (and sub-text) at left, its controls at right, the hint under them.
 * @param props - `row`.
 * @returns The line.
 */
function SettingRow({ row }: { row: Row }) {
  return (
    <div className="hold-set-row" data-row={row.id}>
      <span className="hold-set-label">
        <span>{row.label}</span>
        {row.sub && <span className="hold-set-sub">{row.sub}</span>}
      </span>
      <div className="hold-set-cell">
        <div className="hold-set-controls">{row.controls}</div>
        {row.hint && <span className="hold-set-hint">{row.hint}</span>}
      </div>
    </div>
  );
}

/**
 * The Settings window's 40 px title bar (mockup): the gear, « Paramètres », « Fichiers » (the files window to the
 * front, `files_focus`), Réduire and Fermer; no Agrandir. The empty part drags the window.
 * @returns The title bar.
 */
function SettingsTitleBar() {
  const win = getCurrentWindow();
  return (
    <header className="hold-titlebar hold-set-titlebar">
      <div className="hold-titlebar-grip hold-set-grip" data-tauri-drag-region>
        <svg aria-hidden="true" className="hold-titlebar-icon hold-set-gear" width="16" height="16" viewBox="0 0 24 24">
          <circle cx="12" cy="12" r="3" />
          <path d={GEAR} />
        </svg>
        <span className="hold-titlebar-name">Paramètres</span>
      </div>
      <button type="button" className="hold-set-files" onClick={() => send("files_focus", filesFocus())}>
        Fichiers
      </button>
      <div className="hold-set-drag" data-tauri-drag-region />
      <button type="button" className="hold-winbtn" aria-label="Réduire" onClick={() => send("minimize", win.minimize())}>
        <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
          <path d="M0 5h10" />
        </svg>
      </button>
      <button type="button" className="hold-winbtn hold-winbtn-close" aria-label="Fermer" onClick={() => send("close", win.close())}>
        <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
          <path d="M0 0l10 10M10 0L0 10" />
        </svg>
      </button>
    </header>
  );
}
