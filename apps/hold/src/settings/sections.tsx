import type { ReactNode } from "react";
import type { AccentName, Installed, SettingChange, SettingsView, Terminal, ThemeView } from "../lib/snapshot";
import { RowButton, Segmented, Select, SelectBox, Swatches, Toggle, type Choice, type Swatch } from "./controls";

/** What a section's rows read and send. */
export interface SectionContext {
  settings: SettingsView;
  theme: ThemeView;
  /** Sends one change (`settings_apply`). */
  apply: (change: SettingChange) => void;
  /** Nothing is saved while `settings.json` does not read (`broken`). */
  locked: boolean;
}

/** One line of a form: its label at left (240 px), its controls at right, a grey sentence under them. */
export interface Row {
  id: string;
  label: string;
  /** The grey text under the label, when it helps. */
  sub?: string | undefined;
  /** The grey sentence under the controls, when the setting has a consequence that does not show. */
  hint?: string | undefined;
  controls: ReactNode;
}

/** A block titled in small capitals. */
export interface Block {
  name: string;
  rows: Row[];
}

/** A section of the window. */
export interface Section {
  id: SectionId;
  name: string;
  /** The sentence under the title: what it sets. */
  lead: string;
  blocks: (ctx: SectionContext) => Block[];
}

export type SectionId = "general" | "display" | "panes" | "commandLine";

/** Hold's six accents and their swatch (mockup `General.dc.html`). */
export const ACCENTS: readonly Swatch<AccentName>[] = [
  { value: "coral", name: "Corail", color: "#f27a63" },
  { value: "amber", name: "Ambre", color: "#e0a04f" },
  { value: "sage", name: "Sauge", color: "#7fae6e" },
  { value: "blue", name: "Bleu", color: "#5f9ec9" },
  { value: "lavender", name: "Lavande", color: "#9b86d6" },
  { value: "rose", name: "Rose", color: "#d0779f" },
];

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

/** « Terminal Windows » or « Console Windows ». */
export const HOSTS = { wt: "Terminal Windows", console: "Console Windows" } as const;

/**
 * The shell's name in its list (« Ubuntu (WSL) » for a distribution).
 * @param terminal - The chosen terminal.
 * @returns Its name.
 */
export function shellName(terminal: Terminal): string {
  switch (terminal.shell) {
    case "pwsh":
      return "PowerShell 7";
    case "powershell":
      return "Windows PowerShell";
    case "cmd":
      return "Invite de commandes";
    case "wsl":
      return `${terminal.distro ?? "WSL"} (WSL)`;
  }
}

/**
 * The terminal Ctrl Alt T opens when none is chosen (`null`): Terminal Windows and PowerShell 7 when they are on this
 * PC, else the console and Windows PowerShell, which always are (spec, « Ligne de commande »).
 * @param chosen - The setting, `null` for none chosen.
 * @param installed - What this PC has, `null` until found.
 * @returns The terminal the lists show.
 */
export function effectiveTerminal(chosen: Terminal | null, installed: Installed | null): Terminal {
  if (chosen) return chosen;
  return { host: installed?.wt ? "wt" : "console", shell: installed?.pwsh ? "pwsh" : "powershell", distro: null };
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
  const shell =
    (terminal.shell === "pwsh" && !installed.pwsh) ||
    (terminal.shell === "wsl" && terminal.distro !== null && !installed.distros.includes(terminal.distro));
  return { host, shell };
}

const general: Section = {
  id: "general",
  name: "Général",
  lead: "Le thème, l’import depuis Total Commander et ce que Hold ouvre au démarrage.",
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
            sub: "Ctrl F11 change pendant le travail",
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
    ];
  },
};

const display: Section = {
  id: "display",
  name: "Affichage",
  lead: "Les colonnes des volets en vue Détails, la taille du texte et les couleurs des fichiers.",
  blocks: ({ settings, apply, locked }) => [
    {
      name: "Liste",
      rows: [
        {
          id: "textSize",
          label: "Taille du texte",
          sub: "Ctrl = et Ctrl - la changent aussi",
          controls: (
            <Segmented
              label="Taille du texte"
              options={[
                ["small", "Petite"],
                ["normal", "Normale"],
                ["large", "Grande"],
              ]}
              value={settings.values.display.textSize}
              disabled={locked}
              onPick={(value) => apply({ key: "textSize", value })}
            />
          ),
        },
        {
          id: "showHidden",
          label: "Fichiers cachés et système",
          sub: "Ctrl H",
          controls: (
            <Toggle
              label="Fichiers cachés et système"
              on={settings.values.showHidden}
              disabled={locked}
              onFlip={(value) => apply({ key: "showHidden", value })}
            />
          ),
        },
      ],
    },
  ],
};

const panes: Section = {
  id: "panes",
  name: "Volets et onglets",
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
            // The open list and its entries wait for design-ux (qitem-20261224102312-5791ee9bc28a6cc1, points 9 and 10).
            controls: <SelectBox label="Tri d’un nouvel onglet" text={sortText(p.newTabSort.by, p.newTabSort.desc)} width={200} />,
          },
        ],
      },
      {
        name: "Onglets",
        rows: [
          {
            id: "newTabPath",
            label: "Nouvel onglet (Ctrl T)",
            controls: (
              <Segmented
                label="Nouvel onglet (Ctrl T)"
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
            hint: "Comme Total Commander : la lettre va dans la ligne de commande, Ctrl Alt lettre saute au nom.",
            controls: (
              <Segmented
                label="Une lettre seule"
                options={[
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

/**
 * The closed sort list's text. Only « Nom, croissant » is drawn; the other entries wait for design-ux.
 * @param by - The column.
 * @param desc - Descending.
 * @returns « Nom, croissant ».
 */
export function sortText(by: string, desc: boolean): string {
  const column = { name: "Nom", ext: "Ext.", modified: "Date", size: "Taille" }[by] ?? by;
  return `${column}, ${desc ? "décroissant" : "croissant"}`;
}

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
  if (terminal.shell === "wsl" && terminal.distro !== null && !distros.includes(terminal.distro)) distros.push(terminal.distro);
  for (const distro of distros) list.push(entry({ host: "wt", shell: "wsl", distro }));
  if (chosen === "wsl") list.push(entry(terminal));
  return list;
}

const commandLine: Section = {
  id: "commandLine",
  name: "Ligne de commande",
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
            label: "Terminal (Ctrl Alt T)",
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
            sub: "Ctrl E, Ctrl ↓",
            controls: (
              <>
                {/* The count's wording waits for design-ux (point 12): the mockup draws the full history. */}
                <span className="hold-set-note">{settings.values.commandHistory} dernières commandes</span>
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

/** The sections this window has so far, in the order of the list (spec, « La fenêtre »). */
export const SECTIONS: readonly Section[] = [general, display, panes, commandLine];

/**
 * Whether a row answers « Chercher un réglage »: its label or sub-text holds the words, case and accents ignored.
 * @param row - The row.
 * @param query - What was typed.
 * @returns It matches (an empty query matches everything).
 */
export function rowMatches(row: Pick<Row, "label" | "sub">, query: string): boolean {
  const q = fold(query.trim());
  if (!q) return true;
  return fold(`${row.label} ${row.sub ?? ""}`).includes(q);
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
