import type { ReactNode } from "react";
import type { FavoritesContext } from "./favorites";
import type { ChangeDetail } from "./footer";
import { about } from "./about";
import { ColorRulesList } from "./colorRules";
import { Columns } from "./columns";
import { TagNames } from "./tags";
import { KEYS_LEAD } from "./keys";
import { CONNECTIONS_LEAD, CONNECTIONS_LEAD_SHOWN } from "./connections";
import { archives, copies, favorites, search, viewer } from "./more";
import { ACCENT_TINTS } from "../lib/accent";
import { effectiveTerminal, HOSTS, knownSections, sameDistro, scaleText, shellName, SIDEBAR_FOLDERS, sortText, UI_SCALES } from "./facts";
import { SidebarSections } from "./sidebar";
import type {
  NewTabSortBy,
  AccentName,
  Installed,
  SectionId as BarSection,
  SettingChange,
  SettingsView,
  Terminal,
  ThemeView,
  UpdateView,
  WhatsNewNotes,
} from "../lib/snapshot";
import { Check, RowButton, Segmented, Select, Swatches, Toggle, type Choice, type Swatch } from "./controls";

/** What a section's rows read and send. */
export interface SectionContext {
  settings: SettingsView;
  theme: ThemeView;
  /** Sends one change (`settings_apply`). */
  apply: (change: SettingChange) => void;
  /** Nothing is saved while `settings.json` does not read (`broken`). */
  locked: boolean;
  /** Tells the bottom line what the next change is, beyond `last` (an exclusion added or taken out). */
  note: (detail: Partial<ChangeDetail>) => void;
  /** Favoris' choice and changes. */
  favorites: FavoritesContext;
  /** The folder of the files window's active pane (« Ajouter le dossier du volet »); `null` when unknown. */
  pane: string | null;
  /** Where Hold's own update stands (À propos). */
  update: UpdateView;
  /** The latest release's notes and the way to their page again (À propos); `null` without notes. */
  news: { latest: WhatsNewNotes | null; open: () => void };
}

/** One line of a form: its label at left, its controls at right, a grey sentence under them. */
export interface Row {
  id: string;
  label: string;
  /** The grey text under the label, when it helps. */
  sub?: string | undefined;
  /** Other words « Chercher un réglage » finds it by, not shown. */
  words?: string;
  /** The grey sentence under the controls, when the setting has a consequence that does not show. */
  hint?: string | undefined;
  controls: ReactNode;
  /** It works while settings.json does not read, when the others are greyed. */
  live?: boolean;
  /** A list under the controls (drives, folders, favourites), before the hint. */
  below?: ReactNode;
  /** The label above, the controls across the card: a list or an editor. */
  tall?: boolean;
  /** Only `below`, across the block, without a label (lot 8, the tags' names): the label is for « Chercher un réglage ». */
  wide?: boolean;
}

/** A card of rows under its title. */
export interface Block {
  name: string;
  rows: Row[];
  /** A class of its own, for a block laid out apart (lot 8: `hold-set-tags`). */
  className?: string;
}

/** The families of the list at left, each under its title. */
export type SectionFamily = "Apparence" | "Fichiers" | "Réseau" | "Clavier" | "Hold";

/** A section of the window. */
export interface Section {
  id: SectionId;
  name: string;
  /** Its family in the list at left; `null` for Général, alone at the head. */
  family: SectionFamily | null;
  /** The sentence under the title: what it sets. */
  lead: string;
  /** The lead as shown, when some of its words are drawn apart (Connexions: `\\serveur` in Geist Mono); `lead` stays its text. */
  leadShown?: ReactNode;
  blocks: (ctx: SectionContext) => Block[];
  /** « Rétablir cette rubrique » is offered (not in Favoris). */
  reset: boolean;
  /** The bottom line at rest, when the section has its own. */
  rest?: string;
}

export type SectionId =
  | "general"
  | "display"
  | "panes"
  | "connections"
  | "unsent"
  | "keptOld"
  | "sidebar"
  | "favorites"
  | "keys"
  | "copies"
  | "search"
  | "commandLine"
  | "archives"
  | "viewer"
  | "about";

