import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { afterIntents } from "../lib/intentOrder";
import { matchKey, pressOf } from "../lib/keyboard";
import { useMedia } from "../lib/useNarrow";
import {
  favoriteEdit,
  filesFocus,
  keymapReset,
  settingsApply,
  settingsOpenFile,
  settingsSaveNow,
  settingsShowBackup,
  settingsShowFile,
  settingsUndo,
  uiScaleStep,
} from "../lib/ipc";
import type {
  ConnectionsView,
  KeptOldGroup,
  QuestionView,
  UnsentView,
  FavoriteAddress,
  FavoriteRow,
  KeyBinding,
  RemoteKind,
  SettingChange,
  SettingsSection,
  SettingsView,
  ThemeView,
  UpdateView,
  WhatsNewNotes,
} from "../lib/snapshot";
import { version } from "../../package.json";
import { WhatsNew } from "../views/WhatsNew";
import { resetCountOf, resetList, SECTION_NAMES, type FactContext } from "./facts";
import { afterRemoval, favoriteCount } from "./favorites";
import { AT_REST, BROKEN, changeText, NO_DETAIL, RELOADED, TOAST_MS, type ChangeDetail } from "./footer";
import { CLEARED, orphansText, useTagOrphans } from "./tags";
import { GEAR } from "./gear";
import { NOT_SAVED_REST, NOT_YET_SAVED, notSavedDetail, notSavedTitle } from "./notSaved";
import { keysRestText, KeysSection, rowFound } from "./keys";
import { ConnectionsSection, type LeaveGuard } from "./connections";
import { KeptOldSection } from "./keptOld";
import { NavIcon } from "./navIcons";
import { rowMatches, SECTIONS, SFTP_SECTIONS, type Row, type SectionContext, type SectionFamily, type SectionId } from "./sections";
import { UnsentSection } from "./unsent";

/**
 * Runs a call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}

/** Closes the window, once the changes just made have left it. */
const closeWindow = () => afterIntents(() => send("close", getCurrentWindow().close()));

/** What the bottom line shows for a while: a change, with Annuler when it can be undone, or the file read again. */
type Toast = { kind: "change"; text: string; undoable: boolean } | { kind: "reloaded" };

/**
 * The bottom line's toast: a change or a reading newer than the window's first snapshot shows for 8 s, or until the
 * next one. Once undone, a change says so without Annuler.
 * @param settings - The settings.
 * @param ctx - Berth and the terminals.
 * @param detail - What the view knows of the last change beyond `last`.
 * @returns The toast, or `null` at rest.
 */
