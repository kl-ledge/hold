import { ACCENT_TINTS } from "../lib/accent";
import type {
  ColumnId,
  DriveRow,
  FolderId,
  Installed,
  SectionId,
  SettingChange,
  SettingsSection,
  SettingsValues,
  SidebarPrefs,
  SidebarSection,
  Terminal,
  UiScale,
} from "../lib/snapshot";

/** What a setting's text depends on beyond its value. */
export interface FactContext {
  /** Berth is installed (« Comme Berth » is offered). */
  berth: boolean;
  /** The theme follows Berth (installed, and « Comme Berth » chosen): only then is an accent left to it. */
  followsBerth: boolean;
  /** What this PC has, for the terminal chosen by default. */
  terminals: Installed | null;
}

/** A simple setting: a variant of `SettingChange` but « Rétablir ». */
export type SettingKey = Exclude<SettingChange["key"], "reset">;

/** The settings « Rétablir cette rubrique » puts back, by section (dev-back's contract, 38dd9af); not the agents' access. */
export const SECTION_KEYS: Record<SettingsSection, readonly SettingKey[]> = {
  general: ["theme", "accent", "startupTabs", "startupPanes"],
  display: ["uiScale", "showHidden", "columns", "colorRules"],
  panes: ["newTabView", "newTabSort", "newTabPath", "newTabAt", "shortcutBar", "functionBar", "letters"],
  // (the sections' order, boxes and folds make one line, and each of Windows' folders its own; see `resetList`)
  sidebar: ["sidebarVisible", "sidebarSide", "sidebarWidth", "sidebarSectionShown", "sidebarFolder", "sidebarDriveSpace", "sidebarRecents"],
  commandLine: ["commandLine", "terminal"],
  copies: ["speedLimit", "verify", "deleteDefault", "confirmRecycle"],
  // (the drives, both lists as one row: the drives indexed now, then those indexed by default; see `resetList`)
  search: ["indexDrives", "indexExcluded"],
  archives: ["enterOpens", "archiveFormat", "archiveLevel", "deleteAfter", "rememberPasswords"],
  viewer: ["viewerWrap", "lineNumbers", "viewerEncoding", "editor"],
};

/** Each section's name, as the list writes it. */
export const SECTION_NAMES: Record<SettingsSection, string> = {
  general: "Général",
  display: "Affichage",
  panes: "Volets et onglets",
  sidebar: "Barre latérale",
  commandLine: "Ligne de commande",
  copies: "Copies",
  search: "Recherche et index",
  archives: "Archives",
  viewer: "Visionneuse",
};

/** Taille de l'interface's steps (decision of the owner, 2026-12-24); Rust zooms each window's webview to it. */
export const UI_SCALES: readonly UiScale[] = [100, 125, 150, 175, 200];

/**
 * A step of Taille de l'interface as its button and the footer write it: « 125 % », a no-break space before the sign.
 * @param scale - The step.
 * @returns Its text.
 */
export function scaleText(scale: UiScale): string {
  return `${scale}\u00a0%`;
}

/** Each column's name, as Affichage › Colonnes and the Details view's headers write it (mockup `affichage.png`, spec « Affichage »). */
export const COLUMN_NAMES: Record<ColumnId, string> = {
  name: "Nom",
  ext: "Ext.",
  size: "Taille",
  modified: "Modifié",
  attributes: "Attributs",
  git: "Git",
};

/** Each setting's label, as its row writes it. */
export const LABELS: Record<SettingKey, string> = {
  theme: "Thème",
  accent: "Accent",
  startupTabs: "À l’ouverture",
  startupPanes: "Volets",
  agents: "Accès des agents",
  uiScale: "Taille de l’interface",
  showHidden: "Fichiers cachés et système",
  columns: "Colonnes",
  colorRules: "Couleurs des fichiers",
  keys: "Raccourcis clavier",
  newTabView: "Vue d’un nouvel onglet",
  newTabSort: "Tri d’un nouvel onglet",
  newTabPath: "Nouvel onglet (Ctrl\u00a0T)",
  newTabAt: "Position",
  shortcutBar: "Barre de raccourcis",
  functionBar: "Barre des touches de fonction",
  letters: "Une lettre seule",
  commandLine: "Ligne de commande",
  terminal: "Terminal",
  editor: "Éditeur",
  commandHistory: "Historique",
  speedLimit: "Vitesse",
  verify: "Vérifier après la copie",
  deleteDefault: "F8 et Suppr",
  confirmRecycle: "Confirmer avant la corbeille",
  indexExcluded: "Exclus de l’index",
  indexDrives: "Lecteurs",
  indexSkipped: "Lecteurs",
  indexDrive: "Lecteurs",
  enterOpens: "Entrée sur une archive",
  archiveFormat: "Format",
  archiveLevel: "Compression",
  deleteAfter: "Supprimer les fichiers compressés",
  rememberPasswords: "Mots de passe des archives",
  viewerWrap: "Retour à la ligne",
  lineNumbers: "Numéros de ligne",
  viewerEncoding: "Encodage par défaut",
  searchHistory: "Dernières recherches",
  favorite: "Favoris",
  sidebarVisible: "Barre latérale",
  sidebarSide: "Côté",
  sidebarWidth: "Largeur",
  sidebarSectionShown: "Sections",
  sidebarSectionFolded: "Sections",
  sidebarConnectionsFolded: "Connexions",
  sidebarFavoritesFolded: "Favoris",
  bastionsFolded: "Bastions",
  sidebarMove: "Sections",
  sidebarFolder: "Dossiers",
  sidebarDriveSpace: "Espace libre des lecteurs",
  sidebarRecents: "Dossiers récents",
};