/** Hold's accents, Berth's five; each swatch shows the tint of the theme in front (`accent.css`). */
export const ACCENTS: readonly Swatch<AccentName>[] = (Object.keys(ACCENT_TINTS) as (keyof typeof ACCENT_TINTS)[]).map((value) => ({
  value,
  name: ACCENT_TINTS[value].name,
  color: `var(--hold-swatch-${value})`,
}));

/**
 * What the Accent line says under « Comme Berth » (texts validated by the owner, qitem-human-answer-136a91e00826496fc27c).
 * @param theme - What both windows wear.
 * @returns The note.
 */
export function berthAccentNote(theme: ThemeView): string {
  if (theme.accent.kind === "berthWindowsUnread") return "Celui de Berth : la couleur de Windows, illisible ici ; corail en attendant";
  if (theme.accent.kind === "berth" && theme.accent.windows) return "Celui de Berth : la couleur de Windows";
  return "Celui de Berth";
}

/**
 * Whether the chosen host and shell are still on this PC; unknown (`null` terminals) is taken as there.
 * @param terminal - The chosen terminal.
 * @param installed - What this PC has.
 * @returns The host missing, the shell missing.
 */
export function terminalMissing(terminal: Terminal, installed: Installed | null): { host: boolean; shell: boolean } {
  if (!installed) return { host: false, shell: false };
  const host = terminal.host === "wt" && !installed.wt;
  // (WSL: its distribution, its case aside, or any when it names none; as Rust's `has_shell`, which Ctrl Alt T follows)
  const shell =
    (terminal.shell === "pwsh" && !installed.pwsh) ||
    (terminal.shell === "wsl" && (terminal.distro === null ? installed.distros.length === 0 : !sameDistro(terminal.distro, installed)));
  return { host, shell };
}

/** Under « Une lettre seule » sent to the command line while it is hidden (owner's decision A, 2026-12-24). */
export const LINE_HIDDEN_HINT = "La ligne de commande est masquée : les lettres filtrent le volet.";

const general: Section = {
  id: "general",
  name: "Général",
  family: null,
  reset: true,
  lead: "Le thème, ce que Hold ouvre au démarrage et l’accès des agents.",
  blocks: ({ settings, theme, apply, locked }) => {
    const v = settings.values;
    const berth = settings.berth !== null;
    const followsBerth = berth && v.theme === "berth";
    const themes = [
      ...(berth ? ([["berth", "Comme Berth"]] as const) : []),
      ["system", "Comme Windows"],
      ["light", "Clair"],
      ["dark", "Sombre"],
    ] as const;
    return [
      {
        name: "Thème",
        rows: [
          {
            id: "theme",
            label: "Thème",
            hint: followsBerth ? "Berth est installé : Hold prend son thème et son accent, et les suit quand ils changent." : undefined,
            controls: (
              <Segmented
                label="Thème"
                options={themes}
                // Without Berth, « Comme Berth » is not offered and reads as Windows'.
                value={v.theme === "berth" && !berth ? "system" : v.theme}
                disabled={locked}
                onPick={(value) => apply({ key: "theme", value })}
              />
            ),
          },
          {
            id: "accent",
            label: "Accent",
            sub: "Curseur, volet actif, fichiers marqués",
            controls: (
              <>
                <Swatches
                  label="Accent"
                  swatches={ACCENTS}
                  value={v.accent ?? "coral"}
                  disabled={locked || followsBerth}
                  onPick={(value) => apply({ key: "accent", value })}
                />
                {followsBerth && <span className="hold-set-note">{berthAccentNote(theme)}</span>}
              </>
            ),
          },
        ],
      },
      {
        name: "Démarrage",
        rows: [
          {
            id: "startupTabs",
            label: "À l’ouverture",
            controls: (
              <Segmented
                label="À l’ouverture"
                options={[
                  ["restore", "Rouvrir les onglets de la dernière fois"],
                  ["home", "Un onglet sur le dossier personnel"],
                ]}
                value={v.startup.tabs}
                disabled={locked}
                onPick={(value) => apply({ key: "startupTabs", value })}
              />
            ),
          },
          {
            id: "startupPanes",
            label: "Volets",
            sub: "Ctrl\u00a0F11 change pendant le travail",
            controls: (
              <Segmented
                label="Volets"
                options={[
                  ["one", "Un volet"],
                  ["two", "Deux volets"],
                  ["last", "Comme la dernière fois"],
                ]}
                value={v.startup.panes}
                disabled={locked}
                onPick={(value) => apply({ key: "startupPanes", value })}
              />
            ),
          },
        ],
      },
      {
        name: "Agents",
        rows: [
          {
            id: "agents",
            label: "Accès des agents",
            sub: "Claude Code et les autres, WSL compris",
            // (nothing is written then: Rust keeps it for the run)
            live: true,
            hint: locked
              ? "settings.json ne se lit plus : ce choix vaut jusqu’à la fermeture de Hold."
              : settings.agentsForRun
                ? `Ce choix vaut jusqu’à la fermeture de Hold : ensuite, settings.json ${v.agents ? "ne laisse pas" : "laisse"} entrer les agents.`
                : "Les agents de ce PC copient, rangent et cherchent par Hold, sans toucher à vos volets. Une suppression définitive vous est toujours demandée.",
            controls: <Toggle label="Accès des agents" on={v.agents} onFlip={(value) => apply({ key: "agents", value })} />,
          },
        ],
      },
    ];
  },
};