function useToast(settings: SettingsView, ctx: FactContext, detail: ChangeDetail): Toast | null {
  const lastSeq = settings.last?.seq ?? 0;
  const readSeq = settings.file.state === "reloaded" ? settings.file.seq : 0;
  const seen = useRef({ last: lastSeq, read: readSeq });
  const [toast, setToast] = useState<Toast | null>(null);
  useEffect(() => {
    let next: Toast | null = null;
    const last = settings.last;
    if (lastSeq > seen.current.last && last) {
      next = { kind: "change", text: changeText(last, ctx, detail, settings.favorites), undoable: last.undoable && !last.undone };
    } else if (readSeq > seen.current.read) {
      next = { kind: "reloaded" };
    }
    seen.current = { last: lastSeq, read: readSeq };
    if (!next) return;
    setToast(next);
    const timer = window.setTimeout(() => setToast(null), TOAST_MS);
    return () => window.clearTimeout(timer);
    // (the texts are read when a change arrives; Berth or the terminals changing later do not show it again)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lastSeq, readSeq]);
  return toast;
}

/**
 * « 2 réglages trouvés pour « corbeille ». » (spec, « Compléments pour la PR 5 »).
 * @param count - The rows found in the section.
 * @param query - What was typed.
 * @returns The sentence under the title.
 */
function foundText(count: number, query: string): string {
  return count > 1 ? `${count} réglages trouvés pour « ${query} ».` : `${count} réglage trouvé pour « ${query} ».`;
}

/** Under 560 px of height, Raccourcis clavier opens scrolled to its search, this many px under the top (mockup `Raccourcis683x384`). */
const KEYS_SEARCH_GAP = 8;
/** No connection, before the snapshot has them. */
const NO_CONNECTIONS: ConnectionsView = { list: [], groups: [], sessions: [], trial: null, bastions: [], bastionsFolded: false, bastionTrial: null };
/** Hold's own update before the first check. */
const NOT_CHECKED: UpdateView = { state: "idle" };
/** Where the page scrolls with its head (settings.css, spec 0.8.1). */
const LOW = "(height < 560px)";

/** The step `ui_scale_step` takes for each key of Taille de l'interface. */
const SCALE_STEPS = { uiScaleUp: "up", uiScaleDown: "down", uiScaleReset: "reset" } as const;

/** The sections drawn by their own component, not as a form of cards. */
const OWN_PAGES: readonly SectionId[] = ["keys", "unsent", "keptOld"];

/**
 * The Settings window (spec lot 6, « La fenêtre » and « Compléments pour la PR 5 »; mockup
 * `docs/mockups/lot-6/Parametres.dc.html`): its title bar, the sections at left with « Chercher un réglage », the chosen
 * section's banners and form, and the bottom line. Every change is sent at once (`settings_apply`); the bottom line says
 * the last one with « Annuler » (`settings_undo`) and offers « Rétablir cette rubrique ». While `settings.json` does not
 * read, the controls are greyed and the line says it in red.
 * Ctrl =, Ctrl - and Ctrl 0 (or the keys they were changed to) change Taille de l'interface here too, as in the files
 * window (decision of the owner, 2026-12-24); both windows follow, the bottom line says it.
 * @param props - `settings`, `theme` and `keymap`, from the snapshot; `pane`, the active pane's folder; `update`, where
 * Hold's own update stands; `latest`, the latest release's notes, which À propos opens again over the window;
 * `connections` and `offered`, Connexions' list and the kinds offered; `openIn`, opens a
 * connection in the files window's active tab (`null` when there is none).
 * @returns The window's content.
 */
export function SettingsWindow({
  settings,
  theme,
  keymap = [],
  pane = null,
  update = NOT_CHECKED,
  latest = null,
  connections = NO_CONNECTIONS,
  offered = [],
  openIn = null,
  keptOld = [],
  unsent = [],
  question = null,
}: {
  settings: SettingsView;
  theme: ThemeView;
  keymap?: readonly KeyBinding[];
  pane?: string | null;
  update?: UpdateView;
  latest?: WhatsNewNotes | null;
  connections?: ConnectionsView;
  offered?: readonly RemoteKind[];
  openIn?: ((id: string) => void) | null;
  keptOld?: readonly KeptOldGroup[];
  unsent?: readonly UnsentView[];
  question?: QuestionView | null;
}) {
  // (« Modifications non renvoyées » and « Anciens fichiers gardés » exist only while SFTP is offered: maquette rubriques-f4)
  const sections = offered.includes("sftp") ? SECTIONS : SECTIONS.filter((s) => !SFTP_SECTIONS.includes(s.id));
  // their counters in the list at left; none at zero (maquette rubriques-f4)
  const waiting: Partial<Record<SectionId, number>> = {
    unsent: unsent.length,
    keptOld: keptOld.reduce((n, g) => n + g.items.length, 0),
  };
  const [current, setCurrent] = useState<SectionId>(settings.go ? "connections" : "general");
  // Connexions asks before its form changed is left (another section, the cross, Échap)
  const leaveGuard = useRef<LeaveGuard | null>(null);
  // and its Échap, on a page, goes back to its list
  const connectionsBack = useRef<(() => boolean) | null>(null);
  const guarded = (then: () => void) => {
    if (current === "connections" && leaveGuard.current?.(then)) return;
    then();
  };
  const closeGuarded = () => guarded(closeWindow);
  // « Quoi de neuf », opened again from À propos: the window alone knows it, and closing it tells Hold nothing
  const [reading, setReading] = useState(false);
  const news = reading ? latest : null;
  // the drives' window asks for Connexions (« Nouvelle connexion… », « Gérer les connexions… », F4): the section
  // opens, then goes there and says so (`settings_went`)
  const goSeq = settings.go?.seq ?? 0;
  useEffect(() => {
    if (goSeq === 0) return;
    setCurrent("connections");
    setReading(false);
  }, [goSeq]);
  const [query, setQuery] = useState("");
  const [confirm, setConfirm] = useState<SettingsSection | null>(null);
  const detail = useRef<ChangeDetail>(NO_DETAIL);
  const [removing, setRemoving] = useState<FavoriteRow | null>(null);
  const [selected, setSelected] = useState<FavoriteAddress | null>(null);
  const [editing, setEditing] = useState<FavoriteAddress | null>(null);
  // the first row is chosen while none is
  const firstFavorite = settings.favorites[0]?.at ?? null;
  if (selected === null && firstFavorite) setSelected(firstFavorite);
  // after a change of Favoris, its row is chosen; a group just created takes its name as a field (like F2)
  const lastSeq = settings.last?.seq ?? 0;
  const seenSeq = useRef(lastSeq);
  useEffect(() => {
    if (lastSeq <= seenSeq.current) return;
    seenSeq.current = lastSeq;
    const change = settings.last?.change;
    if (change?.key !== "favorite") return;
    const { kind, at } = change.value;
    if (settings.last?.undone) {
      // a row taken out comes back where it was; after another change undone, the first row is chosen
      setSelected(kind === "removed" ? at : null);
      return;
    }
    setSelected(kind === "removed" ? afterRemoval(settings.favorites, at) : at);
    if (kind === "groupCreated") setEditing(at);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lastSeq]);
  const resetButton = useRef<HTMLButtonElement>(null);
  const wasConfirming = useRef(false);
  // once the dialog is gone, the focus comes back to « Rétablir cette rubrique »
  useEffect(() => {
    if (wasConfirming.current && !confirm) resetButton.current?.focus();
    wasConfirming.current = confirm !== null;
  }, [confirm]);
  // and once « Retirer le groupe » is gone, to the tree
  const wasRemoving = useRef(false);
  useEffect(() => {
    if (wasRemoving.current && !removing) document.querySelector<HTMLElement>(".hold-set-tree")?.focus();
    wasRemoving.current = removing !== null;
  }, [removing]);
  // and once « Quoi de neuf » is gone, to « Revoir »
  const wasReading = useRef(false);
  useEffect(() => {
    if (wasReading.current && !news) document.querySelector<HTMLElement>('[data-row="news"] button')?.focus();
    wasReading.current = news !== null;
  }, [news]);
  const searchRef = useRef<HTMLInputElement>(null);
  const navRef = useRef<HTMLElement>(null);
  const mainRef = useRef<HTMLDivElement>(null);
  // under 560 px of height the page scrolls with its head: a section opens at its top, Raccourcis clavier at its
  // search, its title, lead and buttons just above (spec 0.8.1). Above 560 px the box has none (display: contents).
  // Raccourcis's search also when its lines arrive after the section opened, or when the window goes under 560 px with
  // it open (review-qa C7); neither moves another section's page, nor Raccourcis again once its lines are there
  const scrollRef = useRef<HTMLDivElement>(null);
  const low = useMedia(LOW);
  const keysReady = current === "keys" && Boolean(settings.keys);
  const keysLow = current === "keys" && low;
  useEffect(() => {
    const box = scrollRef.current;
    if (!box) return;
    const bar = current === "keys" ? box.querySelector<HTMLElement>(".hold-keys-bar") : null;
    box.scrollTop = bar ? bar.getBoundingClientRect().top - box.getBoundingClientRect().top + box.scrollTop - KEYS_SEARCH_GAP : 0;
  }, [current, keysReady, keysLow]);
  const facts: FactContext = {
    berth: settings.berth !== null,
    followsBerth: settings.berth !== null && settings.values.theme === "berth",
    terminals: settings.terminals,
  };
  const toast = useToast(settings, facts, detail.current);
  const broken = settings.file.state === "broken" ? settings.file : null;
  // the settings that cannot be saved (never with a broken file: its banner keeps the place)
  const notSaved = broken ? null : settings.notSaved;
  // Réessayer is greyed until Rust answers
  const [retrying, setRetrying] = useState(false);
  const retry = () => {
    setRetrying(true);
    settingsSaveNow()
      .catch((error: unknown) => console.error("settings_save_now failed", error))
      .finally(() => setRetrying(false));
  };
  // settings.json breaking while the dialog is open closes it: nothing can be put back any more
  if (confirm && broken) setConfirm(null);
  if (removing && broken) setRemoving(null);
  const edit = (change: Parameters<typeof favoriteEdit>[0]) => {
    // a move says whether the row stayed in its list (« Favori déplacé : … ») or changed of list
    if (change.op === "move") detail.current = { ...detail.current, movedWithin: change.at.slice(0, -1).join("/") === change.to.join("/") };
    send("favorite_edit", favoriteEdit(change));
  };

  const ctx: SectionContext = {
    settings,
    theme,
    locked: broken !== null,
    apply: (change: SettingChange) => send("settings_apply", settingsApply(change)),
    note: (more) => {
      detail.current = { ...detail.current, ...more };
    },
    favorites: {
      selected,
      select: setSelected,
      editing,
      setEditing,
      edit,
      askRemoveGroup: setRemoving,
    },
    pane,
    update,
    news: { latest, open: () => setReading(true) },
  };
  const searching = query.trim() !== "";
  const [keysFoot, setKeysFoot] = useState<string | null>(null);
  const built = sections.map((section) => {
    const blocks = section
      .blocks(ctx)
      .map((block) => ({ ...block, rows: block.rows.filter((row) => rowMatches(row, query)) }))
      .filter((block) => block.rows.length > 0);
    // (Raccourcis clavier has no form: its lines are its actions)
    const found =
      section.id === "keys"
        ? searching
          ? (settings.keys?.rows.filter((r) => rowFound(r, query)).length ?? 0)
          : 0
        : blocks.reduce((n, b) => n + b.rows.length, 0);
    return { section, blocks, found };
  });
  const shown = built.find((b) => b.section.id === current);
  // the list at left, its sections by family (they follow each other in `SECTIONS`); a family with none has no title
  const families: { name: SectionFamily | null; items: typeof built }[] = [];
  for (const item of built) {
    const last = families.at(-1);
    if (last && last.name === item.section.family) last.items.push(item);
    else families.push({ name: item.section.family, items: [item] });
  }

  const go = (id: SectionId, focusNav = false) => {
    if (id === current) return;
    guarded(() => {
      setCurrent(id);
      if (focusNav) navRef.current?.querySelector<HTMLElement>(`[data-section="${id}"]`)?.focus();
    });
  };
  const step = (delta: number, focusNav: boolean) => {
    const i = sections.findIndex((s) => s.id === current);
    const next = sections[(i + delta + sections.length) % sections.length];
    if (next) go(next.id, focusNav);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // a dialog keeps the keyboard: Échap closes it, not the window
      if (confirm || removing) return;
      // « Quoi de neuf » too; with the keyboard out of it (a click on the title bar), Échap still closes it
      if (news) {
        if (e.key === "Escape" && !e.defaultPrevented) {
          e.preventDefault();
          setReading(false);
        }
        return;
      }
      const press = pressOf(e);
      const action = matchKey(keymap, press);
      if (action === "uiScaleUp" || action === "uiScaleDown" || action === "uiScaleReset") {
        // a key with Ctrl acts anywhere in the window, « Chercher un réglage » included; one without Ctrl, chosen by
        // the user (a « + »), types its character in a text field, as in the files window
        const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
        if (typing && !press.ctrl) return;
        e.preventDefault();
        // Rust steps from its own size (two quick presses make two steps) and keeps Annuler; at a bound it changes nothing
        if (broken === null) send("ui_scale_step", uiScaleStep(SCALE_STEPS[action]));
      } else if (e.ctrlKey && !e.altKey && e.key === "Tab") {
        e.preventDefault();
        step(e.shiftKey ? -1 : 1, document.activeElement?.closest("nav") != null);
      } else if (e.ctrlKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        // in Connexions' list, Ctrl F goes to « Filtrer »
        const filter = current === "connections" ? document.querySelector<HTMLInputElement>(".hold-conn-filter input") : null;
        const field = filter ?? searchRef.current;
        field?.focus();
        field?.select();
      } else if (e.key === "Escape" && !e.repeat && !e.defaultPrevented) {
        e.preventDefault();
        if (current === "connections" && connectionsBack.current?.()) return;
        closeGuarded();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // (Affichage's tags on files not found: counted while it is the section shown)
  const { orphans, forget, cleared } = useTagOrphans(shown?.section.id === "display");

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
    const first = built.find((b) => b.found > 0);
    if (!first) return;
    guarded(() => setCurrent(first.section.id));
    // After the render that shows the section: the focus goes on its first found row.
    window.setTimeout(() => mainRef.current?.querySelector<HTMLElement>(".hold-set-row button:not(:disabled)")?.focus(), 0);
  };
  const clearSearch = () => {
    setQuery("");
    searchRef.current?.focus();
  };

  const section = shown.section.id;
  const lost = section === "display" && orphans > 0 && !broken && !toast;
  const resettable = shown.section.reset ? (section as SettingsSection) : null;
  const toReset = resettable ? settings.notDefault[resettable] : 0;
  const footText = broken
    ? BROKEN
    : toast?.kind === "reloaded"
      ? RELOADED
      : toast?.kind === "change" && toast.text
        ? notSaved
          ? `${toast.text} ${NOT_YET_SAVED}`
          : toast.text
        : section === "keys"
          ? (keysFoot ?? (notSaved ? NOT_SAVED_REST : ((settings.keys && keysRestText(settings.keys)) ?? AT_REST)))
          : notSaved
            ? NOT_SAVED_REST
            : lost
              ? orphansText(orphans)
              : cleared && section === "display"
                ? CLEARED
                : (section === "unsent" || section === "keptOld") && !waiting[section]
                  ? ""
                  : (shown.section.rest ?? AT_REST);
  const notes = section === "general" ? settings.notes.filter((n) => n.topic === "general") : [];
  return (
    <div className="hold-settings">
      <SettingsTitleBar onClose={closeGuarded} />
      {/* (under « Quoi de neuf », nothing takes a click or the keyboard) */}
      <div className="hold-set-body" inert={news !== null}>
        <nav ref={navRef} aria-label="Rubriques des paramètres" className="hold-set-nav">
          <label className="hold-set-search" data-typed={searching || undefined}>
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
            {query && (
              <button type="button" aria-label="Effacer" className="hold-set-search-clear" onClick={clearSearch}>
                ×
              </button>
            )}
          </label>
          {/* (a box of its own: it scrolls, the search stays) */}
          <div className="hold-set-nav-list">
            {families.map(({ name, items }) => {
              const buttons = items.map(({ section: s, found }) => (
                <button
                  key={s.id}
                  type="button"
                  data-section={s.id}
                  aria-current={s.id === section ? "page" : undefined}
                  data-unfound={searching && found === 0 ? true : undefined}
                  tabIndex={s.id === section ? 0 : -1}
                  className="hold-set-nav-item"
                  onClick={() => go(s.id)}
                  onKeyDown={onNavKey}
                >
                  <NavIcon id={s.id} />
                  <span className="hold-set-nav-name" title={s.name}>
                    {s.name}
                  </span>
                  {searching && found > 0 && <span className="hold-set-nav-badge">{found}</span>}
                  {!searching && (waiting[s.id] ?? 0) > 0 && (
                    <span className="hold-set-nav-badge" aria-label={`${waiting[s.id]} en attente`}>
                      {waiting[s.id]}
                    </span>
                  )}
                  {!searching && s.id === "keys" && settings.notDefault.keys > 0 && (
                    <span className="hold-set-nav-badge" title={settings.notDefault.keys > 1 ? `${settings.notDefault.keys} modifiés` : "1 modifié"}>
                      {settings.notDefault.keys}
                      {/* (the word goes under 840 px: « 2 », spec 0.8.1) */}
                      <span className="hold-set-nav-badge-word">{settings.notDefault.keys > 1 ? " modifiés" : " modifié"}</span>
                    </span>
                  )}
                </button>
              ));
              if (!name) return buttons;
              const title = `hold-set-family-${items[0]!.section.id}`;
              return (
                <div key={name} role="group" aria-labelledby={title} className="hold-set-nav-group">
                  <div id={title} className="hold-set-nav-family">
                    {name}
                  </div>
                  {buttons}
                </div>
              );
            })}
          </div>
        </nav>
        {/* (a form's page is centred; the pages with their own layout keep the whole width) */}
        <main className="hold-set-main" data-page={section === "connections" ? "connections" : OWN_PAGES.includes(section) ? "wide" : "form"}>
          {/* (a box of its own only under 560 px of height, where the head scrolls with the page: spec 0.8.1) */}
          <div ref={scrollRef} className="hold-set-scroll">
            {section !== "keys" && section !== "connections" && (
              <div className="hold-set-head">
                <h1>{shown.section.name}</h1>
                <p>{searching ? foundText(shown.found, query.trim()) : shown.section.lead}</p>
              </div>
            )}
            {broken && (
              <Banner
                tone="error"
                title="settings.json a été modifié hors de Hold et ne se lit plus. Hold ne l’écrase pas : réparez-le, et les réglages reviennent."
                detail={broken.reason}
              >
                <button type="button" className="hold-set-banner-button" data-primary onClick={() => send("settings_open_file", settingsOpenFile())}>
                  Ouvrir settings.json
                </button>
              </Banner>
            )}
            {notSaved && (
              <Banner tone="warn" title={notSavedTitle(notSaved)} detail={notSavedDetail(notSaved)}>
                <button type="button" className="hold-set-banner-button" data-primary disabled={retrying} onClick={retry}>
                  Réessayer
                </button>
                <button type="button" className="hold-set-banner-button" onClick={() => send("settings_show_file", settingsShowFile())}>
                  Ouvrir le dossier
                </button>
              </Banner>
            )}
            {section === "general" && settings.file.state === "setAside" && (
              <Banner
                tone="warn"
                title={`settings.json ne se lisait pas au lancement : Hold l’a mis de côté et a repris les réglages par défaut.${settings.values.agents ? "" : " L’accès des agents est éteint."}`}
                detail={settings.file.backup.split(/[\\/]/).pop() ?? settings.file.backup}
              >
                <button type="button" className="hold-set-banner-button" onClick={() => send("settings_show_backup", settingsShowBackup())}>
                  Ouvrir le dossier
                </button>
              </Banner>
            )}
            {notes.length > 0 && (
              <Banner
                tone="warn"
                title={
                  notes.length > 1
                    ? `${notes.length} réglages de settings.json n’ont pas été compris ; ils restent dans le fichier.`
                    : "1 réglage de settings.json n’a pas été compris ; il reste dans le fichier."
                }
                detail={notes.map((n) => n.text).join(" · ")}
              >
                <button type="button" className="hold-set-banner-button" onClick={() => send("settings_open_file", settingsOpenFile())}>
                  Ouvrir settings.json
                </button>
              </Banner>
            )}
            {section === "keys" && settings.keys && (
              <KeysSection
                ctx={{
                  keys: settings.keys,
                  notes: settings.notes,
                  locked: broken !== null,
                  onFoot: setKeysFoot,
                  openFile: () => send("settings_open_file", settingsOpenFile()),
                  title: shown.section.name,
                  lead: searching ? foundText(shown.found, query.trim()) : shown.section.lead,
                }}
              />
            )}
            {section === "connections" && (
              <ConnectionsSection
                connections={connections}
                offered={offered}
                go={settings.go}
                locked={broken !== null}
                openIn={openIn}
                guard={leaveGuard}
                back={connectionsBack}
              />
            )}
            {section === "unsent" && <UnsentSection items={unsent} question={question} locked={broken !== null} />}
            {section === "keptOld" && <KeptOldSection groups={keptOld} locked={broken !== null} close={closeWindow} />}
            <div
              ref={mainRef}
              hidden={section === "connections" || OWN_PAGES.includes(section)}
              className="hold-set-form"
              data-locked={broken ? true : undefined}
            >
              {shown.blocks.map((block) => (
                <section key={block.name || "_"} className={block.className ? `hold-set-block ${block.className}` : "hold-set-block"}>
                  {block.name && <h2 className="hold-set-cap">{block.name}</h2>}
                  <div className="hold-set-card">
                    {block.rows.map((row) => (
                      <SettingRow key={row.id} row={row} found={searching} locked={broken !== null} />
                    ))}
                  </div>
                </section>
              ))}
              {searching && shown.found === 0 && <p className="hold-set-none">Aucun réglage pour « {query.trim()} ».</p>}
            </div>
          </div>
          {/* (Connexions has its form's own bottom line: Tester, Annuler, Appliquer) */}
          <footer className="hold-set-foot" hidden={section === "connections"}>
            {toast && !broken && (
              <svg aria-hidden="true" className="hold-set-foot-ok" data-warn={notSaved ? true : undefined} width="14" height="14" viewBox="0 0 24 24">
                <path d="M5 12.5l4.5 4.5L19 7.5" />
              </svg>
            )}
            <span
              className="hold-set-foot-text"
              data-toast={toast && !broken ? true : undefined}
              data-error={broken ? true : undefined}
              role="status"
              title={typeof footText === "string" ? footText : undefined}
            >
              {footText}
            </span>
            {!broken && toast?.kind === "change" && toast.undoable && (
              <button type="button" className="hold-set-button" onClick={() => send("settings_undo", settingsUndo())}>
                Annuler
              </button>
            )}
            {lost && (
              <button type="button" className="hold-set-button" onClick={forget}>
                Les retirer
              </button>
            )}
            {!broken && section === "keys" && (
              <button
                type="button"
                className="hold-set-reset"
                disabled={(settings.keys?.changes ?? 0) === 0}
                onClick={() => send("keymap_reset", keymapReset(null))}
              >
                Tout rétablir
              </button>
            )}
            {!broken && resettable && (
              <button ref={resetButton} type="button" className="hold-set-reset" disabled={toReset === 0} onClick={() => setConfirm(resettable)}>
                Rétablir cette rubrique
              </button>
            )}
          </footer>
        </main>
      </div>
      {confirm && (
        <ResetDialog
          section={confirm}
          settings={settings}
          facts={facts}
          onCancel={() => setConfirm(null)}
          onReset={(count) => {
            detail.current = { ...detail.current, resetCount: count };
            setConfirm(null);
            send("settings_apply", settingsApply({ key: "reset", value: confirm }));
          }}
        />
      )}
      {removing && (
        <ConfirmDialog
          width={520}
          title={`Retirer le groupe « ${removing.name} » ?`}
          text={
            favoriteCount(removing.items ?? []) > 1
              ? `Ses ${favoriteCount(removing.items ?? [])} favoris sont retirés avec lui.`
              : "Son favori est retiré avec lui."
          }
          action="Retirer"
          onCancel={() => setRemoving(null)}
          onConfirm={() => {
            setRemoving(null);
            edit({ op: "remove", at: removing.at });
          }}
        />
      )}
      {/* (nothing comes in front of it: the window's dialogs are asked from what it covers) */}
      {news && <WhatsNew notes={[news]} installed={version} again behind={false} onClose={() => setReading(false)} />}
    </div>
  );
}

/**
 * A banner at the head of a section (mockups `Notes.dc.html`, `Casse.dc.html`): red while `settings.json` does not
 * read, amber for a note; the reader's detail under the title, in Geist Mono, as it is.
 * @param props - `tone`; `title`; `detail`; `children`, its buttons.
 * @returns The banner.
 */
function Banner({ tone, title, detail, children }: { tone: "error" | "warn"; title: string; detail: string; children: React.ReactNode }) {
  return (
    <div role={tone === "error" ? "alert" : "status"} className="hold-set-banner" data-tone={tone}>
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="9" />
        <path d="M12 8v5M12 16h.01" />
      </svg>
      <span className="hold-set-banner-text">
        <span className="hold-set-banner-title">{title}</span>
        <span className="hold-set-banner-detail">{detail}</span>
      </span>
      {children}
    </div>
  );
}

/**
 * « Rétablir la rubrique … ? » (mockup `Retablir.dc.html`): how many settings come back, each « avant → après », then
 * Annuler and Rétablir. Échap or Annuler closes it without changing anything.
 * @param props - `section`; `settings`; `facts`; `onCancel`; `onReset`, with how many settings come back.
 * @returns The dialog over the window.
 */
function ResetDialog({
  section,
  settings,
  facts,
  onCancel,
  onReset,
}: {
  section: SettingsSection;
  settings: SettingsView;
  facts: FactContext;
  onCancel: () => void;
  onReset: (count: number) => void;
}) {
  const list = resetList(section, settings.values, settings.defaults, facts, settings.drives);
  const count = resetCountOf(section, settings.notDefault[section], list.length);
  return (
    <ConfirmDialog
      width={560}
      title={`Rétablir la rubrique ${SECTION_NAMES[section]} ?`}
      text={
        count > 1
          ? `${count} réglages reviennent à leur valeur par défaut. Les autres rubriques ne changent pas.`
          : "1 réglage revient à sa valeur par défaut. Les autres rubriques ne changent pas."
      }
      action="Rétablir"
      onCancel={onCancel}
      onConfirm={() => onReset(count)}
    >
      <>
        {list.map((item) => (
          <div key={item.key} className="hold-set-dialog-item">
            <span aria-hidden="true" className="hold-set-dialog-mark">
              ↺
            </span>
            <span className="hold-set-dialog-name">{item.label}</span>
            <span className="hold-set-dialog-sum">
              {item.before} → {item.after}
            </span>
          </div>
        ))}
      </>
    </ConfirmDialog>
  );
}

/**
 * A dialog over the window that asks before doing (mockups `Retablir.dc.html`, `Groupe.dc.html`): its title, its text,
 * what it lists, then « La ligne du bas proposera Annuler. », Annuler and the action. It keeps the keyboard: Tab turns
 * between its buttons, Échap closes it.
 * @param props - `width`; `title`; `text`; `action`, the button that does it; `onCancel`; `onConfirm`; `children`.
 * @returns The dialog.
 */
function ConfirmDialog({
  width,
  title,
  text,
  action,
  onCancel,
  onConfirm,
  children,
}: {
  width: number;
  title: string;
  text: string;
  action: string;
  onCancel: () => void;
  onConfirm: () => void;
  children?: React.ReactNode;
}) {
  const actionRef = useRef<HTMLButtonElement>(null);
  const dialogRef = useRef<HTMLDivElement>(null);
  useEffect(() => actionRef.current?.focus(), []);
  // a focus gone outside (a click on the veil) comes back to it
  useEffect(() => {
    const back = (e: FocusEvent) => {
      if (!dialogRef.current?.contains(e.target as Node)) actionRef.current?.focus();
    };
    document.addEventListener("focusin", back);
    return () => document.removeEventListener("focusin", back);
  }, []);
  const onKeyDown = (e: ReactKeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      onCancel();
    } else if (e.key === "Tab") {
      const buttons = [...(dialogRef.current?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
      const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
      const next = buttons[(i + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length];
      e.preventDefault();
      next?.focus();
    }
  };
  return (
    <div className="hold-set-veil">
      <div role="dialog" aria-modal="true" aria-label={title} ref={dialogRef} className="hold-set-dialog" style={{ width }} onKeyDown={onKeyDown}>
        <div className="hold-set-dialog-head">
          <span className="hold-set-dialog-title">{title}</span>
          <span className="hold-set-dialog-text">{text}</span>
        </div>
        {/* (the list's place stays, empty, as in Groupe.dc.html) */}
        <div className="hold-set-dialog-items">{children}</div>
        <div className="hold-set-dialog-foot">
          <span className="hold-set-dialog-note">La ligne du bas proposera Annuler.</span>
          <button type="button" className="hold-set-dialog-button" onClick={onCancel}>
            Annuler
          </button>
          <button ref={actionRef} type="button" className="hold-set-dialog-button" data-primary onClick={onConfirm}>
            {action}
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * A form's line: its label (and sub-text) at left, its controls at right, the hint under them; found by « Chercher un
 * réglage », it wears the accent's wash.
 * @param props - `row`; `found`, shown as a search's result; `locked`, settings.json does not read: greyed, but for a
 * line that works all the same.
 * @returns The line.
 */
function SettingRow({ row, found, locked }: { row: Row; found: boolean; locked: boolean }) {
  if (row.wide)
    return (
      <div className="hold-set-wide" data-row={row.id} data-found={found || undefined} aria-disabled={(locked && !row.live) || undefined}>
        {row.below}
      </div>
    );
  return (
    <div
      className="hold-set-row"
      data-row={row.id}
      data-tall={row.tall || undefined}
      data-found={found || undefined}
      aria-disabled={(locked && !row.live) || undefined}
    >
      <span className="hold-set-label">
        <span>{row.label}</span>
        {row.sub && <span className="hold-set-sub">{row.sub}</span>}
      </span>
      <div className="hold-set-cell">
        <div className="hold-set-controls">{row.controls}</div>
        {row.below}
        {row.hint && <span className="hold-set-hint">{row.hint}</span>}
      </div>
    </div>
  );
}

/**
 * The Settings window's 40 px title bar (mockup): the gear, « Paramètres », « Fichiers » (the files window to the
 * front, `files_focus`), Réduire and Fermer; no Agrandir. The empty part drags the window.
 * @param props - `onClose`, Fermer (Connexions may ask first).
 * @returns The title bar.
 */
function SettingsTitleBar({ onClose }: { onClose: () => void }) {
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
      <button type="button" className="hold-winbtn hold-winbtn-close" aria-label="Fermer" onClick={onClose}>
        <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
          <path d="M0 0l10 10M10 0L0 10" />
        </svg>
      </button>
    </header>
  );
}