/** The sidebar's sections, as Paramètres › Barre latérale writes them (mockup `barre-laterale`, `SECTIONS`). */
export const SIDEBAR_SECTIONS: Record<SectionId, { name: string; note: string }> = {
  favorites: { name: "Favoris", note: "Vos dossiers et vos groupes" },
  folders: { name: "Dossiers", note: "Ceux de Windows : Bureau, Documents…" },
  drives: { name: "Lecteurs", note: "Disques, clés, réseau et WSL" },
  recents: { name: "Récents", note: "Les derniers dossiers ouverts" },
  connections: { name: "Connexions", note: "SFTP, S3, FTP et partages enregistrés" },
};

/** Windows' folders the sidebar may show, in the spec's order, by their French names. */
export const SIDEBAR_FOLDERS: readonly { id: FolderId; name: string }[] = [
  { id: "desktop", name: "Bureau" },
  { id: "documents", name: "Documents" },
  { id: "downloads", name: "Téléchargements" },
  { id: "pictures", name: "Images" },
  { id: "music", name: "Musique" },
  { id: "videos", name: "Vidéos" },
];

/**
 * The sections Hold knows, in their order, from `sidebar.sections` as written (an unknown entry is left out).
 * @param sections - `values.sidebar.sections`.
 * @returns The known sections.
 */
export function knownSections(sections: SidebarPrefs["sections"]): SidebarSection[] {
  return sections.filter((s): s is SidebarSection => typeof s.id === "string" && s.id in SIDEBAR_SECTIONS);
}

/**
 * The sections for the list of « Rétablir »: those shown, in their order, a folded one said so.
 * @param sections - The known sections.
 * @returns The text, « — » for none.
 */
function sectionsText(sections: readonly SidebarSection[]): string {
  const shown = sections.filter((s) => s.shown).map((s) => `${SIDEBAR_SECTIONS[s.id].name}${s.folded ? " (repliée)" : ""}`);
  return shown.join(", ") || "—";
}

/** The choices of the segmented rows, as their buttons write them. */
export const CHOICES: Partial<Record<SettingKey, Record<string, string>>> = {
  theme: { berth: "Comme Berth", system: "Comme Windows", light: "Clair", dark: "Sombre" },
  startupTabs: { restore: "Rouvrir les onglets de la dernière fois", home: "Un onglet sur le dossier personnel" },
  startupPanes: { one: "Un volet", two: "Deux volets", last: "Comme la dernière fois" },
  newTabView: { details: "Détails", icons: "Icônes" },
  newTabPath: { same: "Sur le même dossier", home: "Sur le dossier personnel" },
  newTabAt: { afterActive: "Après l’onglet actif", end: "À la fin" },
  letters: { quickFilter: "Filtre le volet", commandLine: "Va dans la ligne de commande", quickJump: "Saute au nom" },
  deleteDefault: { recycle: "Corbeille", permanent: "Définitivement" },
  enterOpens: { folder: "L’ouvre comme un dossier", program: "L’ouvre avec son programme" },
  archiveFormat: { zip: "ZIP", sevenZ: "7z", tarGz: "TAR", tarZst: "TAR.ZST" },
  archiveLevel: { fast: "Rapide", normal: "Normale", strong: "Forte" },
  rememberPasswords: { session: "Le temps de la session", never: "Jamais retenus" },
  sidebarSide: { left: "à gauche", right: "à droite" },
  sidebarDriveSpace: { gauge: "jauge et chiffres", number: "chiffres", none: "masqué" },
  viewerEncoding: {
    auto: "Détecter (UTF-8 sinon Windows-1252)",
    utf8: "UTF-8",
    utf16Le: "UTF-16 LE",
    utf16Be: "UTF-16 BE",
    windows1252: "Windows-1252",
  },
};