const display: Section = {
  id: "display",
  name: "Affichage",
  family: "Apparence",
  reset: true,
  lead: "La taille de l’interface, les colonnes des volets en vue Détails et les couleurs des fichiers.",
  blocks: (ctx) => {
    const { settings, apply, locked } = ctx;
    return [
      {
        name: "Interface",
        rows: [
          {
            id: "uiScale",
            label: "Taille de l’interface",
            sub: "Ctrl\u00a0= et Ctrl\u00a0- la changent aussi, Ctrl\u00a00 revient à 100\u00a0%",
            controls: (
              <Segmented
                label="Taille de l’interface"
                options={UI_SCALES.map((scale) => [scale, scaleText(scale)] as const)}
                value={settings.values.display.uiScale}
                disabled={locked}
                onPick={(value) => apply({ key: "uiScale", value })}
              />
            ),
          },
        ],
      },
      {
        name: "Liste",
        rows: [
          {
            id: "showHidden",
            label: "Fichiers cachés et système",
            sub: "Ctrl\u00a0H",
            controls: (
              <Toggle
                label="Fichiers cachés et système"
                on={settings.values.showHidden}
                disabled={locked}
                onFlip={(value) => apply({ key: "showHidden", value })}
              />
            ),
          },
          {
            id: "columns",
            tall: true,
            label: "Colonnes",
            sub: "Cochées\u00a0: affichées. Glisser pour l’ordre.",
            controls: null,
            below: <Columns ctx={ctx} />,
          },
        ],
      },
      {
        name: "Couleurs des fichiers",
        rows: [
          {
            id: "colorRules",
            tall: true,
            label: "Règles",
            sub: "La première règle qui s’applique colore le nom",
            controls: (
              <Toggle
                label="Couleurs des fichiers"
                on={settings.values.display.colorRules.enabled}
                disabled={locked}
                onFlip={(enabled) => {
                  ctx.note({ rule: null });
                  apply({ key: "colorRules", value: { ...settings.values.display.colorRules, enabled } });
                }}
              />
            ),
            below: <ColorRulesList ctx={ctx} />,
          },
        ],
      },
      {
        name: "Étiquettes",
        className: "hold-set-tags",
        rows: [
          {
            id: "tagNames",
            label: "Étiquettes",
            wide: true,
            live: true,
            controls: null,
            below: <TagNames />,
          },
        ],
      },
    ];
  },
};