/** « Terminal Windows » or « Console Windows ». */
export const HOSTS = { wt: "Terminal Windows", console: "Console Windows" } as const;

/**
 * The shell's name in its list (« Ubuntu (WSL) » for a distribution).
 * @param terminal - The terminal.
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
      // (a distribution not named is the default one, which effectiveTerminal names: this is only for none installed,
      // « WSL » as Rust's `shell_name` and Ctrl Alt T's warning say it)
      return terminal.distro === null ? "WSL" : `${terminal.distro} (WSL)`;
  }
}

/**
 * The installed distribution of this name, its case aside (as Rust's `eq_ignore_ascii_case`).
 * @param name - The name, as written in settings.json.
 * @param installed - What this PC has, `null` until found.
 * @returns The name as `wsl -l` writes it, or `undefined` when none is installed under it.
 */
export function sameDistro(name: string, installed: Installed | null): string | undefined {
  const lower = name.toLowerCase();
  return installed?.distros.find((d) => d.toLowerCase() === lower);
}

/**
 * The terminal Ctrl Alt T opens when none is chosen (`null`): Terminal Windows and PowerShell 7 when they are on this
 * PC, else the console and Windows PowerShell, which always are (spec, « Ligne de commande »).
 * @param chosen - The setting, `null` for none chosen.
 * @param installed - What this PC has, `null` until found.
 * @returns The terminal the lists show.
 */
export function effectiveTerminal(chosen: Terminal | null, installed: Installed | null): Terminal {
  // WSL without a distribution opens the default one, the first `wsl -l` lists: it shows under its name
  if (chosen?.shell === "wsl" && chosen.distro === null && installed?.distros[0]) return { ...chosen, distro: installed.distros[0] };
  // a distribution's name in any case is the one installed, as Rust finds it (`has_shell`): it shows as `wsl -l` writes it
  const named = chosen?.shell === "wsl" && chosen.distro !== null ? sameDistro(chosen.distro, installed) : undefined;
  if (chosen && named) return { ...chosen, distro: named };
  if (chosen) return chosen;
  return { host: installed?.wt ? "wt" : "console", shell: installed?.pwsh ? "pwsh" : "powershell", distro: null };
}

/**
 * A sort entry's text: « Nom, croissant » … « Taille, décroissant »; the date is « Modifié », as its column.
 * @param by - The column.
 * @param desc - Descending.
 * @returns The text.
 */
export function sortText(by: string, desc: boolean): string {
  const column = { name: "Nom", ext: "Ext.", modified: "Modifié", size: "Taille" }[by] ?? by;
  return `${column}, ${desc ? "décroissant" : "croissant"}`;
}

/**
 * A setting's value in the settings, as `settings_apply` would send it.
 * @param key - The setting.
 * @param v - The values (or the defaults).
 * @returns The change that sets it to that value.
 */