const panes: Section = {
  id: "panes",
  name: "Volets et onglets",
  family: "Apparence",
  reset: true,
  lead: "Comment s’ouvrent les volets, les onglets et les dossiers.",
  blocks: ({ settings, apply, locked }) => {
    const p = settings.values.panes;
    return [
      {
        name: "Volets",
        rows: [
          {
            id: "newTabView",
            label: "Vue d’un nouvel onglet",
            controls: (
              <Segmented
                label="Vue d’un nouvel onglet"
                options={[
                  ["details", "Détails"],
                  ["icons", "Icônes"],
                ]}
                value={p.newTabView}
                disabled={locked}
                onPick={(value) => apply({ key: "newTabView", value })}
              />
            ),
          },
          {
            id: "newTabSort",
            label: "Tri d’un nouvel onglet",
            controls: (
              <Select
                label="Tri d’un nouvel onglet"
                choices={SORTS}
                value={`${p.newTabSort.by}:${p.newTabSort.desc ? "desc" : "asc"}`}
                width={200}
                disabled={locked}
                onPick={(key) => {
                  const [by, way] = key.split(":");
                  apply({ key: "newTabSort", value: { by: by as NewTabSortBy, desc: way === "desc" } });
                }}
              />
            ),
          },
        ],
      },
      {
        name: "Onglets",
        rows: [
          {
            id: "newTabPath",
            label: "Nouvel onglet (Ctrl\u00a0T)",
            controls: (
              <Segmented
                label={"Nouvel onglet (Ctrl\u00a0T)"}
                options={[
                  ["same", "Sur le même dossier"],
                  ["home", "Sur le dossier personnel"],
                ]}
                value={p.newTabPath}
                disabled={locked}
                onPick={(value) => apply({ key: "newTabPath", value })}
              />
            ),
          },
          {
            id: "newTabAt",
            label: "Position",
            controls: (
              <Segmented
                label="Position"
                options={[
                  ["afterActive", "Après l’onglet actif"],
                  ["end", "À la fin"],
                ]}
                value={p.newTabAt}
                disabled={locked}
                onPick={(value) => apply({ key: "newTabAt", value })}
              />
            ),
          },
          {
            id: "shortcutBar",
            label: "Barre de raccourcis",
            sub: "Vos fonctions et vos programmes, sous la barre de titre",
            controls: (
              <Toggle
                label="Barre de raccourcis"
                on={settings.values.shortcutBar}
                disabled={locked}
                onFlip={(value) => apply({ key: "shortcutBar", value })}
              />
            ),
          },
          {
            id: "functionBar",
            label: "Barre des touches de fonction",
            sub: "F3 Voir … F8 Supprimer, sous les volets",
            controls: (
              <Toggle
                label="Barre des touches de fonction"
                on={settings.values.functionBar}
                disabled={locked}
                onFlip={(value) => apply({ key: "functionBar", value })}
              />
            ),
          },
        ],
      },
      {
        name: "Lettres tapées dans un volet",
        rows: [
          {
            id: "letters",
            label: "Une lettre seule",
            hint:
              "La lettre ouvre le badge Filtre. Comme Total Commander, elle peut aller dans la ligne de commande ; Ctrl\u00a0Alt\u00a0lettre saute au nom." +
              // (a hidden line takes no letter: they go to the quick filter, App.tsx `lettersFor`)
              (settings.values.letters === "commandLine" && !settings.values.commandLine.visible ? ` ${LINE_HIDDEN_HINT}` : ""),
            controls: (
              <Segmented
                label="Une lettre seule"
                options={[
                  ["quickFilter", "Filtre le volet"],
                  ["commandLine", "Va dans la ligne de commande"],
                  ["quickJump", "Saute au nom"],
                ]}
                value={settings.values.letters}
                disabled={locked}
                onPick={(value) => apply({ key: "letters", value })}
              />
            ),
          },
        ],
      },
    ];
  },
};

/** The eight entries of Tri d'un nouvel onglet, by column then ascending and descending (`Liste.dc.html`). */
const SORTS: readonly Choice<string>[] = (["name", "ext", "modified", "size"] as const).flatMap((by) =>
  [false, true].map((desc) => ({ value: `${by}:${desc ? "desc" : "asc"}`, text: sortText(by, desc) })),
);

/**
 * The first list of Terminal: « Terminal Windows » when it is on this PC (or chosen, then « (introuvable) »), and
 * « Console Windows », always there.
 * @param terminal - The chosen terminal.
 * @param installed - What this PC has, `null` until found.
 * @returns The entries.
 */
export function hostChoices(terminal: Terminal, installed: Installed | null): Choice<Terminal["host"]>[] {
  const missing = terminalMissing(terminal, installed);
  const wt = installed?.wt === true || terminal.host === "wt";
  return [...(wt ? [{ value: "wt" as const, text: HOSTS.wt, missing: missing.host }] : []), { value: "console" as const, text: HOSTS.console }];
}

/** A shell as a list entry's value: `pwsh`, `powershell`, `cmd`, `wsl` (the default distribution, `distro: null`) or `wsl:Ubuntu`. */
type ShellKey = string;

/**
 * The entry's value of a terminal's shell.
 * @param terminal - The terminal.
 * @returns `wsl:Ubuntu`, `pwsh`…
 */
export function shellKey(terminal: Terminal): ShellKey {
  return terminal.shell === "wsl" && terminal.distro !== null ? `wsl:${terminal.distro}` : terminal.shell;
}

/**
 * The shell an entry stands for.
 * @param key - The entry's value.
 * @returns The shell and, for a distribution, its name.
 */
export function shellOf(key: ShellKey): Pick<Terminal, "shell" | "distro"> {
  if (key.startsWith("wsl:")) return { shell: "wsl", distro: key.slice(4) };
  return { shell: key as Terminal["shell"], distro: null };
}

/**
 * The second list of Terminal: « PowerShell 7 » when it is on this PC, « Windows PowerShell » and « Invite de
 * commandes », always there, then a line per WSL distribution; the chosen one stays, « (introuvable) », once gone.
 * @param terminal - The chosen terminal.
 * @param installed - What this PC has, `null` until found.
 * @returns The entries.
 */
export function shellChoices(terminal: Terminal, installed: Installed | null): Choice<ShellKey>[] {
  const missing = terminalMissing(terminal, installed).shell;
  const chosen = shellKey(terminal);
  const entry = (t: Terminal): Choice<ShellKey> => {
    const key = shellKey(t);
    return { value: key, text: shellName(t), missing: key === chosen && missing };
  };
  const list: Choice<ShellKey>[] = [];
  if (installed?.pwsh === true || chosen === "pwsh") list.push(entry({ host: "wt", shell: "pwsh", distro: null }));
  list.push(entry({ host: "wt", shell: "powershell", distro: null }), entry({ host: "wt", shell: "cmd", distro: null }));
  const distros = [...(installed?.distros ?? [])];
  if (terminal.shell === "wsl" && terminal.distro !== null && !sameDistro(terminal.distro, installed)) distros.push(terminal.distro);
  for (const distro of distros) list.push(entry({ host: "wt", shell: "wsl", distro }));
  if (chosen === "wsl") list.push(entry(terminal));
  return list;
}

/**
 * What Historique says of the command history: « 50 dernières commandes » (the most), « 12 dernières commandes »,
 * « La dernière commande », « Aucune commande ».
 * @param count - How many commands it holds.
 * @returns The note.
 */
export function historyText(count: number): string {
  if (count === 0) return "Aucune commande";
  if (count === 1) return "La dernière commande";
  return `${count} dernières commandes`;
}