export function changeOf(key: SettingKey, v: SettingsValues): SettingChange {
  switch (key) {
    case "theme":
      return { key, value: v.theme };
    case "accent":
      return { key, value: v.accent };
    case "startupTabs":
      return { key, value: v.startup.tabs };
    case "startupPanes":
      return { key, value: v.startup.panes };
    case "uiScale":
      return { key, value: v.display.uiScale };
    case "showHidden":
      return { key, value: v.showHidden };
    case "columns":
      return { key, value: v.display.columns };
    case "colorRules":
      return { key, value: v.display.colorRules };
    case "keys":
      // (never asked: Raccourcis clavier has its own « Tout rétablir », and a change of keys goes
      // through the keymap commands, never `settings_apply`)
      return { key, value: { kind: "resetAll", changes: 0 } };
    case "newTabView":
      return { key, value: v.panes.newTabView };
    case "newTabSort":
      return { key, value: v.panes.newTabSort };
    case "newTabPath":
      return { key, value: v.panes.newTabPath };
    case "newTabAt":
      return { key, value: v.panes.newTabAt };
    case "functionBar":
      return { key, value: v.functionBar };
    case "shortcutBar":
      return { key, value: v.shortcutBar };
    case "agents":
      return { key, value: v.agents };
    case "letters":
      return { key, value: v.letters };
    case "commandLine":
      return { key, value: v.commandLine.visible };
    case "terminal":
      return { key, value: v.commandLine.terminal };
    case "editor":
      return { key, value: v.editor };
    case "commandHistory":
      return { key, value: [] };
    case "speedLimit":
      return { key, value: v.copies.speedLimit };
    case "verify":
      return { key, value: v.copies.verify };
    case "deleteDefault":
      return { key, value: v.delete.default };
    case "confirmRecycle":
      return { key, value: v.delete.confirmRecycle };
    case "indexExcluded":
      return { key, value: v.indexExcluded };
    case "indexDrives":
      return { key, value: v.indexDrives };
    case "indexSkipped":
      return { key, value: v.indexSkipped };
    case "enterOpens":
      return { key, value: v.archives.enterOpens };
    case "archiveFormat":
      return { key, value: v.archives.format };
    case "archiveLevel":
      return { key, value: v.archives.level };
    case "deleteAfter":
      return { key, value: v.archives.deleteAfter };
    case "rememberPasswords":
      return { key, value: v.archives.rememberPasswords };
    case "viewerWrap":
      return { key, value: v.viewer.wrap };
    case "lineNumbers":
      return { key, value: v.viewer.lineNumbers };
    case "viewerEncoding":
      return { key, value: v.viewer.encoding };
    case "sidebarVisible":
      return { key, value: v.sidebar.visible };
    case "sidebarSide":
      return { key, value: v.sidebar.side };
    case "sidebarWidth":
      return { key, value: v.sidebar.width };
    case "sidebarDriveSpace":
      return { key, value: v.sidebar.driveSpace };
    case "sidebarRecents":
      return { key, value: v.sidebar.recents };
    case "indexDrive":
    case "searchHistory":
    case "favorite":
    case "sidebarSectionShown":
    case "sidebarSectionFolded":
    case "sidebarConnectionsFolded":
    case "sidebarFavoritesFolded":
    case "bastionsFolded":
    case "sidebarMove":
    case "sidebarFolder":
      throw new Error(`${key}: not a value of its own`);
  }
}

/**
 * A value as its control writes it, for the list of « Rétablir » (« Oui → Non »): a switch says Oui or Non.
 * @param change - The setting and its value.
 * @param ctx - Berth and the terminals.
 * @returns The text.
 */