const commandLine: Section = {
  id: "commandLine",
  name: "Ligne de commande",
  family: "Clavier",
  reset: true,
  lead: "La ligne sous les volets, et le terminal ouvert dans le dossier.",
  blocks: ({ settings, apply, locked }) => {
    const c = settings.values.commandLine;
    const terminal = effectiveTerminal(c.terminal, settings.terminals);
    return [
      {
        name: "",
        rows: [
          {
            id: "commandLine",
            label: "Ligne de commande",
            sub: "Affichée sous les volets",
            controls: <Toggle label="Ligne de commande" on={c.visible} disabled={locked} onFlip={(value) => apply({ key: "commandLine", value })} />,
          },
          {
            id: "terminal",
            label: "Terminal (Ctrl\u00a0Alt\u00a0T)",
            hint: "Ouvert dans le dossier du volet actif.",
            controls: (
              <>
                <Select
                  label="Hôte du terminal"
                  choices={hostChoices(terminal, settings.terminals)}
                  value={terminal.host}
                  width={240}
                  disabled={locked}
                  onPick={(host) => apply({ key: "terminal", value: { ...terminal, host } })}
                />
                <Select
                  label="Shell"
                  choices={shellChoices(terminal, settings.terminals)}
                  value={shellKey(terminal)}
                  width={200}
                  disabled={locked}
                  onPick={(key) => apply({ key: "terminal", value: { host: terminal.host, ...shellOf(key) } })}
                />
              </>
            ),
          },
          {
            id: "commandHistory",
            label: "Historique",
            sub: "Ctrl\u00a0E, Ctrl\u00a0↓",
            controls: (
              <>
                <span className="hold-set-note">{historyText(settings.values.commandHistory)}</span>
                <RowButton disabled={locked || settings.values.commandHistory === 0} onClick={() => apply({ key: "commandHistory", value: [] })}>
                  Effacer
                </RowButton>
              </>
            ),
          },
        ],
      },
    ];
  },
};

/** Barre latérale (mockup `barre-laterale`, « Les réglages »): shown, its side, its sections, then the settings of those checked. */
const sidebar: Section = {
  id: "sidebar",
  name: "Barre latérale",
  family: "Apparence",
  reset: true,
  lead: "Vos favoris, vos dossiers et vos lecteurs à côté des volets, toujours sous les yeux.",
  blocks: ({ settings, apply, locked, ...rest }) => {
    const s = settings.values.sidebar;
    const shown = (id: BarSection) => knownSections(s.sections).some((x) => x.id === id && x.shown);
    const rows: Row[] = [
      {
        id: "sidebarSections",
        tall: true,
        label: "Sections",
        sub: "Dans l’ordre de la barre",
        controls: <SidebarSections ctx={{ settings, apply, locked, ...rest }} />,
        hint: "Glissez une ligne, ou Alt\u00a0↑ et Alt\u00a0↓, pour changer l’ordre.",
      },
    ];
    if (shown("folders"))
      rows.push({
        id: "sidebarFolders",
        label: "Dossiers",
        controls: (
          <>
            {SIDEBAR_FOLDERS.map((f) => (
              <Check
                key={f.id}
                text={f.name}
                on={s.folders[f.id]}
                disabled={locked}
                onFlip={(on) => apply({ key: "sidebarFolder", value: { id: f.id, on } })}
              />
            ))}
          </>
        ),
      });
    if (shown("drives"))
      rows.push({
        id: "sidebarDriveSpace",
        label: "Espace libre des lecteurs",
        controls: (
          <Segmented
            label="Espace libre des lecteurs"
            options={[
              ["gauge", "Jauge et chiffres"],
              ["number", "Chiffres"],
              ["none", "Masqué"],
            ]}
            value={s.driveSpace}
            disabled={locked}
            onPick={(value) => apply({ key: "sidebarDriveSpace", value })}
          />
        ),
      });
    if (shown("recents"))
      rows.push({
        id: "sidebarRecents",
        label: "Dossiers récents",
        controls: (
          <Segmented
            label="Dossiers récents"
            options={[
              [5, "5"],
              [10, "10"],
              [15, "15"],
            ]}
            value={s.recents}
            disabled={locked}
            onPick={(value) => apply({ key: "sidebarRecents", value })}
          />
        ),
      });
    return [
      {
        name: "",
        rows: [
          {
            id: "sidebarVisible",
            label: "Afficher la barre latérale",
            sub: "Ctrl\u00a0Maj\u00a0B change pendant le travail",
            controls: (
              <Toggle
                label="Afficher la barre latérale"
                on={s.visible}
                disabled={locked}
                onFlip={(value) => apply({ key: "sidebarVisible", value })}
              />
            ),
          },
          {
            id: "sidebarSide",
            label: "Côté",
            controls: (
              <Segmented
                label="Côté"
                options={[
                  ["left", "À gauche"],
                  ["right", "À droite"],
                ]}
                value={s.side}
                disabled={locked}
                onPick={(value) => apply({ key: "sidebarSide", value })}
              />
            ),
          },
        ],
      },
      { name: "Contenu", rows },
    ];
  },
};

/** Raccourcis clavier: its own table, not a form (`keys.tsx`); « Tout rétablir » asks nothing. */
const keys: Section = {
  id: "keys",
  name: "Raccourcis clavier",
  family: "Clavier",
  lead: KEYS_LEAD,
  blocks: () => [],
  reset: false,
};

/** Connexions: its list and form (`connections.tsx`), not a form of rows (sources distantes, PR 5). */
const connections: Section = {
  id: "connections",
  name: "Connexions",
  family: "Réseau",
  lead: CONNECTIONS_LEAD,
  leadShown: CONNECTIONS_LEAD_SHOWN,
  blocks: () => [],
  reset: false,
};

/** « Modifications non renvoyées »: what F4 left to send back (`unsent.tsx`; maquette `sources-distantes/rubriques-f4`). */
const unsent: Section = {
  id: "unsent",
  name: "Modifications non renvoyées",
  family: "Réseau",
  lead: "Des fichiers ouverts sur un serveur par F4, modifiés, et que Hold n’a pas pu renvoyer avant de se fermer. Leur copie est gardée sur ce PC, Hold ne l’efface jamais sans votre choix, et il vous les propose à chaque lancement.",
  blocks: () => [],
  reset: false,
  rest: "↑ ↓ choisit · Entrée renvoie, ou ouvre la copie si la connexion a disparu, ou le dossier si la copie manque · Suppr abandonne, ou supprime le dossier",
};

/** « Anciens fichiers gardés »: what a replace on SFTP or FTP kept on the server (`keptOld.tsx`; maquette `rubriques-f4`). */
const keptOld: Section = {
  id: "keptOld",
  name: "Anciens fichiers gardés",
  family: "Réseau",
  lead: "Quand Hold remplace un fichier sur un serveur SFTP ou FTP, il garde l’ancien à côté, sous un nom caché. Il ne le supprime jamais seul : une modification faite entre-temps sur le serveur serait perdue.",
  blocks: () => [],
  reset: false,
  rest: "↑ ↓ choisit · Entrée ouvre le dossier · Suppr supprime l’ancien choisi",
};

/** The sections that exist only while SFTP is offered (maquette `rubriques-f4`: like the rest of F4 on a server). */
export const SFTP_SECTIONS: readonly SectionId[] = ["unsent", "keptOld"];

/** The sections of the window, in the order of the list: by family (spec `2026-12-29-hold-reglages-connexions`). */
export const SECTIONS: readonly Section[] = [
  general,
  display,
  sidebar,
  panes,
  favorites,
  copies,
  search,
  archives,
  viewer,
  connections,
  unsent,
  keptOld,
  keys,
  commandLine,
  about,
];

/**
 * Whether a row answers « Chercher un réglage »: its label, sub-text or `words` hold what was typed, case and accents ignored.
 * @param row - The row.
 * @param query - What was typed.
 * @returns It matches (an empty query matches everything).
 */
export function rowMatches(row: Pick<Row, "label" | "sub" | "words">, query: string): boolean {
  const q = fold(query.trim());
  if (!q) return true;
  return fold(`${row.label} ${row.sub ?? ""} ${row.words ?? ""}`).includes(q);
}

/**
 * Lower case without accents, and the typographic apostrophe as the plain one.
 * @param text - The text.
 * @returns It folded.
 */
function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/’/g, "'")
    .toLowerCase();
}

export { effectiveTerminal, HOSTS, shellName, sortText };