export function controlText(change: SettingChange, ctx: FactContext): string {
  if (change.key === "reset") return SECTION_NAMES[change.value];
  if (typeof change.value === "boolean") return change.value ? "Oui" : "Non";
  const text = valueText(change, ctx);
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/**
 * A value as the bottom line says it: a switch says « affichés » or « masqués » (spec, « Compléments pour la PR 5 »).
 * @param change - The setting and its value.
 * @param ctx - Berth and the terminals.
 * @returns The text.
 */
export function valueText(change: SettingChange, ctx: FactContext): string {
  const choices = CHOICES[change.key as SettingKey];
  if (change.key === "theme" && change.value === "berth" && !ctx.berth) return "Comme Windows";
  if (choices && typeof change.value === "string") return choices[change.value] ?? change.value;
  switch (change.key) {
    case "accent":
      if (change.value === null) return ctx.followsBerth ? "celui de Berth" : ACCENT_TINTS.coral.name;
      return ACCENT_TINTS[change.value].name;
    case "newTabSort":
      return sortText(change.value.by, change.value.desc);
    case "terminal": {
      const t = effectiveTerminal(change.value, ctx.terminals);
      return `${HOSTS[t.host]}, ${shellName(t)}`;
    }
    case "uiScale":
      return scaleText(change.value);
    case "columns":
      // (the list of « Rétablir »: the columns shown, in their order; the bottom line has its own, see `changeText`)
      return change.value.map((c) => COLUMN_NAMES[c.id]).join(", ");
    case "colorRules": {
      // (the list of « Rétablir »: « 3 règles, activées »)
      const { enabled, rules } = change.value;
      const count = rules.length === 0 ? "aucune règle" : rules.length === 1 ? "1 règle" : `${rules.length} règles`;
      return `${count}, ${enabled ? "activées" : "désactivées"}`;
    }
    case "showHidden":
      return change.value ? "affichés" : "masqués";
    case "functionBar":
    case "shortcutBar":
    case "commandLine":
    case "sidebarVisible":
      return change.value ? "affichée" : "masquée";
    case "sidebarWidth":
      return `${change.value}\u00a0px`;
    case "sidebarRecents":
      return String(change.value);
    case "sidebarSectionShown":
    case "sidebarSectionFolded":
      return `${SIDEBAR_SECTIONS[change.value.id].name} ${change.value.on ? "affichée" : "masquée"}`;
    case "sidebarFolder":
      return `${SIDEBAR_FOLDERS.find((f) => f.id === change.value.id)?.name ?? change.value.id} ${change.value.on ? "affiché" : "masqué"}`;
    case "sidebarMove":
      return SIDEBAR_SECTIONS[change.value.id].name;
    case "speedLimit":
      return change.value === null ? "sans limite" : `limitée à ${change.value}\u00a0Mo/s`;
    case "verify":
    case "confirmRecycle":
    case "agents":
    case "deleteAfter":
    case "viewerWrap":
    case "lineNumbers":
      return change.value ? "oui" : "non";
    case "indexExcluded":
      return change.value.join(", ") || "—";
    case "editor":
      // the program by its file's name: « Éditeur : notepad++.exe. »
      return change.value === null ? "Celui de Windows pour ce type" : (change.value.split(/[\\/]/).pop() ?? change.value);
    default:
      return "";
  }
}

/** The settings whose default is shown as a value of their own: compared as the window shows them. */
const SHOWN_AS_DEFAULT: ReadonlySet<SettingKey> = new Set(["theme", "accent", "terminal"]);

/**
 * The settings of a section not at their default, with their value and their default, for the list of « Rétablir ».
 * @param section - The section.
 * @param values - The values.
 * @param defaults - The defaults.
 * @param ctx - Berth and the terminals.
 * @returns Each setting's label, « avant » and « après ».
 */
export function resetList(
  section: SettingsSection,
  values: SettingsValues,
  defaults: SettingsValues,
  ctx: FactContext,
  drives: readonly DriveRow[] = [],
): { key: SettingKey; label: string; before: string; after: string }[] {
  return SECTION_KEYS[section].flatMap((key): { key: SettingKey; label: string; before: string; after: string }[] => {
    if (key === "indexDrives") {
      // the drives indexed now, then those the index takes by default; a drive added and not plugged in counts too
      const now = drivesText([...drives.filter((d) => d.indexed).map((d) => d.letter), ...values.indexDrives]);
      const then = drivesText([...drives.filter((d) => d.byDefault).map((d) => d.letter), ...defaults.indexDrives]);
      return now === then ? [] : [{ key, label: LABELS[key], before: now, after: then }];
    }
    if (key === "sidebarSectionShown") {
      // the sections' order, boxes and folds: one line, as `notDefault.sidebar` counts them
      const now = knownSections(values.sidebar.sections);
      const then = knownSections(defaults.sidebar.sections);
      return JSON.stringify(now) === JSON.stringify(then) ? [] : [{ key, label: LABELS[key], before: sectionsText(now), after: sectionsText(then) }];
    }
    if (key === "sidebarFolder") {
      // each of Windows' folders by itself
      return SIDEBAR_FOLDERS.filter((f) => values.sidebar.folders[f.id] !== defaults.sidebar.folders[f.id]).map((f) => ({
        key,
        label: `Dossier ${f.name}`,
        before: values.sidebar.folders[f.id] ? "Oui" : "Non",
        after: defaults.sidebar.folders[f.id] ? "Oui" : "Non",
      }));
    }
    const now = changeOf(key, values);
    const then = changeOf(key, defaults);
    if (JSON.stringify(now.value) === JSON.stringify(then.value)) return [];
    // a value the window shows as its default is not changed: « Comme Berth » without Berth is « Comme Windows », no
    // accent is Corail unless Berth is followed, no terminal is the one Ctrl Alt T opens (the same as Rust's `not_default`)
    if (SHOWN_AS_DEFAULT.has(key) && controlText(now, ctx) === controlText(then, ctx)) return [];
    // (the value after is told as it will be: an accent left to Berth when the section puts the theme back to Berth)
    const after = SECTION_KEYS[section].includes("theme") ? { ...ctx, followsBerth: ctx.berth && defaults.theme === "berth" } : ctx;
    return [{ key, label: LABELS[key], before: controlText(now, ctx), after: controlText(then, after) }];
  });
}

/**
 * Drives by their letters, each once and in order: « C:, D: ».
 * @param letters - The drives' letters.
 * @returns The text, « — » for none.
 */
function drivesText(letters: readonly string[]): string {
  return (
    [...new Set(letters.map((l) => l.toUpperCase()))]
      .sort()
      .map((l) => `${l}:`)
      .join(", ") || "—"
  );
}

/**
 * How many settings « Rétablir cette rubrique » puts back, as its dialog lists them: the drives make one line.
 * @param section - The section.
 * @param notDefault - How many settings of it are not at their default.
 * @param listed - The dialog's lines.
 * @returns The count.
 */
export function resetCountOf(section: SettingsSection, notDefault: number, listed: number): number {
  return section === "search" ? listed : notDefault;
}
