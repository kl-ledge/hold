// The states of the lot 1 mockup (docs/mockups/lot-1/Window.dc.html, its `pane()` and
// `renderVals()`), as snapshots and rows the views render: the same folders, rows, tabs, drives
// and texts, so that a render of the views and a render of the mockup can be laid side by side.
// The snapshot's shape is pinned by crates/hold-core/tests/fixtures/snapshot.json.
const path = require("path");
const fs = require("fs");
/** Rust's snapshot fixture: the lot 6 fields come from it. */
const FIXTURE = JSON.parse(fs.readFileSync(path.join(__dirname, "../../crates/hold-core/tests/fixtures/snapshot.json"), "utf8"));

const root = path.resolve(__dirname, "../..");
const fixture = JSON.parse(fs.readFileSync(path.join(root, "crates/hold-core/tests/fixtures/snapshot.json"), "utf8"));

const NBSP = "\u00a0";
/** Sizes as Rust writes them: a no-break space before the unit. */
const sz = (text) => text.replace(/ (o|Ko|Mo|Go|To)$/, `${NBSP}$1`);
const HIDDEN = 1;
const up = ["..", "", "<HAUT>", "", "up", null, 0, null, null];
const D = (name, date, hidden) => [name, "", "<DOSSIER>", date, "dir", null, hidden ? HIDDEN : 0, null, null];
/** An S3 prefix: a folder with the flag ROW_PREFIX (16). */
const prefix = (row) => row.map((v, k) => (k === 6 ? v | 16 : v));
const F = (name, ext, size, date, hidden) => [name, ext, sz(size), date, "file", null, hidden ? HIDDEN : 0, null, null];

// the drives of the mockup's popup (`drivesData()`): root, name, free, total, use, icon
const drives = [
  ["C:\\", "Système (C:)", "188,0 Go", "1,0 To", 0.81, "disk"],
  ["D:\\", "Données (D:)", "612,0 Go", "1,8 To", 0.66, "disk"],
  ["E:\\", "Sauvegarde (E:)", "1,1 To", "2,0 To", 0.45, "disk"],
  ["F:\\", "Lecteur USB (F:)", "12,4 Go", "15,9 Go", 0.22, "usb"],
  ["W:\\", "work (\\\\srvfichier1) (W:)", "162,3 Go", "400,0 Go", 0.59, "net"],
  ["X:\\", "work (\\\\srvfichier2) (X:)", "198,6 Go", "375,0 Go", 0.47, "net"],
  ["Z:\\", "partage (\\\\nas) (Z:)", "2,4 To", "4,0 To", 0.4, "net"],
];

/** The path line's segments of `p`, root first, as `path::breadcrumb` gives them. */
function crumbs(p) {
  const names = p.replace(/\\$/, "").split("\\");
  return names.map((name, n) => ({ name, path: n === 0 ? `${name}\\` : names.slice(0, n + 1).join("\\") }));
}

/** Hold's own update for the mockup's `update` prop (aucune, prete, installation). */
const UPDATES = {
  aucune: { state: "upToDate" },
  prete: { state: "ready", version: "0.2.0" },
  installation: { state: "installing", version: "0.2.0" },
};

/**
 * The snapshot and rows of a mockup state.
 * @param state - normal, lecture, vide, alerte, ctrll, verrou, icones.
 * @param hidden - Hidden files shown (Ctrl H).
 * @param update - The mockup's `update`: aucune, prete, installation.
 * @param more - Lot 2: `split` (the mockup's right pane, E:\Sauvegarde\2026-12), `active` (the
 *   active pane), `marked` (names marked in the left pane, with the summary Rust gives them).
 * @returns `{ snapshot, rows, rowCount }`: `rows(tab, i)` gives row `i` of a tab.
 */
function scenario(state, hidden = false, update = "aucune", more = {}) {
  let p = "D:\\Projets\\berth";
  let drive = "D:";
  let free = `612,0 Go libres sur 1,8${NBSP}To`;
  let tabs = ["berth", "Téléchargements", "Documents"];
  let cursor = 5;
  let summary;
  let list;
  let rowCount;
  let view = "details";
  if (state === "lecture") {
    p = "D:\\Bench\\100k";
    tabs = ["100k", "Téléchargements", "Documents"];
    cursor = 0;
    rowCount = 41_201;
    list = (i) => (i === 0 ? up : F(`fichier-${String(i).padStart(5, "0")}`, "dat", "0 o", "21/12/2026 10:12"));
    summary = `Lecture… 41${NBSP}200 éléments`;
  } else if (state === "vide") {
    p = "D:\\Projets\\vide";
    tabs = ["vide", "Téléchargements", "Documents"];
    cursor = 0;
    list = [up];
    summary = "0 dossier · 0 fichier";
  } else if (state === "alerte") {
    p = "D:\\";
    tabs = ["D:", "Téléchargements", "Documents"];
    cursor = 4;
    list = [
      ["D:\\", "", "<LECTEUR>", "", "root", null, 0, null, null],
      D("Bench", "21/12/2026 10:12"),
      D("Jeux", "02/11/2026 19:40"),
      D("Musique", "14/09/2026 08:05"),
      D("Projets", "20/12/2026 15:33"),
      D("System Volume Information", "01/12/2026 07:58", true),
      D("Vidéos", "30/11/2026 21:17"),
    ].filter((r) => !(r[6] & HIDDEN) || hidden);
    summary = "5 dossiers · 0 fichier";
  } else {
    list = [
      up,
      D(".git", "21/12/2026 09:11", true),
      D(".github", "20/12/2026 15:33"),
      D("apps", "20/12/2026 15:33"),
      D("crates", "20/12/2026 15:33"),
      D("docs", "19/12/2026 22:10"),
      D("packages", "18/12/2026 09:41"),
      D("tools", "17/12/2026 18:02"),
      F(".env.local", "", "312 o", "20/12/2026 11:04", true),
      F("AGENTS", "md", "24,0 Ko", "20/12/2026 15:33"),
      F("Cargo", "lock", "123,0 Ko", "20/12/2026 15:33"),
      F("Cargo", "toml", "260 o", "14/12/2026 11:20"),
      F("CHANGELOG", "md", "10,9 Ko", "20/12/2026 15:33"),
      F("package", "json", "818 o", "20/12/2026 15:33"),
      F("pnpm-lock", "yaml", "148,3 Ko", "20/12/2026 15:33"),
      F("README", "md", "9,9 Ko", "18/12/2026 20:47"),
    ].filter((r) => !(r[6] & HIDDEN) || hidden);
    summary = hidden ? `7 dossiers · 8 fichiers, 317,5${NBSP}Ko` : `6 dossiers · 7 fichiers, 317,2${NBSP}Ko`;
    cursor = hidden ? 6 : 5;
  }
  if (state === "icones") {
    view = "icons";
    p = "C:\\Utilisateurs\\moi\\Images\\2026-12 Noël";
    drive = "C:";
    free = `188,0 Go libres sur 1,0${NBSP}To`;
    tabs = ["2026-12 Noël", "Téléchargements", "Documents"];
    summary = `3 dossiers · 7 fichiers, 236,2${NBSP}Mo`;
    list = [
      up,
      D("Marché de Noël", ""),
      D("Réveillon", ""),
      F("IMG_4102", "jpg", "4,1 Mo", ""),
      F("IMG_4103", "jpg", "3,9 Mo", ""),
      F("IMG_4107", "heic", "2,2 Mo", ""),
      F("VID_0098", "mp4", "224,0 Mo", ""),
      F("panorama", "png", "1,8 Mo", ""),
      F("carte-voeux", "pdf", "180,0 Ko", ""),
      F("liste-cadeaux", "txt", "1,2 Ko", ""),
    ];
  }
  const marked = new Set(more.marked ?? []);
  const plain = typeof list === "function" ? list : (i) => list[i];
  const markOf = (row) => (marked.has(row[1] ? `${row[0]}.${row[1]}` : row[0]) ? [...row.slice(0, 6), row[6] | MARKED, ...row.slice(7)] : row);
  rowCount ??= list.length;
  if (marked.size > 0) summary = MARKED_SUMMARY;
  const atRoot = p.endsWith("\\");
  const generation = 7;
  const tab = {
    ...fixture.panes[0].tab,
    id: 1,
    path: p,
    drive,
    crumbs: crumbs(p),
    free,
    sort: { key: "name", dir: "asc" },
    view,
    editing: state === "ctrll",
    canBack: true,
    canForward: false,
    canParent: !atRoot,
    parentRow: !atRoot,
    rowCount,
    cursor,
    generation,
    listing: state === "lecture" ? "reading" : "ready",
    received: state === "lecture" ? 41_200 : rowCount,
    empty: state === "vide",
    summary,
    filter: null,
    alert: state === "alerte" ? { before: "Accès refusé : ", subject: "D:\\System Volume Information", after: "" } : null,
    retry: null,
  };
  if (more.split) tab.free = free.split(" sur ")[0];
  Object.assign(tab, { marked: marked.size, cursorName: null, favorite: p === "D:\\Projets\\berth", history: HISTORY });
  const right = more.split ? rightPane(view) : null;
  const left = { tabs: tabs.map((title, n) => ({ id: n + 1, title, locked: state === "verrou" && n === 0, kind: null })), activeTab: 0, tab };
  const rows = (id, i) => (id === RIGHT_TAB ? right.rows(i) : withKey(markOf(plain(i)), view));
  const active = more.active ?? 0;
  const folders = [p, ...(right ? [right.pane.tab.path] : [])];
  const snapshot = {
    panes: right ? [left, right.pane] : [left],
    split: !!more.split,
    activePane: active,
    prompt: `${folders[active]}>`,
    letters: "quickFilter",
    functionBar: true,
    functionKeys: fixture.functionKeys,
    // the toolbar: drawn in its own states (`raccourcis…`), as its mockup; hidden in the others, as theirs
    shortcuts: { shown: false, names: false, rev: 1, items: [], window: null },
    favorites: favorites(folders),
    connections: { list: [], groups: [], sessions: [], trial: null, bastions: [], bastionsFolded: false, bastionTrial: null },
    compareFiles: null,
    offeredKinds: [],
    connectionsSettings: false,
    drives: drives.map(([r, name, f, total, used, kind]) => ({
      root: r,
      name,
      free: `${sz(f)} libres sur ${sz(total)}`,
      kind,
      used,
      current: r.startsWith(drive),
    })),
    showHidden: hidden,
    // lot 6 PR 8: no colour rule
    fileColors: [],
    // nothing just copied as text
    copied: null,
    // the sidebar's PR 2: its settings as Rust publishes them by default
    sidebar: fixture.sidebar,
    keymap: fixture.keymap,
    update: UPDATES[update],
    // « Quoi de neuf » closed, no notes to show again
    whatsNew: { open: null, latest: null },
    // lot 3: no operation, no window (the lot 3 states put theirs with `ops3`)
    // (lot 8: no copy cut short; Rust's fixture has them once PR 12 lands)
    ops: { cut: [], cutNote: null, ...fixture.ops },
    dialog: null,
    // lot 4: the quick view and the viewer closed
    preview: null,
    viewer: null,
    // lot 5: « Rechercher partout » closed (the lot 5 states put theirs with `ops5`)
    search: null,
    agents: null,
    indexTip: "Index à jour · 3 lecteurs",
    // lot 5 PR 3: Alt F7's window closed (the lot 5 states put theirs with `ops5`)
    advanced: null,
    // lot 8: Ctrl M's window closed
    multiRename: null,
    palette: null,
    link: null,
    // lot 8: « Comparer les dossiers » closed
    compare: null,
    // lot 8: « Utilisation du disque » closed
    diskUsage: null,
    // lot 8: « Chercher les doublons » not started (the « doublons » states put theirs)
    duplicates: null,
    // lot 6: the settings as Rust's fixture has them, and Hold's coral (the theme is the URL's)
    // (saved: the fixture pins a disk full in `notSaved`, the « non-enregistre » states put theirs with `ops6`)
    settings: { ...structuredClone(FIXTURE.settings), notSaved: null },
    theme: { theme: "auto", accent: { kind: "hold", name: "coral" }, uiScale: 100 },
  };
  return { snapshot, rows, rowCount, generation };
}

/** Flag of a row: marked (`ROW_MARKED`). */
const MARKED = 4;
/** The left pane's summary with CHANGELOG.md and README.md marked, as `messages::summary` writes it. */
const MARKED_SUMMARY = `2 marqués sur 13, 20,8${NBSP}Ko · 6 dossiers · 7 fichiers, 317,2${NBSP}Ko`;
/** The right pane's tab. */
const RIGHT_TAB = 101;

/** The tab's history (Alt ↓), the most recent first, the open folder checked. */
const HISTORY = [
  { name: "berth", path: "D:\\Projets\\berth", step: 0 },
  { name: "Projets", path: "D:\\Projets", step: -1 },
  { name: "D:", path: "D:\\", step: -2 },
  { name: "Téléchargements", path: "C:\\Utilisateurs\\moi\\Téléchargements", step: -3 },
  { name: "2026-12", path: "E:\\Sauvegarde\\2026-12", step: -4 },
];

/**
 * The mockup's right pane (`pane(1)` of Window.dc.html).
 * @param view - details or icons.
 * @returns `{ pane, rows }`.
 */
function rightPane(view) {
  const p = "E:\\Sauvegarde\\2026-12";
  const list = [
    up,
    D("berth", "20/12/2026 18:00"),
    D("ledge", "20/12/2026 18:02"),
    D("photos", "20/12/2026 18:05"),
    F("base-clients", "sql", "48,2 Mo", "20/12/2026 18:10"),
    F("journal", "log", "1,4 Mo", "21/12/2026 07:30"),
    F("sauvegarde", "ini", "2,1 Ko", "01/12/2026 09:00"),
  ];
  const tab = {
    ...fixture.panes[0].tab,
    id: RIGHT_TAB,
    path: p,
    drive: "E:",
    crumbs: crumbs(p),
    free: "1,1 To libres",
    sort: { key: "name", dir: "asc" },
    view,
    editing: false,
    canBack: true,
    canForward: false,
    canParent: true,
    parentRow: true,
    rowCount: list.length,
    cursor: 2,
    cursorName: "ledge",
    generation: 7,
    listing: "ready",
    received: list.length,
    empty: false,
    marked: 0,
    summary: `3 dossiers · 3 fichiers, 49,6${NBSP}Mo`,
    // « Sauvegarde du mois » of the favourites
    favorite: true,
    alert: null,
    retry: null,
    history: [{ name: "2026-12", path: p, step: 0 }],
  };
  return {
    pane: {
      tabs: [
        { id: RIGHT_TAB, title: "2026-12", locked: false, kind: null },
        { id: RIGHT_TAB + 1, title: "Sauvegarde", locked: false, kind: null },
      ],
      activeTab: 0,
      tab,
    },
    rows: (i) => withKey(list[i], "details"),
  };
}

/**
 * The mockup's favourites (`favsData()`), as `favorites::view` gives them: the underlined
 * letter (a and r reserved), the drive, the tip, the panes whose folder it is.
 * @param folders - The panes' folders, left to right.
 * @returns The menu's rows.
 */
function favorites(folders) {
  const accel = (names, taken) =>
    names.map((name) => {
      const ch = name.charAt(0).toLowerCase();
      if (!/[a-z]/.test(ch) || taken.includes(ch)) return null;
      taken.push(ch);
      return 0;
    });
  const fav = (name, path, a) => ({
    name,
    accel: a,
    path,
    drive: path.slice(0, 2),
    tip: path,
    panes: folders.flatMap((f, n) => (f === path ? [n] : [])),
    items: null,
    unfolded: false,
  });
  const group = (name, items, a) => {
    const acc = accel(
      items.map(([n]) => n),
      [],
    );
    return {
      name,
      accel: a,
      path: null,
      drive: null,
      tip: `${name} : ${items.length} favoris`,
      panes: [],
      items: items.map(([n, p], k) => fav(n, p, acc[k])),
      unfolded: false,
    };
  };
  const top = [
    [
      "Projets",
      [
        ["berth", "D:\\Projets\\berth"],
        ["hold", "D:\\Projets\\hold"],
        ["ledge", "D:\\Projets\\ledge"],
      ],
    ],
    [
      "Travail",
      [
        ["Partage équipe", "W:\\equipe"],
        ["Recette", "X:\\recette"],
      ],
    ],
    ["Téléchargements", "C:\\Utilisateurs\\moi\\Téléchargements"],
    ["Documents", "C:\\Utilisateurs\\moi\\Documents"],
    ["Images", "C:\\Utilisateurs\\moi\\Images"],
    ["Sauvegarde du mois", "E:\\Sauvegarde\\2026-12"],
  ];
  const acc = accel(
    top.map(([n]) => n),
    ["a", "r"],
  );
  return top.map(([name, x], n) => (Array.isArray(x) ? group(name, x, acc[n]) : fav(name, x, acc[n])));
}

/**
 * The thumbnails of the mockup's Icons state (its `tiles`), by the key their rows carry: the
 * picture fixtures.cjs paints for them in place of the shell's.
 */
const THUMBS = {
  IMG_4102: { tint: "#7d6a58", width: 96, height: 64 },
  IMG_4103: { tint: "#58697d", width: 96, height: 64 },
  IMG_4107: { tint: "#5f7a63", width: 54, height: 80 },
  VID_0098: { tint: "#6a5a78", width: 96, height: 54, video: true },
  panorama: { tint: "#7a6250", width: 96, height: 32 },
};

/** A fake hash for a thumbnail's key: the name's place in THUMBS. */
const thumbKey = (name) => `m:${(Object.keys(THUMBS).indexOf(name) + 1).toString(16).padStart(16, "0")}:96x80`;

/**
 * A row with the key Rust gives its picture (crates/hold-core/src/icons.rs): a type's icon,
 * or a thumbnail in Icons for the mockup's pictures.
 * @param row - A row of the mockup, key-less.
 * @param view - details or icons.
 * @returns The row with its key.
 */
function withKey(row, view) {
  // (Icons: a 72 px icon, a thumbnail fitted in the tile's 96 × 80 art box)
  const size = view === "icons" ? 72 : 16;
  // (a root's row has no key: the view draws a drive)
  if (row[4] === "root") return row;
  // (`..` has a plain folder's icon, as a folder)
  const key =
    row[4] === "up" || row[4] === "dir"
      ? `t:.folder:${size}`
      : view === "icons" && row[0] in THUMBS
        ? thumbKey(row[0])
        : `t:${row[1].toLowerCase()}:${size}`;
  return [...row.slice(0, 5), key, ...row.slice(6)];
}

/** The thumbnail of a key, if it is one of THUMBS'. */
const thumbOf = (key) => Object.keys(THUMBS).find((name) => thumbKey(name) === key);

/** Every state the mockup draws, with the dc-import attributes of its artboard. */
const STATES = [
  { name: "normal", state: "normal" },
  { name: "cachés", state: "normal", hidden: true },
  { name: "lecture", state: "lecture" },
  { name: "vide", state: "vide" },
  { name: "alerte", state: "alerte" },
  { name: "ctrll", state: "ctrll" },
  { name: "verrou", state: "verrou" },
  { name: "icones", state: "icones" },
  // the drives popup, open from the drive's chip (V2Lecteurs.dc.html)
  { name: "lecteurs", state: "normal", popup: "lecteurs" },
  // Hold's own update in the title bar (MiseAJour.dc.html)
  { name: "majprete", state: "normal", update: "prete" },
  { name: "majinstallation", state: "normal", update: "installation" },
  // lot 2: two panes (lot-1/Split.dc.html), the right pane's drives (V2SplitLecteurs.dc.html),
  // the favourites with the Projets submenu open on « hold » (V2Favoris.dc.html, V2FavorisClair.dc.html)
  { name: "volets", state: "normal", split: true },
  { name: "lecteursdroit", state: "normal", split: true, popup: "lecteurs", popupPane: "droit" },
  { name: "favoris", state: "normal", popup: "favoris" },
  // lot 8, PR 15: three files dragged over a folder row (the picture, the coral edge), and let go with the right
  // button (the menu, « Copier ici » in bold); window.cjs `act` drives Tauri's drop events
  { name: "glisser", state: "normal" },
  { name: "glisser-bouton-droit", state: "normal" },
  // lot 2, against the canvas mockups (1440 × 900, dark only, Berth's colours): marked rows,
  // two panes, the command line and the function key bar (canvas/Main.dc.html)
  {
    name: "marques",
    state: "normal",
    split: true,
    marked: ["CHANGELOG.md", "README.md"],
    mockup: { file: "canvas/Main.dc.html", setup: "c => { c.state.split = true; }" },
  },
  // the command line with text (canvas/Prototype.dc.html)
  { name: "commande", state: "normal", mockup: { file: "canvas/Prototype.dc.html", setup: "c => { c.s.cmd = 'notepad AGENTS.md'; }" } },
  // the mask dialog: the prototype's 460 px dialog, with the texts of the spec
  {
    name: "masque",
    state: "normal",
    mockup: {
      file: "canvas/Prototype.dc.html",
      setup: "c => { c.s.modal = { kind: 'mask', title: 'Marquer', text: 'Fichiers dont le nom correspond à :', value: '*.*', ok: 'Marquer' }; }",
    },
  },
  // the quick jump's badge after « c » (canvas/Prototype.dc.html)
  { name: "saut", state: "normal", mockup: { file: "canvas/Prototype.dc.html", setup: "c => { c.s.qs = 'c'; }" } },
  // the folder history (Alt ↓): no mockup (spec, decision 9), drawn as the favourites menu
  { name: "historique", state: "normal", popup: "favoris" },
];

// ---- Lot 3: the operation windows, the copies window and its indicator, the rename field ----
// Texts of the spec (docs/specs/2026-12-21-hold-lot-3-design.md), as `dialog_view` and
// `ops_view` in crates/hold-core/src/state/ops.rs give them.

/** A card of the copies window. */
const card = (id, title, state, percent, status, detail, errors = []) => ({
  id,
  title,
  state,
  percent,
  status,
  detail,
  errors,
  close: state === "errors",
  end: null,
  actions: [],
});
const RUNNING = card(1, "1\u00a0248 fichiers → E:\\Sauvegarde", "running", 62, "62 %", "184 Mo/s · encore 0:41");
const WAITING = [
  card(2, "Déplacer 3 éléments → D:\\Archives", "waiting", 0, "en attente", "après la copie en cours"),
  card(3, "3 dossiers → Z:\\Partage famille", "waiting", 0, "en attente", "réseau, une copie à la fois"),
];
/** The ops of the snapshot with the copies window `window`. */
const OPS = (window, more = {}) => ({
  cut: [],
  cutNote: null,
  ...fixture.ops,
  window,
  header: "Copies · 1 sur 3",
  cards: [RUNNING],
  waiting: WAITING,
  waitingButton: "File d'attente (2)",
  indicator: null,
  ...more,
});
/** An operation window of the snapshot. */
const DIALOG = (kind, title, text, button, more = {}) => ({
  kind,
  title,
  text,
  field: null,
  secret: false,
  account: null,
  busy: null,
  onConflict: null,
  formats: [],
  format: null,
  refusal: null,
  button,
  cancel: "Annuler",
  danger: false,
  note: null,
  names: [],
  flat: null,
  id: 1,
  shown: 1,
  ...more,
});

/** vps-prod connecting in the right pane at `step`, its session asking `question` (fields left out: their empty value). */
function asking(s, step, question) {
  LOT3.distantconnexion(s);
  s.panes[1].tab.connecting.step = step;
  s.connections.sessions[0].question = {
    attempt: 1,
    warn: false,
    keys: [],
    note: null,
    field: false,
    refusal: null,
    remember: null,
    busy: null,
    cancelDefault: false,
    danger: false,
    ...question,
  };
}

/** What each lot 3 state puts in the snapshot (`ops3` of its entry in STATES). */
const LOT3 = {
  // remote sources, PR 4: the four connections of the mockup (Distant.dc.html, conns()), vps-prod connected
  connexions: (s) => {
    const conn = (id, name, kind, address) => ({
      id,
      name,
      kind,
      group: null,
      address,
      letter: null,
      inDrives: false,
      ftps: kind === "ftp",
      via: null,
    });
    s.offeredKinds = ["smb", "sftp", "ftp", "s3"];
    s.connections = {
      list: [
        conn("c1", "vps-prod", "sftp", "deploy@vps-prod.exemple.fr"),
        conn("c2", "aws-perso", "s3", "photos-famille · eu-west-3"),
        conn("c3", "ovh-perso", "ftp", "moiperso@ftp.cluster021.web.exemple.fr"),
        conn("c4", "photos (nas)", "smb", "\\\\nas\\photos · NAS\\jdupont"),
      ],
      groups: [],
      sessions: [
        {
          id: "c1",
          name: "vps-prod",
          state: { kind: "open" },
          title: null,
          target: null,
          line: null,
          note: null,
          button: null,
          question: null,
          keep: null,
          oldSettings: false,
        },
      ],
      trial: null,
      bastions: [],
      bastionsFolded: false,
      bastionTrial: null,
    };
  },
  // fourteen connections in groups (fenetre-lecteurs/index.html, MANY; validated 2026-12-26)
  connexionsbeaucoup: (s) => {
    LOT3.connexions(s);
    const conn = (id, name, kind, address, group = null) => ({
      id,
      name,
      kind,
      group,
      address,
      letter: null,
      inDrives: false,
      ftps: kind === "ftp",
      via: null,
    });
    const clients = "Clients, sauvegardes de fin de mois des serveurs de fichiers";
    s.connections.list = [
      conn("c1", "vps-prod", "sftp", "deploy@vps-prod.exemple.fr"),
      conn("c4", "photos (nas)", "smb", "\\\\nas\\photos · NAS\\jdupont"),
      conn("c5", "srv-build", "sftp", "ci@srv-build01.exemple.lan", "TRAVAIL"),
      conn("c6", "srv-recette", "sftp", "ci@srv-rec01.exemple.lan", "TRAVAIL"),
      conn("c7", "livrables", "s3", "exemple-livrables · eu-central-1", "TRAVAIL"),
      conn("c8", "archives clients", "s3", "exemple-archives · eu-central-1", "TRAVAIL"),
      conn("c9", "srv", "smb", "\\\\srv.exemple.lan", "TRAVAIL"),
      conn("c2", "aws-perso", "s3", "photos-famille · eu-west-3", "PERSO"),
      conn("c3", "ovh-perso", "ftp", "moiperso@ftp.cluster021.web.exemple.fr", "PERSO"),
      conn("c10", "raspberry", "sftp", "pi@192.0.2.20", "PERSO"),
      conn("c11", "vps-prod2", "sftp", "deploy@vps-prod2.exemple.fr", "PERSO"),
      conn("c12", "vps-preprod", "sftp", "deploy@vps-preprod.exemple.fr", "PERSO"),
      conn("c13", "sauvegarde-mensuelle-serveur-de-fichiers-bruxelles", "ftp", "backup@ftp.client-bruxelles.example.be", clients),
      conn("c14", "s3-clients", "s3", "sauvegardes-clients · s3.stockage.exemple.fr", clients),
    ];
    s.connections.groups = ["TRAVAIL", "PERSO", clients];
  },
  // the right pane on vps-prod (Distant.dc.html, scene « sftp »; lost: « perdue »): chip, segments, side,
  // summary and tab; the rows stay the fixture's
  distant: (s, lost = false) => {
    LOT3.connexions(s);
    const pane = s.panes[1];
    const base = "<sftp c1>";
    pane.tabs[0] = { ...pane.tabs[0], title: "site", kind: "sftp" };
    pane.tab = {
      ...pane.tab,
      path: `${base}/var/www/site`,
      drive: "vps-prod",
      crumbs: [
        { name: "vps-prod", path: `${base}/` },
        { name: "var", path: `${base}/var` },
        { name: "www", path: `${base}/var/www` },
        { name: "site", path: `${base}/var/www/site` },
      ],
      free: lost ? "sftp · hors ligne" : "sftp",
      summary: `${pane.tab.summary} · ${lost ? "hors ligne" : "sur vps-prod"}`,
    };
    if (lost)
      Object.assign(s.connections.sessions[0], {
        state: { kind: "lost", tries: 1 },
        line: "La connexion à vps-prod est perdue. Nouvel essai dans 5 s.",
        button: "Reconnecter",
      });
    s.prompt = "sftp://vps-prod/var/www/site>";
  },
  distantperdu: (s) => LOT3.distant(s, true),
  // « Remplacer sur ovh-perso » (remplacer-sans-condition, ftp-2 and ftp-3): over the remote pane, the question of the copy
  remplacerun: (s) => {
    LOT3.distant(s);
    s.ops.question = {
      kind: "replaceConfirm",
      op: 3,
      title: "Remplacer sur ovh-perso",
      text: "Sur ovh-perso, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé.",
      files: ["index.php · 18,6 Ko · du 22/12/2026 à 18:40"],
      more: null,
      replace: "Remplacer",
      keepBoth: true,
      ask: null,
    };
  },
  remplacerplusieurs: (s) => {
    LOT3.remplacerun(s);
    s.ops.question = {
      ...s.ops.question,
      op: 4,
      title: "Remplacer 3 fichiers sur ovh-perso",
      files: ["index.php", "robots.txt", "sitemap.xml"],
      replace: "Remplacer les 3",
    };
  },
  // the right pane on aws-perso (Distant.dc.html, scene « s3 »): a bucket's prefixes as folders without a date, the
  // region at the side, the alert of a folder renamed; `many`: 41 000 objects being read (Beaucoup.dc.html, scene
  // « beaucoup »); `alert`: another alert line (the S3 component that does not answer: design-ux, e293890b). Returns
  // its rows (`pages`)
  distants3: (s, { many = false, alert } = {}) => {
    LOT3.connexions(s);
    s.connections.sessions[0] = { ...s.connections.sessions[0], id: "c2", name: "aws-perso" };
    const pane = s.panes[1];
    const base = "<s3 c2>";
    const dirs = many ? ["cameras", "jardin"] : ["photos-famille", "2026", "12"];
    const rows = many
      ? [
          up,
          ...Array.from({ length: 17 }, (_, k) => {
            const n = k + 1;
            const day = n < 10 ? "1" : "2";
            const hour = String(6 + n).padStart(2, "0");
            return F(
              `cam-01_2026-12-2${day}T${hour}-00-00`,
              "jpg",
              `${(2.1 + n / 10).toFixed(1).replace(".", ",")} Mo`,
              `2${day}/12/2026 ${hour}:00`,
            );
          }),
        ]
      : [
          up,
          // (prefixes: the flag ROW_PREFIX, 16, a dashed folder)
          prefix(D("Marché de Noël", "")),
          prefix(D("Réveillon", "")),
          F("IMG_4102", "jpg", "4,1 Mo", "21/12/2026 20:14"),
          F("IMG_4103", "jpg", "3,8 Mo", "21/12/2026 20:14"),
          F("IMG_4107", "heic", "2,6 Mo", "21/12/2026 20:15"),
          F("VID_0098", "mp4", "18,9 Mo", "21/12/2026 20:16"),
          F("carte-voeux", "pdf", "1,4 Mo", "22/12/2026 08:03"),
          F("liste-cadeaux", "txt", "612 o", "22/12/2026 08:03"),
        ];
    pane.tabs[0] = { ...pane.tabs[0], title: dirs[dirs.length - 1], kind: "s3" };
    const at = (k) => `${base}/${dirs.slice(0, k).join("/")}`;
    pane.tab = {
      ...pane.tab,
      path: at(dirs.length),
      drive: "aws-perso",
      crumbs: [{ name: "aws-perso", path: `${base}/` }, ...dirs.map((name, k) => ({ name, path: at(k + 1) }))],
      free: "s3 · eu-west-3",
      rowCount: many ? 41_001 : rows.length,
      received: many ? 1024 : rows.length,
      listing: many ? "reading" : "ready",
      cursor: many ? 0 : 1,
      cursorName: many ? ".." : "Marché de Noël",
      summary: many ? `Lecture… 41${NBSP}000 éléments · bucket s3` : `2 dossiers · 7 fichiers, 30,8${NBSP}Mo · bucket s3`,
      favorite: false,
      alert:
        alert === undefined
          ? many
            ? null
            : { before: "Un dossier S3 ne se renomme pas : copiez-le sous le nouveau nom, puis supprimez l'ancien.", subject: "", after: "" }
          : alert,
      history: [{ name: dirs[dirs.length - 1], path: at(dirs.length), step: 0 }],
    };
    s.prompt = `s3://aws-perso/${dirs.join("/")}>`;
    const list = many ? (i) => (i === 0 ? up : rows[((i - 1) % 17) + 1]) : (i) => rows[i];
    return { pages: { [pane.tab.id]: { rows: Array.from({ length: Math.min(pane.tab.rowCount, 1024) }, (_, i) => withKey(list(i), "details")) } } };
  },
  distantbeaucoup: (s) => LOT3.distants3(s, { many: true }),
  distants3muet: (s) =>
    LOT3.distants3(s, { alert: { before: "Le composant S3 de Hold ne répond pas : réinstallez Hold pour le réparer.", subject: "", after: "" } }),
  // « Connexion à vps-prod… » in the right pane (Distant.dc.html, scene « connexion »)
  distantconnexion: (s) => {
    LOT3.distant(s);
    const tab = s.panes[1].tab;
    tab.connecting = {
      title: "Connexion à vps-prod…",
      target: "deploy@vps-prod.exemple.fr:22",
      step: "Authentification par la clé id_ed25519",
      connection: "c1",
    };
    tab.summary = "Connexion…";
    Object.assign(s.connections.sessions[0], { state: { kind: "connecting", step: null }, title: "Connexion à vps-prod…" });
  },
  // remote sources, PR 9: what a session asks (Distant.dc.html, scenes « mot-de-passe », « hote-inconnu », « empreinte »),
  // the right pane connecting under its window
  motdepasse: (s) =>
    asking(s, "Mot de passe demandé", {
      kind: "secret",
      title: "Se connecter à vps-prod",
      text: { before: "La clé id_ed25519 n'a pas suffi. Mot de passe de ", subject: "deploy@vps-prod.exemple.fr", after: " :" },
      field: true,
      refusal: "Mot de passe refusé par vps-prod.",
      remember: { label: "Retenir le mot de passe dans le Gestionnaire d'identification de Windows", checked: false },
      confirm: "Se connecter",
      cancel: "Annuler",
    }),
  hoteinconnu: (s) =>
    asking(s, "Vérification de l'hôte", {
      kind: "hostNew",
      title: "Première connexion à vps-prod",
      text: {
        before: "Hold ne connaît pas encore ce serveur. Vérifiez que son empreinte est bien celle que donne son administrateur :",
        subject: "",
        after: "",
      },
      keys: [
        { label: "Hôte", value: "vps-prod.exemple.fr:22 (203.0.113.10)", coral: false },
        { label: "Clé", value: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o", coral: false },
      ],
      note: { before: "Faire confiance l'ajoute à ", subject: "C:\\Users\\moi\\.ssh\\known_hosts", after: ", comme le fait ssh." },
      confirm: "Faire confiance et se connecter",
      cancel: "Annuler",
    }),
  empreinte: (s) =>
    asking(s, "Vérification de l'hôte", {
      kind: "keyChanged",
      title: "L'empreinte de vps-prod a changé",
      warn: true,
      text: {
        before:
          "Le serveur ne présente plus la clé que vous aviez acceptée. C'est normal s'il a été réinstallé ; sinon quelqu'un se fait peut-être passer pour lui. Hold ne s'est pas connecté.",
        subject: "",
        after: "",
      },
      keys: [
        { label: "Connue", value: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o", coral: false },
        { label: "Reçue", value: "ED25519 SHA256:Qz81vHn0Lr4YpT2aKc9Xe6Wm3Bf7Ds5Ug1Jo8Ni4Ek", coral: true },
      ],
      note: { before: "Remplacez l'empreinte seulement si l'administrateur du serveur vous a confirmé ce changement.", subject: "", after: "" },
      confirm: "Remplacer l'empreinte…",
      cancel: "Ne pas se connecter",
      cancelDefault: true,
    }),
  compte: (s) => {
    s.dialog = DIALOG(
      "account",
      "Se connecter à srv.exemple.lan",
      "Le serveur refuse l'accès avec votre compte Windows. Indiquez un compte autorisé sur \\\\srv.exemple.lan :",
      "Se connecter",
      {
        account: { user: "DEV\\jdupont", remember: true, conflict: null },
        note: "Hold les passe à Windows, comme l'Explorateur : ils servent ensuite pour tous les partages de ce serveur.",
      },
    );
  },
  compterefuse: (s) => {
    LOT3.compte(s);
    s.dialog.refusal = "Identifiants refusés par srv.exemple.lan.";
  },
  copier: (s) => {
    s.dialog = DIALOG("copy", "Copier", "Copier « rapport.pdf » vers :", "Copier", {
      field: { value: "E:\\Sauvegarde\\2026-12\\", select: [0, 23] },
      onConflict: "ask",
    });
  },
  copierrefus: (s) => {
    s.dialog = DIALOG("copy", "Copier", "Copier 3 éléments vers :", "Copier", {
      field: { value: "E:\\Sauve:garde\\", select: [0, 16] },
      onConflict: "ask",
      refusal: 'Un nom ne peut pas contenir \\ / : * ? " < > |',
    });
  },
  supprimer: (s) => {
    s.dialog = DIALOG("recycle", "Supprimer", "Envoyer « rapport.pdf » à la corbeille ?", "Corbeille");
  },
  definitif: (s) => {
    s.dialog = DIALOG(
      "delete",
      "Supprimer définitivement",
      "Supprimer définitivement « rapport.pdf » ? Cette suppression ne s'annule pas.",
      "Supprimer",
      { danger: true },
    );
  },
  dossier: (s) => {
    s.dialog = DIALOG("newFolder", "Nouveau dossier", "Nom du dossier :", "Créer", { field: { value: "Nouveau dossier", select: [0, 15] } });
  },
  conflit: (s) => {
    s.ops = OPS("open", {
      cards: [{ ...RUNNING, state: "asking", percent: 0, status: "0 %", detail: "préparation…" }],
      waiting: [],
      waitingButton: null,
      header: "Copies · 1 sur 1",
      question: {
        kind: "conflict",
        at: 0,
        op: 1,
        text: "« rapport.pdf » existe déjà dans E:\\Sauvegarde.",
        newLine: "Nouveau : 1,2\u00a0Mo · 20/12/2026 15:33 · plus récent",
        existingLine: "Existant : 1,1\u00a0Mo · 18/12/2026 09:41",
        canReplace: true,
        replaceTip: null,
        freeName: "rapport (2).pdf",
        forRest: "Faire de même pour les 11 autres conflits",
        refusal: null,
      },
    });
  },
  copies: (s) => {
    s.ops = OPS("open");
  },
  erreurs: (s) => {
    s.ops = OPS("open", {
      header: "Copies · 0 sur 1",
      cards: [
        card(1, "1\u00a0248 fichiers → E:\\Sauvegarde", "errors", 100, "erreurs", "3 éléments non copiés", [
          { name: "notes.db", message: "Le processus ne peut pas accéder au fichier car ce fichier est utilisé par un autre processus." },
          { name: "cles.pem", message: "Accès refusé." },
          { name: "pagefile.sys", message: "Accès refusé." },
        ]),
      ],
      waiting: [],
      waitingButton: null,
    });
  },
  indicateur: (s) => {
    s.ops = OPS("minimized", {
      indicator: { percent: 62, percentText: "62 %", time: "0:41", more: "+2", label: "Copies en cours : 62 %, 2 en attente" },
    });
  },
  renommer: (s) => {
    const tab = s.panes[0].tab;
    tab.rename = { row: tab.cursor, value: "Cargo.toml", select: [0, 5], refusal: "« Cargo.toml » existe déjà ici." };
  },
};

STATES.push(
  // the operation windows: the prototype's 460 px dialog (canvas/Prototype.dc.html)
  {
    name: "copier",
    state: "normal",
    ops3: "copier",
    mockup: {
      file: "canvas/Prototype.dc.html",
      setup:
        "c => { c.s.modal = { kind: 'copy', title: 'Copier', text: 'Copier « rapport.pdf » vers :', value: 'E:\\\\Sauvegarde\\\\2026-12\\\\', ok: 'Copier' }; }",
    },
  },
  { name: "copierrefus", state: "normal", ops3: "copierrefus" },
  // remote sources, PR 4: CONNEXIONS in the drives' window (docs/mockups/sources-distantes/Distant.dc.html, scene « connexions »)
  {
    name: "connexions",
    state: "normal",
    popup: "lecteurs",
    ops3: "connexions",
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene: "connexions" }, themes: true },
  },
  // the complement of the drives' window (fenetre-lecteurs/index.html): fourteen connections, scrolled to raspberry; « /vp »
  { name: "connexionsbeaucoup", state: "normal", popup: "lecteurs", ops3: "connexionsbeaucoup" },
  { name: "connexionsfrappe", state: "normal", popup: "lecteurs", ops3: "connexionsbeaucoup" },
  { name: "connexionsrien", state: "normal", popup: "lecteurs", ops3: "connexionsbeaucoup" },
  // remote sources, PR 4: a pane on vps-prod, and its connection lost
  {
    name: "distant",
    state: "normal",
    split: true,
    popupPane: "droit",
    ops3: "distant",
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene: "sftp" }, themes: true },
  },
  // remote sources, PR 11: a pane on an S3 bucket, 41 000 objects being read, the S3 component that does not answer
  {
    name: "distants3",
    state: "normal",
    split: true,
    popupPane: "droit",
    ops3: "distants3",
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene: "s3" }, themes: true },
  },
  {
    name: "distantbeaucoup",
    state: "normal",
    split: true,
    popupPane: "droit",
    ops3: "distantbeaucoup",
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene: "beaucoup" }, themes: true },
  },
  { name: "distants3muet", state: "normal", split: true, popupPane: "droit", ops3: "distants3muet" },
  { name: "remplacerun", state: "normal", split: true, ops3: "remplacerun" },
  { name: "remplacerplusieurs", state: "normal", split: true, ops3: "remplacerplusieurs" },
  {
    name: "distantperdu",
    state: "normal",
    split: true,
    popupPane: "droit",
    ops3: "distantperdu",
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene: "perdue" }, themes: true },
  },
  {
    name: "distantconnexion",
    state: "normal",
    split: true,
    popupPane: "droit",
    ops3: "distantconnexion",
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene: "connexion" }, themes: true },
  },
  // remote sources: the account a server asks for (docs/mockups/sources-distantes/SmbIdentifiants.dc.html)
  {
    name: "compte",
    state: "normal",
    ops3: "compte",
    mockup: { file: "sources-distantes/Distant.dc.html", setup: "c => { c.props = { ...c.props, scene: 'smb-identifiants' }; }" },
  },
  { name: "compterefuse", state: "normal", ops3: "compterefuse" },
  ...[
    ["motdepasse", "mot-de-passe"],
    ["hoteinconnu", "hote-inconnu"],
    ["empreinte", "empreinte"],
  ].map(([name, scene]) => ({
    name,
    state: "normal",
    split: true,
    popupPane: "droit",
    ops3: name,
    mockup: { file: "sources-distantes/Distant.dc.html", props: { scene }, themes: true },
  })),
  {
    name: "supprimer",
    state: "normal",
    ops3: "supprimer",
    mockup: {
      file: "canvas/Prototype.dc.html",
      setup:
        "c => { c.s.modal = { kind: 'delete', perm: false, names: ['rapport.pdf'], title: 'Supprimer', text: 'Envoyer à la corbeille « rapport.pdf » ?', ok: 'Corbeille' }; }",
    },
  },
  { name: "definitif", state: "normal", ops3: "definitif" },
  { name: "dossier", state: "normal", ops3: "dossier" },
  // no mockup: the conflict window, the rename field, a card in error
  { name: "conflit", state: "normal", ops3: "conflit" },
  { name: "renommer", state: "normal", ops3: "renommer" },
  { name: "erreurs", state: "normal", ops3: "erreurs" },
  // the copies window and its indicator (canvas/Main.dc.html; the queue unfolded, Apercu.dc.html)
  { name: "copies", state: "normal", ops3: "copies", mockup: { file: "canvas/Main.dc.html", setup: "c => { c.state.min = false; }" } },
  { name: "indicateur", state: "normal", ops3: "indicateur", mockup: { file: "canvas/Main.dc.html", setup: "c => { c.state.min = true; }" } },
  // the same copies window, its queue unfolded, against the overview's queue (canvas/Apercu.dc.html)
  { name: "attente", state: "normal", ops3: "copies", mockup: { file: "canvas/Apercu.dc.html" } },
);

// ---- Lot 4: the quick view and the viewer ----
// Texts and facts as `preview_view` and `viewer_view` in crates/hold-core/src/state/preview.rs
// give them; the text, the image and the pages come from fixtures.cjs.

/** A preview of the snapshot. */
const PREVIEW = (name, content, facts, more = {}) => ({
  token: 1,
  name,
  folder: "D:\\Projets\\berth",
  content,
  facts,
  icon: "t:md:72",
  ...more,
});
/** The viewer on `preview`, at the ninth file of 32. */
const VIEWER = (preview, more = {}) => ({ preview, position: "9 / 32", canPrevious: true, canNext: true, openLabel: "Ouvrir", ...more });
const TEXT = { kind: "text", note: null };
const MD_FACTS = [
  ["Type", "Fichier MD"],
  ["Taille", sz("24,0 Ko")],
  ["Modifié", "20/12/2026 15:33"],
];
/** The mockup's image and its facts (canvas/Apercu.dc.html). */
const PANORAMA = PREVIEW(
  "panorama.png",
  { kind: "image", width: 8192, height: 4572 },
  [
    ["Type", "Image PNG"],
    ["Taille", sz("22,6 Mo")],
    ["Dimensions", "8\u00a0192 × 4\u00a0572"],
    ["Modifié", "04/12/2026 12:05"],
  ],
  { folder: "D:\\Images\\photos" },
);
const PDF = PREVIEW("rapport.pdf", { kind: "pdf", pages: Array(12).fill([794, 1123]) }, [
  ["Type", "Fichier PDF"],
  ["Taille", sz("1,2 Mo")],
  ["Pages", "12"],
  ["Modifié", "20/12/2026 15:33"],
]);
const FILM = PREVIEW("film.mkv", { kind: "info", line: null }, [
  ["Type", "Fichier MKV"],
  ["Taille", sz("4,2 Go")],
  ["Modifié", "20/12/2026 15:33"],
]);
// Lot 8, PR 17: a video and a sound in the preview (mockups apercu-video, apercu-son,
// apercu-non-lu, apercu-erreur, apercu-trop-gros). The bytes come from window.cjs (`mediaBytes`):
// WebM (VP9, Opus), which Playwright's Chromium plays (it has no H.264 nor AAC).
const VIDEO_FACTS = [
  ["Durée", "12:07"],
  ["Dimensions", "1920 × 1080"],
  ["Vidéo", "H.264, 25 images/s"],
  ["Son", "AAC, stéréo, 48 kHz"],
  ["Taille", sz("486 Mo")],
  ["Modifié", "14/12/2026 17:20"],
];
const VIDEO = PREVIEW("assemblee-2026.mp4", { kind: "media", mime: "video/webm", video: true }, VIDEO_FACTS, { icon: "t:mp4:72" });
const SOUND = PREVIEW(
  "discours.m4a",
  { kind: "media", mime: "audio/webm", video: false },
  [
    ["Durée", "24:31"],
    ["Son", "AAC, stéréo, 44,1 kHz"],
    ["Débit", "64 kbit/s"],
    ["Taille", sz("11,4 Mo")],
    ["Modifié", "14/12/2026 15:02"],
  ],
  { icon: "t:m4a:72" },
);
const NOT_READ = PREVIEW(
  "concert-noel.mkv",
  { kind: "media", mime: "video/x-ms-asf", video: true },
  [
    ["Durée", "1:42:15"],
    ["Dimensions", "3840 × 2160"],
    ["Vidéo", "HEVC (H.265)"],
    ["Son", "E-AC-3, 5.1"],
    ["Taille", sz("3,8 Go")],
    ["Modifié", "21/12/2026 23:10"],
  ],
  { icon: "t:mkv:72" },
);
const LONG = "Compte rendu de la réunion du comité de pilotage du vingt-deux décembre, version corrigée et relue par tout le monde.md";

/** The card of a test alone in the copies window: it stays until « Fermer ». */
const TESTED = (state, status, detail, errors = []) =>
  OPS("open", {
    header: "Copies · 0 sur 1",
    cards: [{ ...card(1, "Tester photos.zip", state, 100, status, detail, errors), close: true }],
    waiting: [],
    waitingButton: null,
  });

/** What each lot 4 state puts in the snapshot (`ops4` of its entry in STATES). */
const LOT4 = {
  compresser: (s) => {
    s.dialog = DIALOG("compress", "Compresser", "Compresser « photos » dans :", "Compresser", {
      field: { value: "E:\\Sauvegarde\\photos.tar.gz", select: [14, 20] },
      formats: [
        { format: "zip", label: "zip" },
        { format: "sevenZ", label: "7z" },
        { format: "tarGz", label: "tar.gz" },
        { format: "tarZst", label: "tar.zst" },
      ],
      format: "tarGz",
    });
  },
  extraire: (s) => {
    s.dialog = DIALOG("unpack", "Extraire", "Extraire « photos.zip » vers :", "Extraire", {
      field: { value: "E:\\Sauvegarde\\", select: [0, 14] },
      onConflict: "ask",
      note: "Une archive qui a plusieurs éléments à sa racine reçoit un dossier à son nom.",
    });
  },
  testbon: (s) => (s.ops = TESTED("done", "fini", "Archive en bon état : 1\u00a0204 fichiers")),
  testlong: (s) => {
    const errors = Array.from({ length: 40 }, (_, i) => ({
      name: `2026\\${"vacances".repeat(12)}-${i}.jpg`,
      message: "Ce fichier est abîmé dans l'archive.",
    }));
    s.ops = TESTED("errors", "erreurs", "40 fichiers abîmés", errors);
  },
  testabime: (s) =>
    (s.ops = TESTED("errors", "erreurs", "2 fichiers abîmés", [
      { name: "2026\\été\\plage.jpg", message: "Ce fichier est abîmé dans l'archive." },
      { name: "2026\\été\\bateau.jpg", message: "Ce fichier est abîmé dans l'archive." },
    ])),
  apercu: (s) => (s.preview = PREVIEW("AGENTS.md", TEXT, MD_FACTS)),
  apercuimage: (s) => (s.preview = PANORAMA),
  apercufiche: (s) => (s.preview = FILM),
  apercuparent: (s) => (s.preview = PREVIEW("..", { kind: "info", line: "Dossier parent" }, [], { icon: "t:.folder:72" })),
  apercuechec: (s) => (s.preview = PREVIEW("cles.pem", { kind: "failed", message: "Impossible de lire ce fichier : Accès refusé." }, MD_FACTS)),
  apercuvideo: (s) => (s.preview = VIDEO),
  apercuson: (s) => (s.preview = SOUND),
  apercunonlu: (s) => (s.preview = NOT_READ),
  apercuinjoignable: (s) => (s.preview = { ...VIDEO, facts: VIDEO_FACTS.slice(4) }),
  apercutropgros: (s) =>
    (s.preview = PREVIEW(
      "rushes-ag.mp4",
      { kind: "info", line: `Trop gros pour l’aperçu dans une archive (2,1${NBSP}Go).` },
      [
        ["Taille", sz("2,1 Go")],
        ["Modifié", "14/12/2026 18:05"],
      ],
      { icon: "t:mp4:72" },
    )),
  visionneusevideo: (s) => (s.viewer = VIEWER(VIDEO)),
  visionneuse: (s) => (s.viewer = VIEWER(PANORAMA, { position: "9 / 9", canNext: false })),
  visionneusetexte: (s) =>
    (s.viewer = VIEWER(PREVIEW("AGENTS.md", { kind: "text", note: `Début du fichier : 2${NBSP}Mo sur 480${NBSP}Mo` }, MD_FACTS))),
  visionneusepdf: (s) => (s.viewer = VIEWER(PDF)),
  visionneusealerte: (s) => {
    s.viewer = VIEWER(FILM);
    s.panes[0].tab.alert = {
      before: "Impossible d'ouvrir ",
      subject: "D:\\Projets\\berth\\film.mkv",
      after: " : aucune application n'est associée à ce fichier.",
    };
  },
  visionneusefiche: (s) => (s.viewer = VIEWER(FILM)),
  visionneuselongue: (s) => (s.viewer = VIEWER(PREVIEW(LONG, TEXT, MD_FACTS, { folder: "D:\\Projets\\berth\\documents\\réunions\\2026" }))),
};

STATES.push(
  // the quick view beside the list (canvas/Prototype.dc.html), on its AGENTS.md
  {
    name: "apercu",
    state: "normal",
    ops4: "apercu",
    mockup: { file: "canvas/Prototype.dc.html", setup: "c => { c.s.quick = true; const p = c.s.panes[0], t = p.tabs[p.ti]; t.cur = 'AGENTS.md'; }" },
  },
  { name: "apercuimage", state: "normal", ops4: "apercuimage" },
  { name: "apercufiche", state: "normal", ops4: "apercufiche", split: true },
  { name: "apercuparent", state: "normal", ops4: "apercuparent" },
  { name: "apercuechec", state: "normal", ops4: "apercuechec" },
  // lot 8, PR 17: the player, paused on the first image; a format not read; a file that does not answer
  { name: "apercu-video", state: "normal", ops4: "apercuvideo" },
  { name: "apercu-son", state: "normal", ops4: "apercuson" },
  { name: "apercu-non-lu", state: "normal", ops4: "apercunonlu" },
  { name: "apercu-erreur", state: "normal", ops4: "apercuinjoignable" },
  { name: "apercu-trop-gros", state: "normal", ops4: "apercutropgros" },
  { name: "visionneuse-video", state: "normal", ops4: "visionneusevideo" },
  { name: "apercuclavier", state: "normal", ops4: "apercu" },
  // the viewer (canvas/Apercu.dc.html), its card larger than the mockup's
  { name: "visionneuse", state: "normal", ops4: "visionneuse", mockup: { file: "canvas/Apercu.dc.html" } },
  { name: "visionneusetexte", state: "normal", ops4: "visionneusetexte" },
  { name: "visionneusepdf", state: "normal", ops4: "visionneusepdf" },
  { name: "visionneusezoom", state: "normal", ops4: "visionneuse" },
  // a file that did not open, a page Windows cannot draw (window.cjs refuses it)
  { name: "visionneusealerte", state: "normal", ops4: "visionneusealerte" },
  { name: "visionneusepagerefusee", state: "normal", ops4: "visionneusepdf" },
  { name: "visionneusefiche", state: "normal", ops4: "visionneusefiche" },
  // small windows: no column under 900 px, a long name cut
  { name: "visionneuseetroite", state: "normal", ops4: "visionneusefiche", size: [800, 560] },
  { name: "visionneuselongue", state: "normal", ops4: "visionneuselongue", size: [800, 560] },
  // the windows of whole archives and the card of a test: no mockup, drawn as the Copy window and the copies' cards
  { name: "compresser", state: "normal", ops4: "compresser" },
  { name: "extraire", state: "normal", ops4: "extraire" },
  { name: "testbon", state: "normal", ops4: "testbon" },
  { name: "testabime", state: "normal", ops4: "testabime" },
  { name: "testlong", state: "normal", ops4: "testlong" },
);

// ---- Lot 5: « Rechercher partout » (Ctrl F) and its list ----
// The scenes of docs/mockups/lot-5/Recherche.dc.html (`dropFor()`), as `search_view` in
// crates/hold-core/src/state/search.rs gives them: its texts, its 12 results, the second chosen.

/** The mockup's results for « facture » (`allHits()`): name, folder, size or « Dossier », date. */
const U = "C:\\Users\\jdupont";
const HITS = [
  ["Factures", `${U}\\Documents`, "Dossier", "19/12/2026 17:42"],
  ["Factures fournisseurs", "D:\\Projets\\atelier-bois\\admin", "Dossier", "02/12/2026 10:15"],
  ["facture-2026-118.pdf", `${U}\\Documents\\Factures\\2026`, "184 Ko", "22/12/2026 16:08"],
  ["facture-2026-117.pdf", `${U}\\Documents\\Factures\\2026`, "176 Ko", "15/12/2026 09:31"],
  ["facture_edf_novembre-2026.pdf", `${U}\\Documents\\Factures\\Énergie`, "92 Ko", "04/12/2026 08:12"],
  ["facture-modele.docx", "D:\\Projets\\atelier-bois\\admin\\modèles", "38 Ko", "12/09/2026 14:20"],
  ["modele-facture-client.odt", "D:\\Projets\\atelier-bois\\admin\\modèles", "41 Ko", "21/11/2026 11:02"],
  ["Relevé-factures-2025.xlsx", `${U}\\Documents\\Comptabilité\\2025`, "62 Ko", "30/01/2026 18:47"],
  ["scan_facture_garage_peugeot.jpg", `${U}\\Pictures\\Scans`, "1,4 Mo", "08/10/2026 12:55"],
  ["numerotation-factures.md", "D:\\Projets\\berth\\docs\\notes", "3,2 Ko", "27/08/2026 21:10"],
  ["export-factures-q3.csv", "D:\\Projets\\atelier-bois\\compta\\exports\\2026", "214 Ko", "03/10/2026 09:00"],
  ["FactureRenderer.cs", "D:\\Projets\\2024\\client-moreau\\src\\Billing\\Pdf", "7,9 Ko", "14/06/2024 16:33"],
];

/** A result row, its coral part where the mockup's `hit()` finds the text, case and accents folded. */
function hitRow([name, folder, size, date], text) {
  const fold = (x) =>
    x
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase();
  const at = fold(name).indexOf(fold(text));
  const dir = size === "Dossier";
  const ext = dir ? ".folder" : name.slice(name.lastIndexOf(".") + 1).toLowerCase();
  return {
    name,
    highlight: at < 0 ? [] : [[at, at + text.length]],
    folder,
    isDir: dir,
    icon: `t:${ext}:16`,
    size: dir ? size : sz(size),
    modified: date,
  };
}

const OPEN_KEYS = [
  ["Entrée", "ouvrir"],
  ["Ctrl Entrée", "dans l'autre volet"],
];

/** The same as Rust writes them since 2026-12-24, shorter: Tab joined them. */
const SHORT_KEYS = [
  ["Entrée", "ouvrir"],
  ["Ctrl Entrée", "autre volet"],
];

/** The search open on `text`, with `more` over it. */
const SEARCH = (text, more = {}) => ({
  open: true,
  text,
  rows: [],
  first: 0,
  total: 0,
  chosen: null,
  countLine: null,
  indexLine: "Index à jour · 3 lecteurs",
  building: null,
  notice: null,
  excludedLine: null,
  emptyLine: null,
  history: [],
  footer: null,
  contentToo: null,
  scope: { everywhere: true, label: "Partout", path: null },
  ...more,
});

/** The mockup's results tab (`results()`): name, folder under D:\\Projets, size, date. */
const P = "D:\\Projets";
const FOUND = [
  ["facture-2024-031", "2024\\client-moreau\\factures", "212 Ko", "28/03/2024 17:02"],
  ["facture-2024-044", "2024\\client-moreau\\factures", "208 Ko", "30/04/2024 16:47"],
  ["devis-signé-moreau", "2024\\client-moreau\\contrat", "1,1 Mo", "12/02/2024 09:15"],
  ["facture-2024-057", "2024\\client-lefebvre\\factures", "196 Ko", "31/05/2024 18:20"],
  ["relance-impayé-juin", "2024\\client-lefebvre\\courriers", "84 Ko", "18/06/2024 11:03"],
  ["facture-2025-002", "2025\\mairie-vernon\\factures", "231 Ko", "31/01/2025 17:40"],
  ["bon-de-commande-1188", "2025\\mairie-vernon\\marché", "362 Ko", "06/01/2025 10:12"],
  ["facture-2025-019", "2025\\mairie-vernon\\factures", "228 Ko", "28/03/2025 16:55"],
  ["conditions-générales", "atelier-bois\\admin", "146 Ko", "02/09/2025 14:08"],
  ["facture-acompte-2026-004", "atelier-bois\\admin\\factures\\2026", "174 Ko", "15/02/2026 10:30"],
  ["facture-2026-031", "atelier-bois\\admin\\factures\\2026", "181 Ko", "30/04/2026 18:02"],
  ["récap-tva-t2", "atelier-bois\\compta\\2026", "96 Ko", "15/07/2026 09:44"],
  ["facture-2026-058", "atelier-bois\\admin\\factures\\2026", "186 Ko", "31/07/2026 17:20"],
  ["facture-2026-092", "atelier-bois\\admin\\factures\\2026", "179 Ko", "30/10/2026 18:11"],
  ["avoir-2026-003", "atelier-bois\\admin\\factures\\2026", "88 Ko", "12/11/2026 08:50"],
  ["facture-2026-118", "atelier-bois\\admin\\factures\\2026", "184 Ko", "22/12/2026 16:08"],
  ["offre-hébergement-ovh", "site\\docs", "512 Ko", "03/03/2026 21:30"],
  ["factures-exemple-zugferd", "berth\\docs\\exemples", "2,4 Mo", "09/11/2026 14:12"],
];
/** « Dans »'s list, as `advanced::places` gives it: the indexed drives, the drives, the other pane. */
const PLACES = [
  { kind: "indexed", text: "Tous les lecteurs indexés", note: null },
  { kind: "drive", text: "C:\\", note: "Système" },
  { kind: "drive", text: "D:\\", note: "Données" },
  { kind: "drive", text: "E:\\", note: "Sauvegarde" },
  { kind: "otherPane", text: "E:\\Sauvegarde\\2026-12", note: "Autre volet" },
  // (the cursor on `packages`, nothing marked: the selection is its folder)
  { kind: "selection", text: "D:\\Projets\\berth\\packages", note: "Sélection" },
];
/** The results tab's id. */
const RESULTS_TAB = 9;

/**
 * The left pane as a results tab of « *.pdf · contenu « facture » · dans D:\\Projets », the
 * search running or done (the mockup's scenes `resultats` and `fin`).
 * @param s - The snapshot.
 * @param done - The search is over.
 * @returns The tab's rows and folders, for the `rows` command.
 */
function results(s, done) {
  const left = s.panes[0];
  const rows = FOUND.map(([name, , size, date]) => withKey(F(name, "pdf", size, date), "details"));
  left.tabs = [
    { id: 1, title: "Projets", locked: false, kind: null },
    { id: RESULTS_TAB, title: "Recherche : *.pdf", locked: false, kind: null },
  ];
  left.activeTab = 1;
  left.tab = {
    ...left.tab,
    id: RESULTS_TAB,
    path: "<résultats 1>",
    drive: "",
    crumbs: [],
    free: "",
    sort: { key: "name", dir: "asc" },
    // (‹ and Alt ← go back to the folder before the search)
    canBack: true,
    canParent: false,
    parentRow: false,
    rowCount: rows.length,
    received: rows.length,
    cursor: 2,
    cursorName: null,
    favorite: false,
    history: [],
    summary: "",
    results: {
      line: "*.pdf · contenu « facture » · dans D:\\Projets",
      status: done
        ? "37 trouvés dans 12 430 fichiers, en 4,2 s · 12 en ligne non lus · 3 refusés".replace(/ (\d{3})/g, `${NBSP}$1`)
        : `Recherche… 12${NBSP}430 fichiers lus · 37 trouvés · D:\\Projets\\2024\\…`,
      running: !done,
      excludedLine: null,
    },
  };
  s.prompt = `${P}>`;
  return { [RESULTS_TAB]: { rows, folders: FOUND.map(([, w]) => [w, `${P}\\${w}`]) } };
}

/** The flat view's files (docs/mockups/vue-a-plat/index.html, `TREE`): by subfolder, « name|size|date ». */
const FLAT_TREE = {
  "": ["releve-annuel-2025.pdf|412 Ko|02/01/2026 09:14", "a-classer.txt|1,1 Ko|20/12/2026 18:02"],
  2024: ["2024-impots.pdf|1,4 Mo|30/05/2024 21:40"],
  "2024\\Eau": ["2024-03-eau.pdf|88 Ko|12/03/2024 08:10", "2024-09-eau.pdf|91 Ko|11/09/2024 08:12"],
  "2024\\Énergie": ["2024-01-energie.pdf|176 Ko|15/01/2024 07:55", "2024-07-energie.pdf|181 Ko|15/07/2024 07:58"],
  2025: [],
  "2025\\Eau": ["2025-03-eau.pdf|90 Ko|12/03/2025 08:11", "2025-09-eau.pdf|92 Ko|10/09/2025 08:09"],
  "2025\\Énergie": [
    "2025-01-energie.pdf|179 Ko|15/01/2025 07:51",
    "2025-07-energie.pdf|183 Ko|15/07/2025 07:50",
    "contrat-energie.pdf|640 Ko|04/02/2025 16:22",
  ],
  "2025\\Internet": ["2025-internet-annuel.pdf|61 Ko|03/01/2025 10:00"],
  2026: ["01-eau.pdf|92 Ko|14/01/2026 08:10", "02-energie.pdf|184 Ko|15/02/2026 07:52", "03-internet.pdf|61 Ko|03/03/2026 10:01"],
  "2026\\Garanties": [
    "lave-linge.pdf|1,2 Mo|22/06/2026 14:30",
    "contrat-energie.pdf|702 Ko|05/02/2026 11:47",
    "ticket-frigo.jpg|2,3 Mo|28/08/2026 19:05",
  ],
};

/** `D:\\Factures` flat (Ctrl B) in the left pane, its files by name, as the mockup draws it; `more` over what it says. */
function flatView(s, more = {}, tab = {}) {
  const files = Object.entries(FLAT_TREE)
    .flatMap(([dir, list]) => list.map((f) => [dir, ...f.split("|")]))
    .sort((a, b) => a[1].localeCompare(b[1], "fr", { numeric: true }));
  const shown = more.empty ? [] : files;
  const rows = shown.map(([, name, size, date]) => {
    const dot = name.lastIndexOf(".");
    return withKey(F(name.slice(0, dot), name.slice(dot + 1), size.replace(" ", NBSP), date), "details");
  });
  const root = more.empty ? "D:\\Factures\\Vide" : "D:\\Factures";
  const crumbs = root.split("\\").map((name, i, all) => ({ name, path: i === 0 ? "D:\\" : all.slice(0, i + 1).join("\\") }));
  s.panes[0].tab = {
    ...s.panes[0].tab,
    path: root,
    crumbs,
    parentRow: false,
    rowCount: rows.length,
    received: rows.length,
    cursor: 0,
    empty: rows.length === 0,
    summary: `${rows.length} fichier${rows.length > 1 ? "s" : ""}`,
    flat: {
      root,
      title: "Vue à plat",
      status: "19 fichiers dans 10 dossiers",
      hint: "Ctrl B ou Retour arrière pour revenir",
      reading: false,
      skipped: null,
      skippedFolders: [],
      empty: null,
      ...more,
    },
    ...tab,
  };
  s.panes[0].tabs[s.panes[0].activeTab].title = crumbs.at(-1).name;
  s.prompt = `${root}>`;
  return { [s.panes[0].tab.id]: { rows, folders: shown.map(([dir]) => [dir && `${dir}\\`, dir ? `${root}\\${dir}` : root]) } };
}

/** What each lot 5 state puts in the snapshot (`ops5` of its entry in STATES). */
const LOT5 = {
  frappe: (s) => {
    s.search = SEARCH("facture", {
      rows: HITS.map((h) => hitRow(h, "facture")),
      total: 1284,
      chosen: 1,
      countLine: `1${NBSP}284 résultats`,
      footer: OPEN_KEYS,
    });
    s.indexTip = "Index à jour · 3 lecteurs";
  },
  construction: (s) => {
    const ready = HITS.filter(([, w]) => w.startsWith("C:") || w.startsWith("D:\\Projets\\atelier"));
    s.search = SEARCH("facture", {
      rows: ready.map((h) => hitRow(h, "facture")),
      total: ready.length,
      chosen: 1,
      countLine: `${ready.length} résultats pour l'instant`,
      indexLine: `Index en construction : D: 62${NBSP}%`,
      building: 62,
      footer: OPEN_KEYS,
    });
    s.indexTip = s.search.indexLine;
  },
  limite: (s) => {
    const rows = HITS.filter(([, w]) => !w.startsWith("E:")).slice(0, 9);
    s.search = SEARCH("facture", {
      rows: rows.map((h) => hitRow(h, "facture")),
      total: 1191,
      chosen: 1,
      countLine: `1${NBSP}191 résultats`,
      indexLine: "2 lecteurs indexés · E: et F: non indexés",
      notice: { kind: "addDrive", letter: "E", label: "Indexer E: (clé USB)" },
      excludedLine: "AppData, node_modules et .git ne sont pas indexés",
      footer: OPEN_KEYS,
    });
    s.indexTip = s.search.indexLine;
  },
  aucun: (s) => {
    s.search = SEARCH("facture 2025", {
      countLine: "Aucun résultat",
      emptyLine: "Aucun nom ne contient « facture 2025 ».",
      contentToo: "Chercher aussi dans le contenu (Alt Maj F7)",
      footer: [
        ["Entrée", "chercher dans le contenu"],
        ["Alt F7", "recherche avancée"],
      ],
    });
    s.indexTip = "Index à jour · 3 lecteurs";
  },
  // Ctrl F in the open folder, walked, and nothing found there (spec of 2026-12-24)
  dossier: (s) => {
    const rows = HITS.filter(([, w]) => w.startsWith("D:\\Projets"));
    s.search = SEARCH("facture", {
      rows: rows.map((h) => hitRow(h, "facture")),
      total: rows.length,
      chosen: 0,
      countLine: `${rows.length} résultats pour l'instant`,
      indexLine: "Recherche en cours…",
      footer: [...SHORT_KEYS, ["Maj Entrée", "dans un onglet"], ["Alt F7", "recherche avancée"], ["Tab", "partout"]],
      scope: { everywhere: false, label: "Projets", path: P },
    });
  },
  dossiervide: (s) => {
    s.search = SEARCH("facture 2025", {
      countLine: "Aucun résultat",
      indexLine: P,
      emptyLine: "Aucun nom ne contient « facture 2025 » dans ce dossier.",
      contentToo: "Chercher aussi dans le contenu (Alt Maj F7)",
      footer: [
        ["Entrée", "chercher dans le contenu"],
        ["Alt F7", "recherche avancée"],
        ["Tab", "partout"],
      ],
      scope: { everywhere: false, label: "Relevés bancaires 2025", path: P },
    });
  },
  partout: (s) => {
    LOT5.frappe(s);
    s.search.footer = [...SHORT_KEYS, ["Maj Entrée", "dans un onglet"], ["Alt F7", "recherche avancée"], ["Tab", "ce dossier"]];
  },
  historique: (s) => {
    const past = [
      ["facture", "aujourd'hui 09:12"],
      ["*.pdf contrat", "aujourd'hui 08:40"],
      ["projets\\ budget", "hier 18:05"],
      ["IMG_41", "hier 11:22"],
      ["nginx.conf", "21/12/2026"],
      ["devis atelier", "20/12/2026"],
      ["*.psd", "18/12/2026"],
      ["cv jdupont", "14/12/2026"],
    ];
    s.search = SEARCH("", {
      chosen: 0,
      countLine: "Recherches récentes",
      history: past.map(([text, date]) => ({ text, date })),
      footer: [
        ["Entrée", "reprendre"],
        ["Suppr", "retirer de la liste"],
      ],
    });
    s.indexTip = "Index à jour · 3 lecteurs";
  },
  // Alt F7 (the mockup's `modal()`): opened by Alt Maj F7, the cursor in Contenu
  avancee: (s) => {
    s.advanced = {
      rule: {
        text: "*.pdf",
        places: { kind: "folders", paths: [P] },
        content: { text: "facture", case: false, wholeWords: false, regex: false },
        size: { kind: "over", bytes: 100 * 1024 },
        modified: { kind: "last", count: 6, unit: "months" },
        subfolders: true,
        inArchives: false,
        hidden: false,
        folders: true,
      },
      filled: false,
      content: true,
      placeError: null,
      contentError: null,
      dateError: null,
      places: PLACES,
      names: ["facture", "*.pdf", "devis atelier", "nginx.conf"],
      home: "D:\\Projets\\berth",
    };
  },
  // a rule Rust refuses: content on all the indexed drives, its line under « Dans »
  avanceeerreur: (s) => {
    LOT5.avancee(s);
    s.advanced.rule.places = { kind: "indexed" };
    s.advanced.placeError = "Choisissez où chercher : le contenu, la taille et la date se lisent dossier par dossier.";
  },
  // the 10 000 first results (no mockup)
  plafond: (s) => {
    const pages = results(s, true);
    s.panes[0].tab.results.status = `Les 10${NBSP}000 premiers résultats : précisez la recherche.`;
    return pages;
  },
  // a content expression too slow on some files (no mockup)
  lente: (s) => {
    const pages = results(s, true);
    s.panes[0].tab.alert = { before: "Expression trop lente sur facture-2026-118.pdf et 3 autres : sautés.", subject: "", after: "" };
    return pages;
  },
  avanceeliste: (s) => LOT5.avancee(s),
  aplat: (s) => flatView(s),
  aplatlecture: (s) => flatView(s, { title: "Lecture…", status: "7 fichiers dans 4 dossiers", hint: "Échap arrête", reading: true }),
  aplatarretee: (s) =>
    flatView(s, { title: "Vue à plat arrêtée", status: "19 fichiers lus, la suite n'est pas listée", hint: "Ctrl B deux fois relance" }),
  aplatillisibles: (s) =>
    flatView(s, {
      skipped: "2 dossiers illisibles, sautés",
      skippedFolders: ["2025\\Scans privés", "System Volume Information"].map((d) => ({ path: `D:\\Factures\\${d}`, reason: "accès refusé" })),
    }),
  aplatvide: (s) =>
    flatView(s, {
      status: "aucun fichier",
      empty: { title: "Aucun fichier", text: "« Vide » et ses 3 sous-dossiers ne contiennent aucun fichier." },
    }),
  aplaticones: (s) => flatView(s, {}, { view: "icons" }),
  aplatcopier: (s) => {
    const names = ["2025\\Énergie|contrat-energie.pdf", "2026\\Garanties|contrat-energie.pdf", "2026\\Garanties|lave-linge.pdf"];
    s.dialog = DIALOG("copy", "Copier 3 fichiers", "Vers", "Copier", {
      field: { value: "E:\\Sauvegarde\\2026-12\\", select: [0, 22] },
      onConflict: "ask",
      flat: {
        keep: false,
        help: "Recrée « 2025\\Énergie », « 2026\\Garanties »… dans le dossier de destination. Décoché, tous les fichiers vont au même endroit.",
        files: names.map((n) => ({ folder: n.split("|")[0], name: n.split("|")[1] })),
        more: null,
        twins: "Deux fichiers s'appellent « contrat-energie.pdf » : la file des copies posera la question habituelle pour le second.",
        undo: "Les copies passent par la file des copies ; Ctrl Z les défait.",
      },
    });
    return flatView(s, { status: "19 fichiers dans 10 dossiers · 3 marqués" }, { summary: `19 fichiers · 3 marqués, 2,5${NBSP}Mo` });
  },
  resultats: (s) => results(s, false),
  fin: (s) => results(s, true),
};

STATES.push(
  // the field and its list over the panes (lot-5/Recherche.dc.html, 1280 × 800, dark and light)
  ...["frappe", "construction", "limite", "aucun", "historique"].map((scene) => ({
    name: `recherche-${scene}`,
    state: "normal",
    split: true,
    ops5: scene,
    mockup: { file: "lot-5/Recherche.dc.html", props: { scene }, themes: true },
  })),
  // Alt F7's window, a results tab running and done (lot-5/Recherche.dc.html, dark and light)
  ...["avancee", "resultats", "fin"].map((scene) => ({
    name: `recherche-${scene}`,
    state: "normal",
    split: true,
    ops5: scene,
    whole: true,
    mockup: { file: "lot-5/Recherche.dc.html", props: { scene }, themes: true },
  })),
  // a rule refused, the 10 000 first results, an expression too slow, the list of « Dans » open: no mockup
  ...["avanceeerreur", "plafond", "lente", "avanceeliste"].map((scene) => ({
    name: `recherche-${scene}`,
    state: "normal",
    split: true,
    ops5: scene,
    whole: true,
  })),
  // Ctrl F in the open folder, and everywhere with every key of its foot: no mockup
  ...["dossier", "dossiervide", "partout"].map((scene) => ({ name: `recherche-${scene}`, state: "normal", split: true, ops5: scene })),
  // the flat view (Ctrl B; docs/mockups/vue-a-plat/index.html, its captures beside it)
  ...["", "lecture", "arretee", "illisibles", "vide", "icones", "copier"].map((scene) => ({
    name: `aplat${scene && `-${scene}`}`,
    state: "normal",
    split: true,
    ops5: `aplat${scene}`,
    whole: true,
  })),
  { name: "aplat-etroit", state: "normal", split: true, ops5: "aplatillisibles", size: [760, 640] },
  // the field closed, and under 960 px a magnifier: no mockup
  { name: "recherche-fermee", state: "normal" },
  { name: "recherche-loupe", state: "normal", size: [900, 640] },
);

// ---- Lot 6: the Settings window (docs/mockups/lot-6/Parametres.dc.html, 1280 × 800, dark and light) ----
// Each state is the mockup's scene, the window opened on its section, the values as the scene draws them. Général
// has no Total Commander card until PR 12, Affichage neither Colonnes nor Couleurs until PRs 7 and 8.
const LOT6 = {
  // Berth installed and followed, its accent not Windows'
  general: (s) => {
    s.theme.accent = { kind: "berth", light: "#d6543d", dark: "#f27a63", windows: false };
  },
  affichage: () => {},
  volets: () => {},
  commande: (s) => {
    s.settings.values.commandHistory = 50;
    s.settings.terminals = { wt: true, pwsh: true, distros: ["Ubuntu"] };
  },
  // settings.json changed outside Hold and no longer read
  casse: (s) => {
    LOT6.general(s);
    s.settings.file = { state: "broken", reason: "expected `,` or `}` at line 14 column 3" };
  },
  // Tri d'un nouvel onglet open
  liste: () => {},
  // Rétablir's dialog and Chercher are drawn on Copies (PR 4): the app shows them on Général and Affichage
  retablir: (s) => {
    LOT6.general(s);
    s.settings.values.theme = "dark";
    s.settings.values.startup.panes = s.settings.defaults.startup.panes === "two" ? "one" : "two";
    s.settings.values.startup.tabs = s.settings.defaults.startup.tabs === "restore" ? "home" : "restore";
    s.settings.notDefault.general = 3;
  },
  chercher: () => {},
  // PR 4's sections, the values as the mockup draws them
  favoris: (s) => {
    const fav = (at, name, path, items = null) => ({ at, name, path, missing: false, items });
    s.settings.favorites = [
      fav([0], "Projets", "D:\\Projets"),
      fav([1], "Téléchargements", "C:\\Users\\moi\\Downloads"),
      fav([2], "Travail", null, [
        fav([2, 0], "Dépôt srv", "\\\\srv.exemple.lan\\depot"),
        fav([2, 1], "Recette", "D:\\Recette\\2026"),
        fav([2, 2], "Livraisons", "E:\\Livraisons"),
      ]),
      fav([3], "Total Commander", null, [
        fav([3, 0], "Outils", "C:\\Outils"),
        fav(
          [3, 1],
          "Clients",
          null,
          [0, 1, 2, 3, 4, 5].map((i) => fav([3, 1, i], `Client ${i + 1}`, `D:\\Clients\\${i + 1}`)),
        ),
      ]),
    ];
  },
  copies: () => {},
  recherche: (s) => {
    const drive = (letter, label, media, fs, indexed, names, removable = false) => ({
      letter,
      label,
      fs,
      indexed,
      names,
      byDefault: indexed,
      removable,
      media,
      building: null,
    });
    s.settings.drives = [
      drive("C", "Windows", "ssd", "NTFS", true, 1214380),
      drive("D", "Données", "ssd", "NTFS", true, 402115),
      drive("E", "Sauvegardes", "hdd", "NTFS", false, null),
      drive("F", "", "usb", "exFAT", false, null, true),
    ];
    s.settings.values.indexExcluded = ["node_modules", ".git", "AppData", "$Recycle.Bin", "D:\\Projets\\archives-2019"];
    s.settings.defaults.indexExcluded = ["node_modules", ".git", "AppData", "$Recycle.Bin"];
    s.settings.values.searchHistory = { searches: 8, names: 20 };
    s.settings.notDefault.search = 1;
  },
  archives: () => {},
  visionneuse: (s) => {
    s.settings.values.editor = "C:\\Program Files\\Notepad++\\notepad++.exe";
    s.settings.notDefault.viewer = 1;
  },
  groupe: (s) => LOT6.favoris(s),
};
const SECTION_OF = {
  general: "Général",
  affichage: "Affichage",
  volets: "Volets et onglets",
  commande: "Ligne de commande",
  casse: "Général",
  liste: "Volets et onglets",
  retablir: "Général",
  chercher: "Affichage",
  favoris: "Favoris",
  copies: "Copies",
  recherche: "Recherche et index",
  archives: "Archives",
  visionneuse: "Visionneuse",
  groupe: "Favoris",
};
// what is done in the window before the shot
const SETTINGS_ACT = {
  liste: { click: '[aria-label="Tri d’un nouvel onglet"]' },
  retablir: { click: ".hold-set-reset" },
  chercher: { type: "cachés" },
  favoris: { click: '[role="treeitem"][aria-label="Dépôt srv"]' },
  groupe: { click: '[role="treeitem"][aria-label="Travail"]', key: "Delete" },
};

STATES.push(
  ...Object.keys(LOT6).map((scene) => ({
    name: `parametres-${scene}`,
    state: "normal",
    ops6: scene,
    settingsSection: SECTION_OF[scene],
    settingsAct: SETTINGS_ACT[scene],
    mockup: { file: "lot-6/Parametres.dc.html", props: { scene }, themes: true },
  })),
);

// remote sources, PR 5: Paramètres › Connexions (docs/mockups/sources-distantes/Reglages.dc.html), the mockup's list;
// SMB alone offered (decision 69)
const reglages = (s) => {
  const conn = (id, name, kind, group, address, via = null) => ({
    id,
    name,
    kind,
    group,
    address,
    letter: null,
    inDrives: false,
    ftps: address.startsWith("ftps:"),
    via,
  });
  s.offeredKinds = ["smb"];
  s.connections = {
    list: [
      conn("c1", "vps-prod", "sftp", "Travail", "deploy@vps-prod.exemple.fr"),
      conn("c2", "vps-preprod", "sftp", "Travail", "deploy@preprod.exemple.fr"),
      conn("c3", "srv", "smb", "Travail", "\\\\srv.exemple.lan\\depot"),
      conn("c4", "aws-perso", "s3", "Perso", "s3://photos-famille · eu-west-3"),
      conn("c5", "ovh-perso", "ftp", "Perso", "ftps://moiperso@ftp.cluster021.web.exemple.fr"),
      conn("c6", "photos (nas)", "smb", "Perso", "\\\\nas\\photos · NAS\\jdupont"),
    ],
    groups: ["Travail", "Perso"],
    sessions: [],
    trial: null,
    bastions: [],
    bastionsFolded: false,
    bastionTrial: null,
  };
  s.connectionForms = {
    c6: {
      id: "c6",
      name: "photos (nas)",
      kind: "smb",
      group: "Perso",
      remember: true,
      share: "\\\\nas\\photos",
      account: "other",
      user: "NAS\\jdupont",
      letter: null,
    },
  };
};
LOT6["reglages-smb"] = (s) => {
  reglages(s);
  s.connections.trial = {
    button: "Tester",
    busy: false,
    line: { before: "Connexion réussie : 2 312 éléments dans ", subject: "\\\\nas\\photos", after: "." },
    failed: false,
  };
};
// an SFTP connection (mockup Reglages.dc.html, scene sftp): the address composed by Rust, « Clé », the host key Hold
// accepted (dev-back2, aee5c62d)
LOT6["reglages-sftp"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "sftp"];
  s.connectionForms.c1 = {
    id: "c1",
    name: "vps-prod",
    kind: "sftp",
    group: "Travail",
    remember: true,
    host: "vps-prod.exemple.fr",
    port: 22,
    user: "deploy",
    start: "/var/www/site",
    address: "sftp://deploy@vps-prod.exemple.fr:22/var/www/site",
    auth: "key",
    key: "C:\\Users\\moi\\.ssh\\id_ed25519",
    hostKey: {
      key: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o",
      file: "C:\\Users\\moi\\.ssh\\known_hosts",
      accepted: "23/12/2026",
      help: "Acceptée le 23/12/2026, lue dans C:\\Users\\moi\\.ssh\\known_hosts.",
    },
  };
  s.connections.trial = { button: "Tester", busy: false, line: { before: "Connexion réussie en 0,4 s.", subject: "", after: "" }, failed: false };
};
// a new SFTP connection (design-ux, 47acd491, 5): the host key not checked yet, Nom from the host
LOT6["reglages-nouvelle-sftp"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "sftp"];
};
// an FTPS connection (mockup Reglages.dc.html, scene ftp): no port written, the view shows 21 by its encryption
// (dev-back, bec38ebc); a password kept (dots); `tls` and `anonymous` for the states of design-ux (5097d8e6) and of
// ftps-implicite-port
const reglagesFtp = (s, more) => {
  reglages(s);
  s.offeredKinds = ["smb", "sftp", "ftp"];
  s.connectionForms.c5 = {
    id: "c5",
    name: "ovh-perso",
    kind: "ftp",
    group: "Perso",
    remember: true,
    host: "ftp.cluster021.web.exemple.fr",
    user: "moiperso",
    anonymous: false,
    tls: "explicit",
    passive: true,
    start: "/www",
    keeps: { password: true, passphrase: false },
    ...more,
  };
  s.connections.trial = {
    button: "Tester",
    busy: false,
    line: { before: "Connexion réussie en 0,9 s · certificat valide jusqu’au 03/2027.", subject: "", after: "" },
    failed: false,
  };
};
LOT6["reglages-ftp"] = (s) => reglagesFtp(s, {});
// FTPS implicite, no port written: `:990` and the hint (ftps-implicite-port, rules 1 and 3)
LOT6["reglages-ftp-implicite"] = (s) => reglagesFtp(s, { tls: "implicit" });
// Aucun : FTP simple: `ftp://` and the warning in coral in the hint's place (design-ux, b)
LOT6["reglages-ftp-clair"] = (s) => reglagesFtp(s, { tls: "none" });
// « Anonyme »: no user in the address, no password lines (design-ux, a)
LOT6["reglages-ftp-anonyme"] = (s) => reglagesFtp(s, { anonymous: true, user: "", keeps: { password: false, passphrase: false } });
// a new FTP connection (design-ux, c)
LOT6["reglages-nouvelle-ftp"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "sftp", "ftp"];
};
// « Mon compte Windows » while Windows keeps another account's password for nas (owner, e91df7b6, A; no new drawing:
// a box with its help, in the form of ReglagesSmb)
LOT6["reglages-smb-oublier"] = (s) => {
  reglages(s);
  s.connectionForms.c6 = { ...s.connectionForms.c6, account: "windows", user: "", remember: false };
  s.serverKept = "NAS\\jdupont";
};
// « Tester » of an SMB share that Windows opened with another account (owner, e91df7b6, C): its line in pieces, the
// account and the share in Geist Mono (design-ux, 14:57Z)
LOT6["reglages-smb-tester-compte"] = (s) => {
  reglages(s);
  s.connections.trial = {
    button: "Tester",
    busy: false,
    line: { before: "Connexion réussie avec NAS\\jdupont : 2 312 éléments dans ", subject: "\\\\nas\\photos", after: "." },
    spans: [
      { text: "Connexion réussie avec ", mono: false },
      { text: "NAS\\jdupont", mono: true },
      { text: " : 2 312 éléments dans ", mono: false },
      { text: "\\\\nas\\photos", mono: true },
      { text: ".", mono: false },
    ],
    failed: false,
  };
};
// a password Windows keeps for NAS\jdupont: dots in ink, as in the mockup's scene smb (design-ux m-l, review-qa n1)
LOT6["reglages-smb-retenu"] = (s) => {
  reglages(s);
  s.connectionForms.c6 = { ...s.connectionForms.c6, windowsKeeps: true };
};
// S3 (PR 11; mockup Reglages.dc.html, scene nouvelle; the other lines as design-ux qitem-20261228112434-fd2a23d4)
const s3Saved = {
  id: "c4",
  name: "aws-perso",
  kind: "s3",
  group: "Perso",
  remember: true,
  start: "",
  service: "amazon",
  endpoint: "",
  region: "eu-west-3",
  pathStyle: false,
  bucket: "photos-famille",
  access: "profile",
  profile: "perso",
  accessKeyId: "",
  keeps: { password: false, passphrase: false, secretKey: false },
};
LOT6["reglages-nouvelle-s3"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "s3", "sftp", "ftp"];
};
LOT6["reglages-s3"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "s3", "sftp", "ftp"];
  s.connectionForms.c4 = s3Saved;
};
// a compatible service with keys, a secret key kept: its dots (design-ux 1 and 2)
LOT6["reglages-s3-compatible"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "s3", "sftp", "ftp"];
  s.connectionForms.c4 = {
    ...s3Saved,
    service: "compatible",
    endpoint: "https://s3.exemple.lan:9000",
    region: "garage",
    pathStyle: true,
    access: "keys",
    profile: "",
    accessKeyId: "EXEMPLEACCESSKEY0001",
    keeps: { password: false, passphrase: false, secretKey: true },
  };
};
// hold-s3.exe absent or mute: Rust's line in coral under the address (design-ux, composant S3, v0.9.12)
LOT6["reglages-s3-muet"] = (s) => {
  LOT6["reglages-s3"](s);
  const line = "Le composant S3 de Hold ne répond pas : réinstallez Hold pour le réparer.";
  s.connections.s3 = { state: "mute", card: null, line: null, short: line };
};
// Paramètres › « Anciens fichiers gardés »: the maquette rubriques-f4's scene anciens (two servers)
LOT6["reglages-anciens"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "sftp", "ftp"];
  const old = (id, name, replaced, at) => ({ id, name, replaced, at });
  s.keptOld = [
    {
      connection: "c1",
      name: "vps-prod",
      connectionGone: false,
      items: [
        old("1", ".nginx.conf.hold-3f9a-ancien", "sftp://vps-prod/etc/nginx/nginx.conf", "27/12/2026 à 10:31"),
        old("2", ".nginx.conf.hold-2c71-ancien", "sftp://vps-prod/etc/nginx/nginx.conf", "27/12/2026 à 10:18"),
        old("3", ".index.html.hold-a04e-ancien", "sftp://vps-prod/var/www/index.html", "26/12/2026 à 18:02"),
      ],
    },
    {
      connection: "c2",
      name: "ftp-photos",
      connectionGone: false,
      items: [old("4", ".album.json.hold-77d2-ancien", "ftps://ftp.exemple.fr/photos/2026/album.json", "20/12/2026 à 08:55")],
    },
  ];
  s.unsent = [];
};
// Paramètres › « Modifications non renvoyées »: the maquettes rubriques-f4 (non-renvoyees, -vide) and non-renvoyes-etats
const COPIES = "%LOCALAPPDATA%\\Hold\\Édition\\";
const edition = (id, file, modified, to, copy, more = {}) => ({
  kind: "edition",
  id,
  file,
  modified,
  to,
  copy: COPIES + copy,
  maybeSent: false,
  sending: false,
  connectionGone: false,
  copyMissing: false,
  text: "",
  ...more,
});
const unsentIn = (s, unsent) => {
  reglages(s);
  s.offeredKinds = ["smb", "sftp", "ftp"];
  s.keptOld = [];
  s.unsent = unsent;
};
LOT6["reglages-non-renvoyees"] = (s) =>
  unsentIn(s, [
    edition("u1", "nginx.conf", "26/12/2026 09:41", "sftp://vps-prod/etc/nginx/nginx.conf", "e7f2\\nginx.conf", { maybeSent: true }),
    edition("u2", "deploy.yml", "10:12", "sftp://deploy@vps-staging.exemple.fr/srv/app/.github/workflows/deploy.yml", "91ac\\deploy.yml"),
    {
      kind: "orphan",
      id: "u3",
      folder: COPIES + "5b0d",
      more: null,
      text: "",
      files: ["rapport-trimestriel-2026-T4.xlsx · modifié le 24/12/2026 à 17:03", "notes.txt · modifié le 24/12/2026 à 16:40"],
    },
  ]);
LOT6["reglages-non-renvoyees-vide"] = (s) => unsentIn(s, []);
LOT6["reglages-non-renvoyees-etats"] = (s) =>
  unsentIn(s, [
    edition("u1", "nginx.conf", "26/12/2026 09:41", "sftp://vps-prod/etc/nginx/nginx.conf", "e7f2\\nginx.conf", { sending: true }),
    edition("u2", "deploy.yml", "10:12", "/srv/app/.github/workflows/deploy.yml", "91ac\\deploy.yml", { connectionGone: true }),
    edition("u4", "site.conf", "25/12/2026 18:20", "sftp://vps-prod/etc/nginx/sites-available/site.conf", "3c7e\\site.conf", { copyMissing: true }),
  ]);
LOT6["reglages-type"] = reglages;
LOT6["reglages-nouvelle-smb"] = reglages;
// without any connection (owner, mockup connexions-vide): the type's step opens by itself (after « Annuler », the state
// `reglages-connexions-vide`). The four kinds offered, as in the mockup's captures (docs/mockups/sources-distantes/connexions-vide/captures)
LOT6["reglages-vide"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "s3", "sftp", "ftp"];
  s.connections = { ...s.connections, list: [], groups: [] };
  s.connectionForms = {};
};
// « Nouvelle connexion » under 760 px with the text enlarged (Ctrl =, Taille de l'interface 125 %): the fields scroll,
// the title, the bottom line and its buttons stay (spec, « Nouvelle connexion »)
LOT6["reglages-nouvelle-smb-720-agrandi"] = (s) => {
  reglages(s);
  s.theme.uiScale = 125;
};
// the bastions (docs/mockups/sources-distantes/bastions/index.html, its scenes; the field « Bastion », mockup
// `reglages-connexions`, #A.3.p): the field, « Ajouter un bastion », its test's questions, a bastion's page; each at 1280, 760 and 680 px. (mockup.cjs draws templates only: open that page)
LOT6["reglages-bastions"] = (s) => {
  reglages(s);
  s.offeredKinds = ["smb", "s3", "sftp", "ftp"];
  const conn = (id, name, group, address, via = null) => ({
    id,
    name,
    kind: address.startsWith("s3:") ? "s3" : "sftp",
    group,
    address,
    letter: null,
    inDrives: false,
    ftps: false,
    via,
  });
  s.connections = {
    ...s.connections,
    list: [
      conn("c1", "srv-interne", "Travail", "deploy@srv-interne.exemple.lan"),
      conn("c2", "srv-rapports", "Travail", "alice@srv-rapports.exemple.lan", "Bastion prod"),
      conn("c3", "vps-prod", "Travail", "deploy@vps-prod.exemple.fr"),
      conn("c4", "labo", "Perso", "labo"),
      conn("c5", "photos", "Perso", "s3://photos-exemple"),
    ],
    bastions: [
      { id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "key", usedBy: ["c2"] },
      { id: "b2", name: "Bastion test", address: "alice@198.51.100.7:2222", auth: "agent", usedBy: [] },
    ],
  };
  const form = (id, name, group, user, host) => ({
    id,
    name,
    kind: "sftp",
    group,
    remember: true,
    host,
    port: 0,
    user,
    start: "",
    auth: "agent",
    key: "",
  });
  s.connectionForms = {
    c1: form("c1", "srv-interne", "Travail", "deploy", "srv-interne.exemple.lan"),
    c2: { ...form("c2", "srv-rapports", "Travail", "alice", "srv-rapports.exemple.lan"), bastion: "b1" },
    c4: form("c4", "labo", "Perso", "", "labo"),
  };
  const hostKey = { key: null, help: "Vous la vérifierez à la première ouverture." };
  s.bastionForms = {
    b1: { id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "key", key: "~/.ssh/id_bastion", remember: true, hostKey },
    b2: { id: "b2", name: "Bastion test", address: "alice@198.51.100.7:2222", auth: "agent", key: "", remember: true, hostKey },
  };
  s.bastionDelete = { kind: "used", names: ["srv-rapports"] };
};
// Connexions' list with nested folders (mockup `reglages-connexions`, #A.3), at the plan's four sizes
LOT6["reglages-connexions"] = (s) => {
  LOT6["reglages-bastions"](s);
  const conn = (id, name, group, address, via = null) => ({
    ...s.connections.list[0],
    id,
    name,
    kind: address.startsWith("s3:") ? "s3" : "sftp",
    group,
    address,
    via,
  });
  s.connections.list = [
    conn("c1", "srv-interne", "Travail/Serveurs", "deploy@srv-interne.exemple.lan", "Bastion prod"),
    conn("c2", "srv-rapports", "Travail/Serveurs", "alice@srv-rapports.exemple.lan", "Bastion prod"),
    conn("c3", "vps-prod", "Travail/Serveurs", "deploy@vps-prod.exemple.fr"),
    conn("c6", "documents-prod", "Travail/Documents/Production", "s3://documents-prod"),
    conn("c7", "archives-prod", "Travail/Documents/Production", "s3://archives-prod"),
    conn("c8", "documents-recette", "Travail/Documents/Recette", "s3://documents-recette"),
    conn("c4", "labo", "Perso", "labo", "Bastion introuvable"),
    conn("c5", "photos", "Perso", "s3://photos-exemple"),
    // (names that leave less and less place: the bastion goes, then the kind, then the name is cut)
    conn("c9", "serveur-de-sauvegarde-des-documents-1", "Perso", "alice@sauvegarde.exemple.lan", "Bastion prod"),
    conn("c10", "serveur-de-sauvegarde-des-documents-de-recette-01", "Perso", "alice@sauvegarde.exemple.lan", "Bastion prod"),
    conn("c11", "serveur-de-sauvegarde-des-documents-de-recette-pour-alice-et-bob", "Perso", "alice@sauvegarde.exemple.lan", "Bastion prod"),
  ];
  s.connections.groups = [
    "Travail",
    "Travail/Serveurs",
    "Travail/Documents",
    "Travail/Documents/Production",
    "Travail/Documents/Recette",
    "Travail/Anciens",
    "Perso",
  ];
  s.connections.bastions[0].usedBy = ["c1", "c2", "c9", "c10", "c11"];
  s.connectionForms.c2.group = "Travail/Serveurs";
  s.folderRefusal = "Un dossier porte déjà ce nom.";
};
const folderMenu = ['[aria-label="Autres actions sur Travail / Documents / Production"]'];
const folderName = [folderMenu, ['[role="menuitem"] >> text="Renommer"']];
const connexionsScenes = {
  liste: { steps: [] },
  filtre: { steps: [['[placeholder="Nom, adresse, dossier ou bastion"]', "zzz"]] },
  fin: { scrollEnd: ".hold-conn-scroll" },
  page: { steps: [['[data-id="c2"]']] },
  menu: { steps: [folderMenu] },
  deplacer: { steps: [folderMenu, ['[role="menuitem"] >> text="Déplacer vers…"']] },
  nom: { steps: folderName },
  refus: { steps: [...folderName, ['[aria-label="Nom du dossier"]', "recette"], ['[aria-label="Nom du dossier"]', { press: "Enter" }]] },
};
for (const [name, settingsAct] of Object.entries(connexionsScenes))
  for (const size of [
    [1280, 800],
    [1000, 800],
    [760, 800],
    [720, 420],
  ])
    STATES.push({
      name: `reglages-connexions-${name}-${size.join("x")}`,
      state: "normal",
      ops6: "reglages-connexions",
      settingsSection: "Connexions",
      settingsAct,
      size,
    });
// without any connection, after « Annuler » on the type's step: the list, empty
for (const size of [
  [1280, 800],
  [1000, 800],
  [760, 800],
  [720, 420],
])
  STATES.push({
    name: `reglages-connexions-vide-${size.join("x")}`,
    state: "normal",
    ops6: "reglages-vide",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-actions .hold-conn-button:not([data-primary])" },
    size,
  });
// a connection's page, its two cards (mockup `reglages-connexions`, #A.3.p); « dossiers », the folders « Dossier » suggests
for (const [name, from, row, list] of [
  ["sftp", "reglages-sftp", "c1"],
  ["ftp", "reglages-ftp", "c5"],
  ["s3", "reglages-s3", "c4"],
  ["smb", "reglages-smb", "c6"],
  ["dossiers", "reglages-sftp", "c1", true],
])
  // (at 1280 × 800, a type's page is the state `reglages-<type>`)
  for (const size of [
    [1280, 800],
    [720, 420],
  ].slice(list ? 0 : 1))
    STATES.push({
      name: `reglages-fiche-${name}-${size.join("x")}`,
      state: "normal",
      ops6: from,
      settingsSection: "Connexions",
      settingsAct: { steps: [[`[data-id="${row}"]`], ...(list ? [['[role="combobox"][aria-label="Dossier"]']] : [])] },
      size,
    });
// (a bastion gone: Rust's line under « Bastion », tools/render/window.cjs)
LOT6["reglages-bastions-introuvable"] = (s) => {
  LOT6["reglages-bastions"](s);
  s.connections.list[2] = { ...s.connections.list[2], name: "srv-perdu", via: "Bastion introuvable" };
  s.connectionForms.c3 = { ...s.connectionForms.c1, id: "c3", name: "srv-perdu", host: "srv-perdu.exemple.lan", bastion: "b9" };
};
LOT6["reglages-bastions-vide"] = (s) => {
  LOT6["reglages-bastions"](s);
  s.connections.bastions = [];
};
LOT6["reglages-bastions-libre"] = (s) => {
  LOT6["reglages-bastions"](s);
  s.bastionDelete = { kind: "confirm", text: "Aucune connexion ne passe par lui. Sa phrase de passe retenue est effacée." };
};
LOT6["reglages-bastions-six"] = (s) => {
  LOT6["reglages-bastions"](s);
  for (const n of [3, 4, 5, 6]) {
    const b = { id: `b${n}`, name: `Bastion ${n}`, address: `alice@203.0.113.${n}`, auth: "agent" };
    // (the third leads to several connections)
    s.connections.bastions.push({ ...b, usedBy: n === 3 ? ["c1", "c3", "c4", "c5"] : [] });
    s.bastionForms[b.id] = { ...s.bastionForms.b2, ...b };
  }
};
const bastionScenes = () => {
  const busy = { button: "Test…", busy: true, line: null, failed: false };
  const line = (before) => ({ before, subject: "", after: "" });
  const question = (more) => ({
    warn: false,
    keys: [],
    note: null,
    field: false,
    refusal: null,
    remember: null,
    busy: null,
    cancel: "Annuler",
    cancelDefault: false,
    danger: false,
    ...more,
  });
  // (as Rust words them: crates/hold-core/tests/fixtures/bastions.json)
  const hostNew = question({
    kind: "hostNew",
    attempt: 1,
    title: "Première connexion au bastion Bastion client",
    text: line("Hold ne connaît pas encore ce serveur. Vérifiez que son empreinte est bien celle que donne son administrateur :"),
    keys: [
      { label: "Hôte", value: "203.0.113.20:22", coral: false, muted: false },
      { label: "Clé", value: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o", coral: false, muted: false },
    ],
    note: { before: "Faire confiance l'ajoute à ", subject: "C:\\Users\\Alice\\.ssh\\known_hosts", after: ", comme le fait ssh." },
    confirm: "Faire confiance et continuer",
  });
  const secret = question({
    kind: "secret",
    attempt: 2,
    title: "Se connecter au bastion Bastion client",
    text: { before: "Phrase de passe de ", subject: "id_client", after: " :" },
    note: line("Elle sert à ce test. Hold la retient si vous enregistrez le bastion avec « Retenir » coché."),
    field: true,
    confirm: "Continuer",
  });
  // (each scene starts from the list: srv-interne's page, or the bastions' tab)
  const c1 = ['[data-id="c1"]'];
  const tab = ["text=/^Bastions · /"];
  const via = '[role="combobox"][aria-label="Bastion"]';
  const typed = (text) => [via, text];
  const NEW = "alice@192.0.2.8";
  const dialog = ".hold-bast-dialog";
  const add = (key) => [
    tab,
    [".hold-bast-add"],
    [`${dialog} [aria-label="Nom"]`, "Bastion client"],
    [`${dialog} [aria-label="Adresse"]`, "alice@203.0.113.20"],
    ...(key ? [[`${dialog} >> text="Clé"`], [`${dialog} [aria-label="Clé"]`, "~/.ssh/id_client"]] : []),
  ];
  const testing = [...add(true), [`${dialog} >> text="Tester"`]];
  const asked = (question) => ({ bastionTrial: { trial: busy, question } });
  const b1 = ['.hold-bast [data-id="b1"]'];
  const scenes = {
    direct: { act: { steps: [c1] } },
    choisir: { act: { steps: [c1, [via]] } },
    creer: { act: { steps: [c1, typed(NEW)] } },
    cree: { act: { steps: [c1, typed(NEW), [via, { press: "Enter" }]] } },
    // (left with the text in it: « Tester » gives it the keyboard back)
    attente: { act: { steps: [c1, typed(NEW), ['.hold-conn-bar >> text="Tester"']] } },
    inconnu: { act: { steps: [c1, typed("rebond")] } },
    ajouter: { act: { steps: add(false) } },
    empreinte: { act: { steps: testing, connections: asked(hostNew) } },
    phrase: { act: { steps: testing, connections: asked(secret) } },
    joint: {
      act: {
        steps: testing,
        connections: {
          bastionTrial: { trial: { ...busy, button: "Tester", busy: false, line: line("Bastion joint, connexion acceptée.") }, question: null },
        },
      },
    },
    choisi: {
      act: {
        steps: [c1, [via], [".hold-combo-menu >> text=Bastion prod"]],
        connections: { trial: { button: "Tester", busy: false, line: line("Connexion réussie en 0,2 s."), failed: false } },
      },
    },
    echec: {
      act: {
        steps: [c1, [via], [".hold-combo-menu >> text=Bastion test"]],
        connections: {
          trial: {
            button: "Tester",
            busy: false,
            line: line("Le bastion Bastion test (198.51.100.7:2222) ne répond pas. Le serveur srv-interne n'a pas été essayé."),
            failed: true,
          },
        },
      },
    },
    gerer: { act: { steps: [tab, b1] } },
    supprimer: { act: { steps: [tab, b1, [".hold-conn-head >> text=Supprimer…"]] } },
    "supprimer-libre": {
      ops: "reglages-bastions-libre",
      act: { steps: [tab, ['.hold-bast [data-id="b2"]'], [".hold-conn-head >> text=Supprimer…"]] },
    },
    config: { act: { steps: [['[data-id="c4"]']] } },
    // (the drives' window asks for a new connection, `go`, over the test's question)
    "quitter-question": {
      act: {
        steps: [tab, ['.hold-bast [data-id="b2"]'], ['.hold-conn-page [aria-label="Nom"]', "Bastion essai"], ['.hold-conn-page >> text="Tester"']],
        connections: asked(hostNew),
        go: { seq: 1, to: { kind: "new" } },
      },
    },
    introuvable: { ops: "reglages-bastions-introuvable", act: { steps: [['[data-id="c3"]']] } },
    vide: { ops: "reglages-bastions-vide", act: { steps: [tab] } },
    liste: { act: { steps: [tab] } },
    six: { ops: "reglages-bastions-six", act: { steps: [tab] } },
  };
  return Object.entries(scenes).flatMap(([name, { ops = "reglages-bastions", act }]) =>
    [
      [1280, 800],
      [760, 800],
      [680, 800],
      [720, 420],
    ].map(([width, height]) => ({
      name: `reglages-bastions-${name}${width === 1280 ? "" : height === 800 ? `-${width}` : `-${width}x${height}`}`,
      state: "normal",
      ops6: ops,
      settingsSection: "Connexions",
      settingsAct: act,
      size: [width, height],
    })),
  );
};
STATES.push(...bastionScenes());
STATES.push(
  {
    name: "reglages-smb",
    state: "normal",
    ops6: "reglages-smb",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c6"]', fill: ['[aria-label="Mot de passe"]', "motdepasse"] },
    mockup: { file: "sources-distantes/Reglages.dc.html", props: { scene: "smb" }, themes: true },
  },
  {
    name: "reglages-sftp",
    state: "normal",
    ops6: "reglages-sftp",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c1"]' },
    mockup: { file: "sources-distantes/Reglages.dc.html", props: { scene: "sftp" }, themes: true },
  },
  {
    name: "reglages-nouvelle-sftp",
    state: "normal",
    ops6: "reglages-nouvelle-sftp",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-new", key: "2", fill: ['[aria-label="Adresse"]', "sftp://deploy@vps-prod.exemple.fr/var/www"] },
  },
  {
    name: "reglages-ftp",
    state: "normal",
    ops6: "reglages-ftp",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c5"]' },
    mockup: { file: "sources-distantes/Reglages.dc.html", props: { scene: "ftp" }, themes: true },
  },
  ...["implicite", "clair", "anonyme"].map((v) => ({
    name: `reglages-ftp-${v}`,
    state: "normal",
    ops6: `reglages-ftp-${v}`,
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c5"]' },
  })),
  {
    name: "reglages-nouvelle-ftp",
    state: "normal",
    ops6: "reglages-nouvelle-ftp",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-new", key: "3", fill: ['[aria-label="Adresse"]', "ftps://moiperso@ftp.cluster021.web.exemple.fr/www"] },
  },
  {
    name: "reglages-nouvelle-s3",
    state: "normal",
    ops6: "reglages-nouvelle-s3",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-new", key: "2", fill: ['[aria-label="Adresse"]', "s3://photos-famille"] },
    mockup: { file: "sources-distantes/Reglages.dc.html", props: { scene: "nouvelle" }, themes: true },
  },
  { name: "reglages-s3", state: "normal", ops6: "reglages-s3", settingsSection: "Connexions", settingsAct: { click: '[data-id="c4"]' } },
  { name: "reglages-anciens", state: "normal", ops6: "reglages-anciens", settingsSection: "Anciens fichiers gardés" },
  { name: "reglages-non-renvoyees", state: "normal", ops6: "reglages-non-renvoyees", settingsSection: "Modifications non renvoyées" },
  { name: "reglages-non-renvoyees-vide", state: "normal", ops6: "reglages-non-renvoyees-vide", settingsSection: "Modifications non renvoyées" },
  { name: "reglages-non-renvoyees-etats", state: "normal", ops6: "reglages-non-renvoyees-etats", settingsSection: "Modifications non renvoyées" },
  {
    name: "reglages-s3-compatible",
    state: "normal",
    ops6: "reglages-s3-compatible",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c4"]' },
  },
  { name: "reglages-s3-muet", state: "normal", ops6: "reglages-s3-muet", settingsSection: "Connexions", settingsAct: { click: '[data-id="c4"]' } },
  {
    name: "reglages-type",
    state: "normal",
    ops6: "reglages-type",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-new" },
    mockup: { file: "sources-distantes/Reglages.dc.html", props: { scene: "type" }, themes: true },
  },
  { name: "reglages-vide", state: "normal", ops6: "reglages-vide", settingsSection: "Connexions" },
  // under 760 px of height: the form scrolls, its bottom line stays (spec)
  {
    name: "reglages-smb-1180x720",
    state: "normal",
    ops6: "reglages-smb",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c6"]' },
    size: [1180, 720],
  },
  {
    name: "reglages-smb-retenu",
    state: "normal",
    ops6: "reglages-smb-retenu",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c6"]' },
    mockup: { file: "sources-distantes/Reglages.dc.html", props: { scene: "smb" }, themes: true },
  },
  {
    name: "reglages-smb-tester-compte",
    state: "normal",
    ops6: "reglages-smb-tester-compte",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c6"]' },
  },
  {
    name: "reglages-smb-oublier",
    state: "normal",
    ops6: "reglages-smb-oublier",
    settingsSection: "Connexions",
    settingsAct: { click: '[data-id="c6"]' },
  },
  // (no mockup draws a new SMB connection: NouvelleSmb.dc.html is « alternative non retenue »; the form is ReglagesSmb's
  // with « Nom » before « Groupe », design-ux qitem-20261227012431-ba2ca17b)
  {
    name: "reglages-nouvelle-smb",
    state: "normal",
    ops6: "reglages-nouvelle-smb",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-new", key: "1", fill: ['[aria-label="Adresse"]', "\\\\nas\\photos"] },
  },
  {
    name: "reglages-nouvelle-smb-720-agrandi",
    state: "normal",
    ops6: "reglages-nouvelle-smb-720-agrandi",
    settingsSection: "Connexions",
    settingsAct: { click: ".hold-conn-new", key: "1", fill: ['[aria-label="Adresse"]', "\\\\nas\\photos"] },
    size: [1180, 720],
  },
);

// Copies with a limit and the check on (no mockup draws it: the field takes the limit, Rétablir is active)
LOT6["copies-limitee"] = (s) => {
  s.settings.values.copies = { speedLimit: 20, verify: true };
  s.settings.notDefault.copies = 2;
};
STATES.push({ name: "parametres-copies-limitee", state: "normal", ops6: "copies-limitee", settingsSection: "Copies" });

// À propos (mockup a-propos/index.html, a page of its own that mockup.cjs does not draw)
for (const [scene, update] of [
  ["a-propos", { state: "upToDate" }],
  ["a-propos-prete", { state: "ready", version: "9.9.9" }],
]) {
  LOT6[scene] = (s) => {
    s.update = update;
  };
  STATES.push({ name: `parametres-${scene}`, state: "normal", ops6: scene, settingsSection: "À propos" });
}

// Taille de l'interface (decision of the owner, 2026-12-24: 100 to 200 %, the whole window and Settings): the render
// zooms as the webview does (window.cjs); no mockup draws it
LOT6["echelle-100"] = (s) => {
  s.theme.uiScale = 100;
};
LOT6["echelle-150"] = (s) => {
  s.theme.uiScale = 150;
  s.settings.values.display.uiScale = 150;
};
STATES.push(
  ...["echelle-100", "echelle-150"].map((scene) => ({ name: `fichiers-${scene}`, state: "normal", ops6: scene })),
  // a search's results tab, whose grid has its Dossier column
  { name: "resultats-echelle-150", state: "normal", ops6: "echelle-150", ops5: "fin", split: true, whole: true },
  // the Settings window at the same scale, on its Affichage section
  ...["echelle-100", "echelle-150"].map((scene) => ({ name: `parametres-${scene}`, state: "normal", ops6: scene, settingsSection: "Affichage" })),
  // 200 % on a 1536 px wide screen: 768 px CSS, under #36's 800 px, where « Paramètres » must stay (review-qa's F1)
  { name: "parametres-echelle-200-etroite", state: "normal", ops6: "echelle-200", settingsSection: "Affichage", size: [1536, 1280] },
);
LOT6["echelle-200"] = (s) => {
  s.theme.uiScale = 200;
  s.settings.values.display.uiScale = 200;
};

// Favoris with one favourite, as a first use leaves it (review-qa's P1: the dark palette of this window, against
// favoris.png)
LOT6["favoris-un"] = (s) => {
  s.settings.favorites = [{ at: [0], name: "Projets", path: "D:\\Projets", missing: false, items: null }];
};
STATES.push({ name: "parametres-favoris-un", state: "normal", ops6: "favoris-un", settingsSection: "Favoris" });

// Lot 6 PR 7, the columns of Détails (affichage.png, spec « Affichage »). The rows' Attr. letters, as the listing would
// give them: L read-only, C hidden, S system, A archive; none for `..` and for most folders
const LETTERS = ["A", "", "A", "LA", "", "A", "CA", "A", "", "LCSA"];
const attributesOf = (row, i) => [...row.slice(0, 7), row[4] === "up" ? "" : LETTERS[i % LETTERS.length], row[8] ?? null];
// Ext. not shown: Hold gives the whole name in Nom and an empty Ext.
const nameWhole = (row) => [row[1] ? `${row[0]}.${row[1]}` : row[0], "", ...row.slice(2)];
LOT6["colonnes-attributs"] = (s) => {
  s.settings.values.display.columns = ["name", "ext", "size", "modified", "attributes"].map((id) => ({ id, width: null }));
  return { row: attributesOf };
};
// another order, Ext. hidden, Taille pulled wider (a width kept in `display.columns`)
LOT6["colonnes-ordre"] = (s) => {
  s.settings.values.display.columns = [
    { id: "name", width: null },
    { id: "modified", width: null },
    { id: "size", width: 120 },
    { id: "attributes", width: null },
  ];
  return { row: (row, i) => attributesOf(nameWhole(row), i) };
};
STATES.push(
  { name: "fichiers-colonnes-attributs", state: "normal", ops6: "colonnes-attributs" },
  { name: "fichiers-colonnes-ordre", state: "normal", ops6: "colonnes-ordre", split: true },
  // Affichage › Colonnes as the mockup draws it (Attributs not shown, the default), then with the order changed
  { name: "parametres-colonnes", state: "normal", ops6: "echelle-100", settingsSection: "Affichage" },
  { name: "parametres-colonnes-ordre", state: "normal", ops6: "colonnes-ordre", settingsSection: "Affichage" },
);

// Couleurs des fichiers (PR 8): four rules on, rows coloured as Hold gives them (the 9th cell, the first rule that
// takes the entry; masks take files, the attribute files and folders), `fileColors` in the snapshot
const COLOR_RULES = [
  { name: "Documents", masks: "*.md *.pdf *.txt", color: "#5f9ec9" },
  { name: "Images et vidéos", masks: "*.jpg *.png *.mp4", color: "#d0779f" },
  { name: "Données", masks: "*.json *.yaml *.toml *.sql", color: "#c9a24a" },
  { name: "Fichiers cachés", attribute: "hidden", color: "#8a847c" },
];
const ruleOf = (row) => {
  if (row[4] === "up") return null;
  const at = COLOR_RULES.findIndex((r) =>
    r.attribute ? (row[6] & 1) !== 0 : row[1] !== "" && r.masks.split(" ").some((m) => m.slice(2).toLowerCase() === row[1].toLowerCase()),
  );
  return at < 0 ? null : at;
};
LOT6.couleurs = (s) => {
  s.settings.values.display.colorRules = { enabled: true, rules: COLOR_RULES };
  s.fileColors = COLOR_RULES.map((r) => r.color);
  return { row: (row) => [...row.slice(0, 8), ruleOf(row)] };
};
STATES.push(
  { name: "fichiers-couleurs", state: "normal", ops6: "couleurs", marked: ["README.md"] },
  {
    name: "parametres-couleurs",
    state: "normal",
    ops6: "couleurs",
    settingsSection: "Affichage",
    settingsAct: { click: '[role="option"] >> nth=0' },
  },
  {
    name: "parametres-couleur-dialogue",
    state: "normal",
    ops6: "couleurs",
    settingsSection: "Affichage",
    settingsAct: { click: '[role="option"] >> nth=1', key: "Enter" },
  },
);

module.exports = { scenario, STATES, THUMBS, thumbOf, LOT3, LOT4, LOT5, LOT6 };

// 0.8.1, narrow (docs/specs/2026-12-24-hold-0.8.1-etroit-design.md): Paramètres at 760 and 680 CSS px, the files
// window and its F bar at 683, 720 and 1080
STATES.push(
  ...[760, 683, 680].flatMap((w) =>
    ["Général", "Affichage", "Copies"].map((section) => ({
      name: `etroit-parametres-${section
        .normalize("NFD")
        .replace(/[\u0300-\u036f]/g, "")
        .toLowerCase()}-${w}`,
      state: "normal",
      settingsSection: section,
      size: [w, 800],
    })),
  ),
  ...[683, 720, 1080].map((w) => ({ name: `etroit-fichiers-${w}`, state: "normal", size: [w, 560] })),
  ...[683, 930, 929, 845].map((w) => ({ name: `etroit-volets-${w}`, state: "normal", split: true, size: [w, 560] })),
  ...[683, 1154, 885].map((w) => ({ name: `etroit-resultats-${w}`, state: "normal", split: true, ops5: "fin", size: [w, 560] })),
  // the height (Q3): the files window at 683 × 384 (F bar and status lines folded) and 683 × 520 (F bar folded);
  // Paramètres at 683 × 384, its head scrolling with the page
  ...[384, 520].map((h) => ({ name: `bas-volets-683x${h}`, state: "normal", split: true, size: [683, h] })),
  { name: "bas-parametres-general-683x384", state: "normal", settingsSection: "Général", size: [683, 384] },
  { name: "bas-parametres-affichage-683x384", state: "normal", settingsSection: "Affichage", size: [683, 384] },
);
// Raccourcis clavier (PR 10): the real lines Rust sends with the window open (apps/hold/src/settings/keys.fixture.json:
// 130 lines, 4 changes), each scene as its mockup draws it
const KEYS = require("../../apps/hold/src/settings/keys.fixture.json");
const keysScene = (more) => (s) => {
  s.settings.keys = structuredClone(KEYS.keys);
  s.settings.notDefault.keys = KEYS.keys.changes;
  s.settings.notes = [];
  if (more) more(s);
};
const SWAP_CELL = '.hold-keys-row[data-action="swapPanes"] .hold-keys-cell >> nth=0';
const KEY_SCENES = {
  raccourcis: [keysScene(), undefined],
  saisie: [keysScene(), { click: SWAP_CELL }],
  conflit: [keysScene((s) => (s.keyTry = KEYS.tryTaken)), { click: SWAP_CELL, press: ["Alt+ArrowDown"] }],
  reservee: [keysScene((s) => (s.keyTry = KEYS.tryWin)), { click: SWAP_CELL, press: ["Meta+KeyE"] }],
  notes: [keysScene((s) => (s.settings.notes = structuredClone(KEYS.notes))), undefined],
  grisees: [keysScene(), { click: '.hold-keys-pill >> text="Fenêtre et outils"' }],
  schema: [keysScene(), { click: '[role="radio"] >> text="Explorateur"' }],
  vide: [keysScene(), { fill: [".hold-keys-search input", "ctrl alt y"] }],
  filtre: [keysScene(), { click: ".hold-keys-bykey", press: ["F5"] }],
};
for (const [scene, [ops, act]] of Object.entries(KEY_SCENES)) {
  LOT6[`keys-${scene}`] = ops;
  STATES.push({
    name: `parametres-${scene}`,
    state: "normal",
    ops6: `keys-${scene}`,
    settingsSection: "Raccourcis clavier",
    settingsAct: act,
    mockup: { file: "lot-6/Parametres.dc.html", props: { scene }, themes: true },
  });
}

// The import's dialog on a Total Commander wincmd.ini (the import from Total Commander withdrawn on 25/12: Hold
// still knows the file and refuses it as a keymap, Importer greyed); « Importer… » picks it (`openPath`)
LOT6["keys-wincmd"] = keysScene((s) => {
  s.openPath = "C:\\Users\\moi\\AppData\\Roaming\\GHISLER\\wincmd.ini";
  s.settings.keys.preview = { state: "totalCommander", path: s.openPath };
});
STATES.push({
  name: "parametres-wincmd",
  state: "normal",
  ops6: "keys-wincmd",
  settingsSection: "Raccourcis clavier",
  settingsAct: { click: '.hold-keys-head-button >> text="Importer…"' },
});

// 0.8.1, Raccourcis narrow (spec « Raccourcis clavier », under 1040) and low (« Raccourcis s'ouvre défilé jusqu'à sa
// recherche »), next to the mockups etroit/Raccourcis760, Raccourcis680, Conflit680 and Raccourcis683x384
for (const [name, scene, size] of [
  ["etroit-raccourcis-760", "raccourcis", [760, 800]],
  ["etroit-raccourcis-680", "raccourcis", [680, 800]],
  ["etroit-raccourcis-960", "raccourcis", [960, 800]],
  ["etroit-conflit-680", "conflit", [680, 1200]],
  ["bas-raccourcis-683x384", "raccourcis", [683, 384]],
]) {
  const [, act] = KEY_SCENES[scene];
  STATES.push({ name, state: "normal", ops6: `keys-${scene}`, settingsSection: "Raccourcis clavier", settingsAct: act, size });
}

// 0.8.1, review-qa C2: « Dans »'s list open in Recherche avancée, in a high window (as before the branch), at
// 1180 x 560 and in a low window (683 x 384, the dialog scrolls and the list makes it scroll further)
for (const size of [
  [1180, 760],
  [1180, 560],
  [683, 384],
]) {
  STATES.push({ name: `bas-avanceeliste-${size[0]}x${size[1]}`, state: "normal", split: true, ops5: "avanceeliste", whole: true, size });
}

// 0.8.1, review-qa C1: Paramètres' dialogs in a low window (Rétablir on Général, the scheme of Raccourcis clavier),
// never more than the room under the title bar less 32 px, their list scrolling, their buttons in view. Rétablir on
// Volets et onglets, its 6 settings changed, is the tallest: taller than the room, its list scrolls
LOT6["retablir-volets"] = (s) => {
  const v = s.settings.values;
  const d = s.settings.defaults;
  v.panes.newTabView = d.panes.newTabView === "icons" ? "details" : "icons";
  v.panes.newTabSort = { by: d.panes.newTabSort.by === "modified" ? "name" : "modified", desc: !d.panes.newTabSort.desc };
  v.panes.newTabPath = d.panes.newTabPath === "home" ? "same" : "home";
  v.panes.newTabAt = d.panes.newTabAt === "end" ? "afterActive" : "end";
  v.functionBar = !d.functionBar;
  v.letters = d.letters === "quickJump" ? "quickFilter" : "quickJump";
  s.settings.notDefault.panes = 6;
};
for (const size of [
  [1180, 800],
  [683, 384],
]) {
  STATES.push({
    name: `bas-retablir-volets-${size[0]}x${size[1]}`,
    state: "normal",
    ops6: "retablir-volets",
    settingsSection: "Volets et onglets",
    settingsAct: SETTINGS_ACT.retablir,
    size,
  });
}
STATES.push(
  {
    name: "bas-retablir-683x384",
    state: "normal",
    ops6: "retablir",
    settingsSection: "Général",
    settingsAct: SETTINGS_ACT.retablir,
    size: [683, 384],
  },
  {
    name: "bas-schema-683x384",
    state: "normal",
    ops6: "keys-schema",
    settingsSection: "Raccourcis clavier",
    settingsAct: KEY_SCENES.schema[1],
    size: [683, 384],
  },
);

// 0.8.1, review-qa C4: the files window at 683 x 384, the status line at the right of the command line, a command
// typed: short (the line cut by its end), long (gone), and none (the line whole, for the size of its place)
for (const typed of ["vide", "court", "moyen", "long", "tres", "cache"]) {
  STATES.push({ name: `bas-saisie-${typed}-683x384`, state: "normal", split: true, size: [683, 384] });
}

// 0.8.1, review-qa C6: Paramètres at its least width (960) and Taille de l'interface at 200 %, 480 px CSS: Thème and
// Volets no longer fit either, each goes whole in a column (not 3 + 1); Affichage's Taille, which fits, stays in a row
STATES.push(
  { name: "etroit-parametres-general-960-200", state: "normal", ops6: "echelle-200", settingsSection: "Général", size: [960, 1000] },
  { name: "etroit-parametres-affichage-960-200", state: "normal", ops6: "echelle-200", settingsSection: "Affichage", size: [960, 1000] },
);

// 0.8.1, review-qa C8: Couleurs's rule dialog in a low window (one body scrolling, its bar styled) and as before
for (const size of [
  [683, 384],
  [1180, 800],
]) {
  STATES.push({
    name: `bas-couleur-dialogue-${size[0]}x${size[1]}`,
    state: "normal",
    ops6: "couleurs",
    settingsSection: "Affichage",
    settingsAct: { click: '[role="option"] >> nth=1', key: "Enter" },
    size,
  });
}

// 0.8.1, review-qa C9: the same dialog between 560 and 600 px of height, and a rule « Par attribut » under another
// one (its shadow warning makes the form taller)
LOT6["couleurs-attribut"] = (s) => {
  const out = LOT6.couleurs(s);
  s.settings.values.display.colorRules.rules = [...COLOR_RULES, { name: "Fichiers système", attribute: "system", color: "#7fa36b" }];
  return out;
};
for (const size of [
  [1180, 560],
  [1180, 600],
]) {
  STATES.push({
    name: `bas-couleur-dialogue-${size[0]}x${size[1]}`,
    state: "normal",
    ops6: "couleurs",
    settingsSection: "Affichage",
    settingsAct: { click: '[role="option"] >> nth=1', key: "Enter" },
    size,
  });
}
for (const size of [
  [1180, 560],
  [1180, 800],
  [683, 384],
]) {
  STATES.push({
    name: `bas-couleur-attribut-${size[0]}x${size[1]}`,
    state: "normal",
    ops6: "couleurs-attribut",
    settingsSection: "Affichage",
    settingsAct: { click: '[role="option"] >> nth=4', key: "Enter" },
    size,
  });
}
// the same, scrolled to the end of the body: the whole preview is within reach
for (const [rule, ops6, nth] of [
  ["dialogue", "couleurs", 1],
  ["attribut", "couleurs-attribut", 4],
]) {
  for (const size of [
    [1180, 560],
    [683, 384],
  ]) {
    STATES.push({
      name: `bas-couleur-${rule}-fin-${size[0]}x${size[1]}`,
      state: "normal",
      ops6,
      settingsSection: "Affichage",
      settingsAct: { click: `[role="option"] >> nth=${nth}`, key: "Enter", scrollEnd: ".hold-set-dialog-body" },
      size,
    });
  }
}

// ---- The settings not saved (docs/mockups/non-enregistre/, 1280 × 800): the amber banner above the others ----
const SAVED_PATH = "C:\\Users\\moi\\AppData\\Roaming\\Hold\\settings.json";
const NOT_SAVED = {
  "disque-plein": { kind: "diskFull", code: 112, message: "There is not enough space on the disk. (os error 112)", path: SAVED_PATH },
  autre: { kind: "other", code: 1392, message: "The file or directory is corrupted and unreadable. (os error 1392)", path: SAVED_PATH },
};
for (const [scene, failure] of Object.entries(NOT_SAVED)) {
  LOT6[`non-enregistre-${scene}`] = (s) => {
    s.settings.notSaved = failure;
  };
}
// with the file set aside at launch too: the two banners, this one first
LOT6["non-enregistre-mis-de-cote"] = (s) => {
  s.settings.notSaved = NOT_SAVED["disque-plein"];
  s.settings.file = { state: "setAside", backup: "C:\\Users\\moi\\AppData\\Roaming\\Hold\\settings.json.bad-20261224" };
};
/** The mockup's change: the hidden files masked, just now, with Annuler. */
const HIDDEN_MASKED = { change: { key: "showHidden", value: false }, seq: 1, undoable: true, undone: false };
STATES.push(
  // the mockup's scenes: Affichage, a change not saved yet
  ...Object.keys(NOT_SAVED).map((scene) => ({
    name: `non-enregistre-${scene}`,
    state: "normal",
    ops6: `non-enregistre-${scene}`,
    settingsSection: "Affichage",
    settingsAct: { last: HIDDEN_MASKED },
  })),
  // no recent change: the bottom line's rest, the tick gone
  { name: "non-enregistre-repos", state: "normal", ops6: "non-enregistre-disque-plein", settingsSection: "Affichage" },
  { name: "non-enregistre-mis-de-cote", state: "normal", ops6: "non-enregistre-mis-de-cote", settingsSection: "Général" },
  {
    name: "non-enregistre-disque-plein-683x384",
    state: "normal",
    ops6: "non-enregistre-disque-plein",
    settingsSection: "Affichage",
    settingsAct: { last: HIDDEN_MASKED },
    size: [683, 384],
  },
);
// Owner's decision A (2026-12-24): Paramètres › Ligne de commande hidden, the files window has no command line (the
// panes take its height; under 480 px the status lines stay); with letters « Va dans la ligne de commande », Volets et
// onglets says where letters go
LOT6["ligne-cachee"] = (s) => {
  s.settings.values.commandLine.visible = false;
  s.settings.values.letters = "commandLine";
  s.letters = "commandLine";
};
LOT6["ligne-lettres"] = (s) => {
  s.settings.values.letters = "commandLine";
  s.letters = "commandLine";
};
for (const [suffix, ops6] of [
  ["affichee", "ligne-lettres"],
  ["cachee", "ligne-cachee"],
]) {
  STATES.push(
    { name: `ligne-${suffix}`, state: "normal", ops6, split: true },
    { name: `ligne-${suffix}-683x384`, state: "normal", ops6, split: true, size: [683, 384] },
    { name: `ligne-${suffix}-parametres`, state: "normal", ops6, settingsSection: "Volets et onglets" },
  );
}

// ---- Every banner in a narrow window (C1 of review-qa, 3420577): the buttons go under the text, as the 0.8.1 rule says ----
// two notes on Général: settings written by hand that Hold could not read
LOT6["notes-general"] = (s) => {
  s.settings.notes = [
    { topic: "general", kind: "unread", text: "theme: unknown variant `sepia`, expected one of `berth`, `system`, `light`, `dark`" },
    { topic: "general", kind: "unread", text: "startup.tabs: invalid type: integer `2`, expected a string" },
  ];
};
for (const size of [
  [680, 800],
  [683, 384],
]) {
  STATES.push(
    ...[
      ["non-enregistre", "non-enregistre-disque-plein", "Affichage", { last: HIDDEN_MASKED }],
      ["non-enregistre-mis-de-cote", "non-enregistre-mis-de-cote", "Général"],
      ["casse", "casse", "Général"],
      ["notes-general", "notes-general", "Général"],
      ["keys-notes", "keys-notes", "Raccourcis clavier"],
    ].map(([scene, ops6, settingsSection, settingsAct]) => ({
      name: `etroit-${scene}-${size[0]}x${size[1]}`,
      state: "normal",
      ops6,
      settingsSection,
      settingsAct,
      size,
    })),
  );
}

// ---- Lot 6, PR 3 rests (review-qa on 5af7bc5): M2, m1, m3 ----
// M2: the title bar's menu, opened by a right click on its background
STATES.push({ name: "menu-barre-titre", state: "normal" });
// m1: without Berth, « Comme Windows » and Corail are the defaults shown: Rétablir lists only Volets
LOT6["retablir-sans-berth"] = (s) => {
  s.settings.berth = null;
  s.settings.values.theme = "system";
  s.settings.values.accent = "coral";
  s.settings.values.startup.panes = s.settings.defaults.startup.panes === "two" ? "one" : "two";
  s.settings.notDefault.general = 1;
};
STATES.push({
  name: "retablir-sans-berth",
  state: "normal",
  ops6: "retablir-sans-berth",
  settingsSection: "Général",
  settingsAct: { click: ".hold-set-reset" },
});
// m3: WSL without a distribution, none installed; then « ubuntu » written by hand for Ubuntu
LOT6["wsl-introuvable"] = (s) => {
  s.settings.values.commandLine.terminal = { host: "wt", shell: "wsl", distro: null };
  s.settings.terminals = { wt: true, pwsh: true, distros: [] };
};
LOT6["wsl-casse"] = (s) => {
  s.settings.values.commandLine.terminal = { host: "wt", shell: "wsl", distro: "ubuntu" };
  s.settings.terminals = { wt: true, pwsh: true, distros: ["Ubuntu"] };
};
for (const scene of ["wsl-introuvable", "wsl-casse"]) {
  STATES.push({
    name: `commande-${scene}`,
    state: "normal",
    ops6: scene,
    settingsSection: "Ligne de commande",
    settingsAct: { click: 'button[aria-label="Shell"]' },
  });
}

// ---- The « Agents » panel (docs/mockups/agents), beside its captures ----

/** The panel in every state, as Rust gives it (crates/hold-core/tests/fixtures/agents.json). */
const AGENTS = JSON.parse(fs.readFileSync(path.join(root, "crates/hold-core/tests/fixtures/agents.json"), "utf8"));
let agentOp = 0;
/** When the lines that ended ended, as the fixture has it. */
const ENDED_AT = 1797780780000;
/** What a line does, without where: `Déplacer 12 fichiers`, `Renommer a en b`. */
const actionOf = (title) => (title.startsWith("Renommer ") ? title.replace(" → ", " en ") : title.split(" → ")[0]);
/** The kind Rust gives an operation of this title (`AgentOpKind`). */
const KINDS = [
  ["Supprimer définitivement ", "deletePermanently"],
  ["Copier ", "copy"],
  ["Déplacer ", "move"],
  ["Dupliquer ", "duplicate"],
  ["Mettre ", "recycle"],
  ["Renommer ", "rename"],
  ["Créer le dossier ", "newFolder"],
  ["Créer le fichier ", "newFile"],
  ["Extraire ", "extract"],
  ["Compresser ", "compress"],
  ["Tester ", "check"],
  ["Annuler", "undo"],
];
const kindOf = (title) => {
  const found = KINDS.find(([start]) => title.startsWith(start));
  if (!found) throw new Error(`no kind for the agent operation « ${title} »`);
  return found[1];
};
/** A line of the panel. */
const op = (state, title, status, detail, more = {}) => ({
  id: ++agentOp,
  kind: kindOf(title),
  title,
  titleTip: title,
  action: actionOf(title),
  actionTip: actionOf(title),
  // (where it works: the folder the detail names, « dans D:\\Factures »)
  from: /^(?:dans|depuis) ([^,]+)/.exec(detail)?.[1] ?? null,
  to: title.includes(" → ") && !title.startsWith("Renommer ") ? title.split(" → ")[1] : null,
  endedAt: ["done", "undone", "stopped", "refused", "errors"].includes(state) ? ENDED_AT : null,
  state,
  status,
  percent: null,
  detail,
  detailTip: detail,
  errors: [],
  errorsMore: 0,
  canUndo: false,
  canShow: true,
  ...more,
});
const asks = (title, detail) => op("approval", title, "attend votre réponse", detail, { canShow: false });
const moving = () =>
  op("running", "Déplacer 12 fichiers → D:\\Factures", `62${NBSP}%`, "184 Mo/s · encore 0:41", {
    percent: 62,
    from: "D:\\Téléchargements",
  });
const undoable = { canUndo: true };
const renamed = () => op("done", "Renommer scan.pdf → facture-12.pdf", "", "dans D:\\Factures", undoable);
/** codex, gone. */
const codex = () => ({
  name: "codex",
  client: "codex-mcp-client",
  harness: "codex",
  nth: null,
  display: "Codex",
  connected: false,
  ops: [
    op("done", "Compresser photos-noel → photos-noel.zip", "", "dans E:\\Sauvegarde, 214 Mo", undoable),
    op("done", "Créer le dossier 2026-12", "", "dans E:\\Sauvegarde", undoable),
  ],
});
/** The panel with claude-code's `ops`, then `others`. */
function agentsView(ops, others = []) {
  const agents = [
    { name: "claude-code", client: "claude-code", harness: "claude", nth: null, display: "Claude Code", connected: true, ops },
    ...others,
  ];
  const all = agents.flatMap((a) => a.ops);
  const asking = all.filter((o) => o.state === "approval" || o.state === "asking").length;
  const running = all.filter((o) => o.state === "running" || o.state === "waiting").length;
  return { agents, asking, running, label: "Agents", approval: null };
}
const usual = (n = 3) => [asks(`Supprimer définitivement ${n} éléments`, "dans D:\\Factures\\2019"), moving(), renamed()];
/** Paths as long, and as odd, as they come. */
const DELETED = [
  "D:\\Factures\\2019\\janvier\\facture-001.pdf",
  "D:\\Factures\\2019\\janvier\\facture-002.pdf",
  "D:\\Factures\\2019\\janvier\\facture-003 (copie).pdf",
  "D:\\Factures\\2019\\Fournisseurs\\Imprimerie des Trois Ponts\\Devis et bons de commande\\Relances\\Devis signé du 14 mars, version corrigée après appel.pdf",
  "D:\\Factures\\2019\\fevrier\\facture-011.pdf",
  "D:\\Factures\\2019\\\u2067צילום\u2069\\\u2067חשבון\u2069.\u2068exe\u2069",
  "D:\\Factures\\2019\\fevrier\\facture[U+202E]fdp.exe",
  "D:\\Factures\\2019\\mars\\releve.xlsx",
  "\\\\nas\\commun\\Comptabilité\\Exercices clos\\2019\\Justificatifs scannés\\Déplacements\\Notes de frais, premier semestre\\taxi-gare-de-lyon-2019-03-28.jpg",
  ...Array.from({ length: 91 }, (_, i) => `D:\\Factures\\2019\\avril\\facture-${String(i + 24).padStart(3, "0")}.pdf`),
];
/** The window that asks for `items` to be deleted, by `agent`. */
const asked = (s, title, items, agent = "claude-code") => {
  s.agents = agentsView([asks(title, "dans D:\\Factures"), moving(), renamed()], [codex()]);
  s.agents.agents[0].name = agent;
  const op = s.agents.agents[0].ops[0].id;
  s.agents.approval = { op, agent, title, items: items.slice(0, 12), more: Math.max(0, items.length - 12) };
  s.ops.question = { kind: "delete", op, count: items.length, items };
  s.ops.askedBy = agent;
};
const file = (path) => ({ path, folder: false });
const folder = (path) => ({ path, folder: true });
/** Each scene sets the snapshot's agents, and the question on screen. */
const AGENT_SCENES = {
  repos: (s) => (s.agents = agentsView([renamed()], [codex()])),
  travail: (s) => (s.agents = agentsView([moving()])),
  // (two agents at work: « 2 en cours », docs/mockups/agents-visuel)
  deuxtravail: (s) =>
    (s.agents = agentsView(
      [moving()],
      [
        {
          ...codex(),
          connected: true,
          ops: [op("waiting", "Copier 48 fichiers → E:\\Sauvegarde", "attend son tour", "depuis D:\\photos", { canShow: false })],
        },
      ],
    )),
  question: (s) => (s.agents = agentsView(usual(), [codex()])),
  // (a permanent deletion done keeps its path whole, a long one cut at its start: spec agents-visuel l. 16)
  supprime: (s) =>
    (s.agents = agentsView(
      [
        op("done", "Supprimer définitivement 3 éléments", "", "dans D:\\Archives\\Clients\\Imprimerie des Trois Ponts\\2019\\essai-qa2"),
        op("refused", "Supprimer définitivement 12 éléments", "refusé", "dans D:\\Factures\\2019"),
        renamed(),
      ],
      [codex()],
    )),
  vide: (s) => (s.agents = agentsView([])),
  lignes: (s) => (s.agents = AGENTS.conflict.agents),
  long: (s) =>
    (s.agents = agentsView([
      ...usual(),
      op(
        "done",
        "Déplacer « Compte rendu de la réuni…version finale.docx » → D:\\Projets\\…\\Comptes rendus",
        "",
        "depuis C:\\Users\\moi\\…\\Téléchargements",
        undoable,
      ),
      ...Array.from({ length: 12 }, renamed),
    ])),
  suppression: (s) => {
    const items = DELETED.map((path, i) => (i === 4 ? folder("D:\\Factures\\2019\\fevrier") : file(path)));
    asked(s, "Supprimer définitivement 100 éléments", items);
  },
  suppressionun: (s) => asked(s, "Supprimer définitivement releve.xlsx", [file("D:\\Factures\\2019\\mars\\releve.xlsx")]),
  suppressiondossier: (s) => asked(s, "Supprimer définitivement le dossier 2019", [folder("D:\\Factures\\2019")]),
  // a name of 64 characters without a space, one of an item too
  suppressionnom: (s) => {
    const name = `${"releve".repeat(20)}.xlsx`;
    asked(
      s,
      `Supprimer définitivement ${name.slice(0, 24)}…${name.slice(-15)}`,
      [file(`D:\\Factures\\${name}`)],
      "agent-de-facturation-".repeat(4).slice(0, 64),
    );
  },
  conflit: (s) => {
    s.agents = AGENTS.conflict.agents;
    s.ops = AGENTS.conflict.ops;
  },
  place: (s) => {
    s.agents = AGENTS.conflict.agents;
    const question = { kind: "room", op: 11, text: `Il faut 12,4${NBSP}Go sur E: ; 3,1${NBSP}Go sont libres.` };
    s.ops = { ...AGENTS.conflict.ops, question };
  },
  tout: (s) => {
    s.agents = agentsView(usual());
    s.update = UPDATES.prete;
    s.ops.indicator = { percent: 62, percentText: `62${NBSP}%`, time: "0:41", more: "+2", label: "Copies en cours" };
  },
};
for (const [name, set] of Object.entries(AGENT_SCENES)) {
  LOT6[`agents-${name}`] = (s) => {
    s.ops = structuredClone(s.ops);
    set(s);
    // (each agent as Rust names it, where a scene gives its name only)
    for (const a of s.agents?.agents ?? []) {
      a.client ??= a.name;
      a.harness ??= a.client === "claude-code" ? "claude" : a.client === "codex" ? "codex" : null;
      a.nth ??= null;
      a.display ??= { claude: "Claude Code", codex: "Codex" }[a.harness] ?? a.client;
    }
    // (the lines that ended, ended 2 minutes ago, as the mockup dates them)
    return { now: ENDED_AT + 2 * 60_000 };
  };
  for (const size of [
    [1180, 760],
    [720, 420],
    [683, 384],
  ]) {
    // (`barre`: the title bar alone, the panel closed)
    for (const barre of ["repos", "travail", "deuxtravail", "question", "tout"].includes(name) ? ["", "barre-"] : [""]) {
      STATES.push({ name: `agents-${barre}${name}-${size[0]}x${size[1]}`, state: "normal", split: true, ops6: `agents-${name}`, size });
    }
  }
}
STATES.push(
  { name: "agents-clavier-1180x760", state: "normal", split: true, ops6: "agents-question", size: [1180, 760] },
  { name: "agents-reglage-1180x760", state: "normal", ops6: "agents-repos", settingsSection: "Général", size: [1180, 760] },
  { name: "agents-reglage-683x384", state: "normal", ops6: "agents-repos", settingsSection: "Général", size: [683, 384] },
);
// (under 560 px of height the section scrolls in .hold-set-scroll, not in its form: 0.8.1)
STATES.at(-1).settingsAct = { scrollEnd: ".hold-set-scroll" };

// Barre latérale, PR 5: Paramètres › Barre latérale (mockup barre-laterale, « Les réglages »), at rest and with Récents checked
LOT6["barre-recents"] = (s) => {
  s.settings.values.sidebar.sections = s.settings.values.sidebar.sections.map((x) => (x.id === "recents" ? { ...x, shown: true } : x));
};
STATES.push(
  { name: "parametres-barre", state: "normal", settingsSection: "Barre latérale" },
  { name: "parametres-barre-recents", state: "normal", ops6: "barre-recents", settingsSection: "Barre latérale" },
);

// ---- Barre latérale, PR 4: the bar in the window (mockup barre-laterale, its cases but Connexions and Les réglages) ----
// The other states draw the window without it (window.cjs), as their mockups do; these draw it with the mockup's data:
// its favourites, Windows' folders and drives, the favourite berth lit (the active pane's folder).

const CAMILLE = "C:\\Users\\camille";
/** A favourite of the bar, as `Snapshot.favorites` gives it. */
const barFav = (name, path, items = null) => ({
  name,
  accel: null,
  path,
  drive: path && /^[A-Z]:/.test(path) ? path.slice(0, 2) : null,
  tip: path ?? `${name} : ${items.length} favoris`,
  panes: [],
  items,
  unfolded: false,
});
/** A drive of the bar: the mockup's room and use. */
const barDrive = (root, name, room, total, used, kind = "disk") => ({
  root,
  name,
  free: room && `${sz(room)} libres sur ${sz(total)}`,
  kind,
  used,
  current: root === "D:\\",
});
/** The mockup's sidebar, by default: Favoris, Dossiers and Lecteurs. */
function bar(s, settings = {}, more = {}) {
  s.favorites = [
    barFav("berth", "D:\\Projets\\berth"),
    barFav("Factures 2026", "D:\\Factures\\2026"),
    barFav("Photos", null, [barFav("Clé USB", "E:\\Photos"), barFav("Images", `${CAMILLE}\\Images`)]),
    barFav("Médias du partage", "Z:\\Médias"),
  ];
  s.drives = [
    barDrive("C:\\", "Windows (C:)", "84,2 Go", "476,0 Go", 0.82),
    barDrive("D:\\", "Données (D:)", "612 Go", "1,0 To", 0.39),
    barDrive("E:\\", "Clé USB (E:)", "21,4 Go", "32,0 Go", 0.32, "usb"),
    barDrive("Z:\\", "partage (Z:)", "3,1 To", "4,0 To", 0.22, "net"),
    barDrive("\\\\wsl.localhost\\Ubuntu", "Ubuntu", null, null, 0, "wsl"),
  ];
  s.sidebar = {
    settings: { ...structuredClone(fixture.sidebar.settings), ...settings },
    connectionsFolded: [],
    folders: [
      { id: "desktop", name: "Bureau", path: `${CAMILLE}\\Bureau` },
      { id: "documents", name: "Documents", path: `${CAMILLE}\\Documents` },
      { id: "downloads", name: "Téléchargements", path: `${CAMILLE}\\Téléchargements` },
    ],
    recents: [],
    lit: "favorite:0",
    ...more,
  };
}
const shownOnly = (...ids) => fixture.sidebar.settings.sections.map((x) => ({ ...x, shown: ids.includes(x.id) }));
const BARRE = {
  barre: (s) => bar(s),
  barreMasquee: (s) => bar(s, { visible: false }),
  barreLecteurs: (s) => bar(s, { width: 200, sections: shownOnly("drives") }, { lit: "drive:D:\\" }),
  barreDroite: (s) => bar(s, { side: "right", driveSpace: "number" }),
  barreUnVolet: (s) => bar(s),
  barreEtroite: (s) => bar(s),
  // no favourite, Récents checked and still empty (a first launch)
  barreVide: (s) => {
    bar(s, { sections: shownOnly("favorites", "folders", "drives", "recents") }, { lit: "folder:documents" });
    s.favorites = [];
  },
  barreSansSection: (s) => bar(s, { sections: shownOnly() }, { lit: null }),
  // sources distantes, PR 6: Connexions checked, the mockup's three connections, the active pane on vps-prod (lit)
  barreConnexions: (s) => withConnections(s),
  barreConnexionsUnVolet: (s) => withConnections(s, false),
  barreConnexionsEtroite: (s) => withConnections(s),
  // none saved yet: « Aucune connexion. « + » en crée une. » (design-ux, 2026-12-27)
  barreConnexionsVide: (s) => withConnections(s, true, []),
  // what the owner sees today, SMB alone offered (decision 69): « photos » lit, its share in the active pane; « films »
  // with a letter Windows has not given yet, « SMB · Z: » (review-qa, PR 6 M1)
  barreConnexionsSmb: (s) => {
    const conn = (id, name, address, letter) => ({ id, name, kind: "smb", group: null, address, letter, inDrives: false, ftps: false, via: null });
    const sections = [...shownOnly("favorites", "folders", "drives"), { id: "connections", shown: true, folded: false }];
    bar(s, { sections }, { lit: "connection:c1" });
    s.offeredKinds = ["smb"];
    s.connections.list = [conn("c1", "photos", "\\\\nas\\photos", null), conn("c2", "films", "\\\\nas\\films", "Z:")];
  },
};
/** The bar with Connexions checked (`sections` as Rust gives them once a kind is offered), the right pane on vps-prod. */
function withConnections(s, remote = true, list = null) {
  const conn = (id, name, kind, address) => ({
    id,
    name,
    kind,
    group: null,
    address,
    letter: null,
    inDrives: false,
    ftps: kind === "ftp",
    via: null,
  });
  const sections = [...shownOnly("favorites", "folders", "drives"), { id: "connections", shown: true, folded: false }];
  bar(s, { sections }, { lit: list === null && remote ? "connection:c1" : "favorite:0" });
  s.offeredKinds = ["smb", "sftp", "ftp", "s3"];
  s.connections.list = list ?? [
    conn("c1", "vps-prod", "sftp", "deploy@vps-prod.exemple.fr"),
    conn("c2", "photos-famille", "s3", "photos-famille · eu-west-3"),
    conn("c3", "ovh-perso", "ftp", "moiperso@ftp.cluster021.web.exemple.fr"),
  ];
  if (remote && list === null) {
    const keep = s.connections.list;
    LOT3.distant(s);
    s.connections.list = keep;
    s.activePane = s.panes.length - 1;
  }
}
for (const name of Object.keys(BARRE)) {
  // (the mockup's stage: 1180 × 760, the narrow windows 720 px wide)
  const narrow = name.endsWith("Etroite");
  const one = name.endsWith("UnVolet");
  STATES.push({ name, state: "normal", split: !one, barre: name, size: [narrow ? 720 : 1180, 760] });
}
module.exports.BARRE = BARRE;
// ---- Lot 8: Ctrl M, the multi-rename (docs/mockups/lot-8, « Renommage multiple » and « Renommage refusé ») ----

/** Six photos of Christmas, their names as the mockup gives them under `mask`. */
const RENAMED = ["4821", "4822", "4825", "4830", "4831", "4840"];
/** The window over the panes, its lines as Rust sends them by slices (window.cjs `multi_rename_lines`). */
function renaming(s, refused) {
  const day = (i) => (i === 5 ? "25" : "24");
  const mask = {
    name: refused ? "[P] [A]-[M]-[J]" : "[P] [A]-[M]-[J] [C]",
    ext: "[E]",
    find: "",
    replace: "",
    caseSensitive: false,
    regex: false,
    casing: "same",
    start: 1,
    step: 1,
    digits: 2,
  };
  const lines = RENAMED.map((n, i) => ({
    from: `IMG_${n}.jpg`,
    to: refused ? "Noël 2026-12-24.jpg" : `Noël 2026-12-${day(i)} ${String(i + 1).padStart(2, "0")}.jpg`,
    refusal: refused ? "Un autre fichier recevrait ce nom." : null,
    changes: true,
  }));
  s.multiRename = {
    id: 1,
    version: 3,
    mask,
    title: "Renommer 6 fichiers",
    count: lines.length,
    refused: refused ? 5 : 0,
    summary: refused ? "5 noms refusés : rien ne sera renommé tant qu’il en reste." : "6 fichiers changeront de nom. Ctrl Z défait le tout.",
    button: "Renommer 6 fichiers",
    canRename: !refused,
  };
  s.renameLines = lines;
}
LOT6.renommage = (s) => renaming(s, false);
LOT6["renommage-refuse"] = (s) => renaming(s, true);
for (const name of ["renommage", "renommage-refuse"])
  for (const size of [
    [1180, 760],
    [720, 420],
  ])
    STATES.push({ name: `${name}-${size[0]}x${size[1]}`, state: "normal", split: true, ops6: name, size });

// ---- Lot 8, PR 13: the copies Hold stopped in the middle of (docs/mockups/lot-8/index.html, « Reprendre une copie coupée ») ----
const CUT_NOTE = "Hold s’est arrêté pendant ces copies. Rien n’est perdu : ce qui est copié reste, et rien ne repart sans vous.";
const CUT = [
  {
    id: 1,
    title: "1\u00a0248 fichiers → E:\\Sauvegarde\\Photos",
    status: "coupée",
    percent: 65,
    detail: "812 sur 1\u00a0248 fichiers · coupée le 25/12 à 10:58",
    missing: null,
    resumeOff: null,
    refused: null,
  },
  {
    id: 2,
    title: "Déplacer 3 éléments → F:\\Archives",
    status: "coupée",
    percent: 33,
    detail: "1 sur 3 éléments · coupée le 25/12 à 10:58",
    missing: "F: n’est pas branché : branchez-le pour reprendre.",
    resumeOff: "F: n’est pas branché",
    refused: null,
  },
];
LOT6.reprise = (s) => {
  s.ops = OPS("open", { header: "Copies coupées · 2", cards: [], waiting: [], waitingButton: null, cut: CUT, cutNote: CUT_NOTE });
};
// the first one resumed: an ordinary card again, the other still waits for its disk
LOT6["reprise-encours"] = (s) => {
  s.ops = OPS("open", {
    header: "Copies coupées · 1",
    cards: [{ ...card(1, CUT[0].title, "running", 68, "68 %", "184 Mo/s · encore 0:41") }],
    waiting: [],
    waitingButton: null,
    cut: [CUT[1]],
    cutNote: CUT_NOTE,
  });
};
// « Reprendre » refused, E: gone meanwhile: the card back, saying why (decisions 138 and 140)
LOT6["reprise-refusee"] = (s) => {
  const why = "E:\\Sauvegarde\\Photos est introuvable : rien n’a été repris, la copie reste coupée.";
  s.ops = OPS("open", {
    header: "Copies coupées · 2",
    cards: [],
    waiting: [],
    waitingButton: null,
    cut: [{ ...CUT[0], refused: why }, CUT[1]],
    cutNote: CUT_NOTE,
  });
};
// tucked away with only cut copies left: « 1 coupée », no bar filled, no time (decision 140)
LOT6["reprise-reduite"] = (s) => {
  s.ops = OPS("minimized", {
    header: "Copies coupées · 1",
    cards: [],
    waiting: [],
    waitingButton: null,
    cut: [CUT[1]],
    cutNote: CUT_NOTE,
    indicator: { percent: 0, percentText: "1 coupée", time: null, more: null, label: "Copies coupées · 1" },
  });
};
for (const name of ["reprise", "reprise-encours", "reprise-refusee", "reprise-reduite"])
  for (const size of [
    [1180, 760],
    [720, 760],
  ])
    STATES.push({ name: `${name}-${size[0]}`, state: "normal", split: true, ops6: name, size });
// ---- Lot 8: Ctrl Maj U, « Utilisation du disque » (docs/mockups/lot-8, scene « Utilisation du disque ») ----
// The view as `disk_usage_view` writes it (crates/hold-core/src/state/disk_usage.rs): sizes in bytes, the map in 0..1.

const MiB = 1024 * 1024;
const GiB = 1024 * MiB;
/** berth as the left pane lists it (its folders and files), with sizes of the mockup's order; files counted roughly. */
const USAGE = {
  name: "berth",
  items: [
    {
      name: "apps",
      items: [
        {
          name: "hold",
          items: [
            { name: "target", size: 0.95 * GiB },
            { name: "src", size: 0.16 * GiB },
          ],
        },
        {
          name: "berth",
          items: [
            { name: "target", size: 0.17 * GiB },
            { name: "src", size: 0.05 * GiB },
          ],
        },
      ],
    },
    {
      name: "packages",
      items: [
        { name: ".pnpm", size: 588 * MiB },
        { name: "@tauri-apps", size: 21 * MiB },
        { name: "typescript", size: 9 * MiB },
      ],
    },
    {
      name: "crates",
      items: [
        { name: "hold-core", size: 200 * MiB },
        { name: "hold-win", size: 37 * MiB },
      ],
    },
    { name: "docs", size: 18 * MiB },
    { name: "tools", size: 3.2 * MiB },
    { name: ".github", size: 0.05 * MiB },
    { name: "Cargo.lock", file: true, size: 123 * 1024 },
    { name: "pnpm-lock.yaml", file: true, size: 151_859 },
    { name: "AGENTS.md", file: true, size: 24 * 1024 },
    { name: "CHANGELOG.md", file: true, size: 11_162 },
    { name: "README.md", file: true, size: 10_138 },
    { name: "package.json", file: true, size: 818 },
    { name: "Cargo.toml", file: true, size: 260 },
  ],
};
const usageSize = (n) => Math.round(n.size ?? n.items.reduce((sum, x) => sum + usageSize(x), 0));
const usageFiles = (n) => (n.items ? n.items.reduce((sum, x) => sum + usageFiles(x), 0) : n.file ? 1 : Math.max(3, Math.round(n.size / 190000)));
const usageFolders = (n) => (n.items ? n.items.reduce((sum, x) => sum + (x.file ? 0 : 1) + usageFolders(x), 0) : 0);
/** Squarify in the unit square, as the core does (the mockup's, in 0..1). */
function usageSquarify(weights) {
  const out = [];
  const total = weights.reduce((sum, v) => sum + v, 0);
  let [x, y, w, h] = [0, 0, 1, 1];
  let rest = weights.map((v, i) => ({ i, a: v / total }));
  while (rest.length) {
    const short = Math.min(w, h);
    let row = [rest[0]];
    let worst = Infinity;
    for (let k = 1; k <= rest.length; k++) {
      const r = rest.slice(0, k);
      const sum = r.reduce((t, it) => t + it.a, 0);
      const wr = Math.max(...r.map((it) => Math.max((short * short * it.a) / (sum * sum), (sum * sum) / (short * short * it.a))));
      if (wr > worst) break;
      worst = wr;
      row = r;
    }
    const sum = row.reduce((t, it) => t + it.a, 0);
    const thick = sum / short;
    let off = 0;
    for (const it of row) {
      const len = it.a / thick;
      out.push(w >= h ? { i: it.i, x, y: y + off, w: thick, h: len } : { i: it.i, x: x + off, y, w: len, h: thick });
      off += len;
    }
    if (w >= h) [x, w] = [x + thick, w - thick];
    else [y, h] = [y + thick, h - thick];
    rest = rest.slice(row.length);
  }
  return out;
}
/**
 * The measure of `node`, seen at `path`.
 * @param node - A folder of USAGE.
 * @param path - Its path.
 * @param more - The fields a scene changes.
 * @returns The `DiskUsageView`.
 */
function usageView(node, path, more = {}) {
  const total = usageSize(node);
  const lines = node.items
    .map((it) => ({ name: it.name, size: usageSize(it), files: usageFiles(it), dir: !it.file }))
    .sort((a, b) => b.size - a.size || a.name.localeCompare(b.name));
  const big = lines.filter((l) => l.size / total >= 0.004).length;
  const rest = lines.slice(big).reduce((sum, l) => sum + l.size, 0);
  const weights = [...lines.slice(0, big).map((l) => l.size), ...(rest > 0 ? [rest] : [])];
  const cells = usageSquarify(weights).map((c) => ({
    row: c.i < big ? c.i : null,
    rest: c.i < big ? 0 : lines.length - big,
    x: c.x,
    y: c.y,
    w: c.w,
    h: c.h,
  }));
  return {
    path,
    running: false,
    filesSoFar: usageFiles(node),
    total,
    files: usageFiles(node),
    folders: usageFolders(node),
    rows: lines.map((l) => ({ ...l, share: total ? l.size / total : 0 })),
    cells,
    cursor: 0,
    keys: false,
    canGoUp: false,
    unreadable: 0,
    onlineOnly: 0,
    say: "",
    stopped: false,
    gone: false,
    ...more,
  };
}
const BERTH = "D:\\Projets\\berth";
/** The measure in the right pane, Ctrl Maj U pressed on `..` of the left one: berth itself (decision 72). */
function measured(s, view) {
  Object.assign(s.panes[0].tab, { cursor: 0, cursorName: ".." });
  s.diskUsage = view;
}
LOT6.mesure = (s) => measured(s, usageView(USAGE, BERTH));
// Tab: the keyboard in the measure, its cursor on packages
LOT6["mesure-menu"] = LOT6.mesure;
LOT6["mesure-introuvable"] = (s) =>
  measured(s, usageView(USAGE, BERTH, { keys: true, say: "« apps » est introuvable : supprimé, déplacé ou renommé depuis la mesure." }));
LOT6["mesure-clavier"] = (s) => measured(s, usageView(USAGE, BERTH, { keys: true, cursor: 1 }));
// the walk goes on: only the measured folder's entries, those finished so far (decisions 75, 78)
LOT6["mesure-encours"] = (s) => {
  const seen = { ...USAGE, items: USAGE.items.filter((it) => !["apps", "packages"].includes(it.name)) };
  measured(s, usageView(seen, BERTH, { running: true, filesSoFar: 4200, files: 4200, folders: 0 }));
};
// into apps, stopped, with what it could not count
LOT6["mesure-dossier"] = (s) =>
  measured(s, usageView(USAGE.items[0], `${BERTH}\\apps`, { canGoUp: true, stopped: true, unreadable: 3, onlineOnly: 12 }));
// « Chercher les doublons » in the measure (lot 8, PR 21; mockup scenes 15, 19, 20): dev-rust3's three states, as Rust writes them
const DUPS = JSON.parse(fs.readFileSync(path.join(root, "crates/hold-core/tests/fixtures/duplicates.json"), "utf8"));
for (const [name, state] of [
  ["doublons", "found"],
  ["doublons-lecture", "reading"],
  ["doublons-aucun", "none"],
])
  LOT6[name] = (s) => {
    measured(s, usageView(USAGE, BERTH));
    // (searched in the folder the measure shows)
    const dups = DUPS[state];
    s.duplicates = { ...dups, path: BERTH, noneText: dups.noneText.replace(dups.path, BERTH) };
  };
for (const name of [
  "mesure",
  "mesure-menu",
  "mesure-introuvable",
  "mesure-clavier",
  "mesure-encours",
  "mesure-dossier",
  "doublons",
  "doublons-lecture",
  "doublons-aucun",
])
  for (const size of [
    [1180, 760],
    [720, 760],
  ])
    STATES.push({ name: `${name}-${size[0]}`, state: "normal", split: true, ops6: name, size });
// ---- Lot 8: « Comparer les dossiers » (docs/mockups/lot-8, variant B, « Comparer (B) » and « Comparer, asymétrique ») ----

/** The mockup's two folders (`SYNC`): a name, its left and right sides, its starting sign. */
const COMPARED = [
  ["", "statuts-2027.pdf", ["412 Ko", "22/12/2026 10:14"], null, "right"],
  ["", "budget-2027.xlsx", ["58,2 Ko", "24/12/2026 16:40"], ["51,9 Ko", "02/12/2026 09:12"], "right"],
  ["", "membres.csv", ["12,8 Ko", "20/12/2026 08:03"], ["12,8 Ko", "20/12/2026 08:03"], "equal"],
  ["", "logo.svg", ["9,1 Ko", "10/11/2026 14:00"], ["9,4 Ko", "10/11/2026 14:00"], "differs"],
  ["", "compte-rendu-novembre.docx", ["31,0 Ko", "28/11/2026 19:22"], ["33,6 Ko", "15/12/2026 21:05"], "left"],
  ["", "brouillon-ag.docx", null, ["18,4 Ko", "01/12/2026 18:20"], "left"],
  ["Photos", "assemblee-01.jpg", ["3,8 Mo", "14/12/2026 15:31"], null, "right"],
  ["Photos", "assemblee-02.jpg", ["4,1 Mo", "14/12/2026 15:33"], null, "right"],
  ["Photos", "affiche.png", null, ["1,2 Mo", "18/12/2026 11:47"], "left"],
  ["Photos", "repas.jpg", ["2,9 Mo", "02/10/2026 12:10"], ["2,9 Mo", "02/10/2026 12:10"], "equal"],
];
/** The window over the panes, its lines as Rust sends them by slices (window.cjs `compare_lines`); `asym`: « Asymétrique » checked. */
function comparing(s, asym) {
  const lines = COMPARED.map(([folder, name, l, r, sign], index) => {
    const base = asym && !l ? "bin" : sign;
    const held = asym && base === "left";
    return {
      index,
      folder,
      left: l && { name, dir: false, size: l[0], date: l[1] },
      right: r && { name, dir: false, size: r[0], date: r[1] },
      base,
      way: base,
      held,
      why: null,
      fixed: base === "equal",
    };
  });
  const shown = lines.filter((x) => x.base !== "equal");
  const count = (sign) => lines.filter((x) => x.base === sign).length;
  s.compare = {
    id: 1,
    version: 2,
    left: "D:\\Documents\\Association",
    right: "E:\\Sauvegarde\\Association",
    options: { subfolders: true, contents: false, ignoreDate: false, asymmetric: asym },
    filters: { right: true, left: true, differs: true, equal: false, bin: true, bothSides: true, oneSide: true },
    counts: { right: count("right"), left: count("left"), differs: count("differs"), equal: count("equal"), bin: count("bin") },
    shown: shown.length,
    note: asym
      ? "4 copies vers la droite (8,3 Mo), aucune vers la gauche (asymétrique). 2 à la corbeille, à droite (1,2 Mo). 1 à choisir (≠) : un clic donne un sens."
      : "4 copies vers la droite (8,3 Mo), 3 vers la gauche (1,3 Mo). 1 à choisir (≠) : un clic donne un sens. Rien n’est supprimé.",
    busy: null,
    canSync: true,
    alert: null,
    end: { stopped: false, unreadable: 0, linksNotEntered: 0, tooDeep: 0 },
    endNote: null,
    said: null,
    confirm: null,
    info: [],
    download: null,
  };
  s.compareLines = shown;
}
/** The right side on S3 (#82): its address, no synchronisation, what to know of its dates; `more`: over the view. */
function comparingServer(s, more = {}) {
  comparing(s, false);
  Object.assign(s.compare, {
    right: "s3://sauvegardes/association",
    note: "4 à copier vers la droite (8,3 Mo), 3 vers la gauche (1,3 Mo). 1 différent (≠). Vers un serveur, pas de synchronisation : « Marquer dans les volets », puis F5.",
    canSync: false,
    info: ["sauvegardes (S3) : la date comparée est celle du fichier, pas celle de l’envoi."],
    ...more,
  });
}
/** « Synchroniser… » over the window in « Asymétrique » (decision 59, mockup `confirmHtml`): the left greyed, two to the bin. */
function confirming(s) {
  comparing(s, true);
  s.compare.confirm = {
    toRight: { label: "Copier vers la droite : 4 fichiers, 8,3 Mo", extra: null, on: true, enabled: true },
    toLeft: { label: "Copier vers la gauche : aucun fichier", extra: "Asymétrique : la gauche ne change pas.", on: false, enabled: false },
    bin: {
      label: "Envoyer à la corbeille, à droite : 2 fichiers, 1,2 Mo",
      extra: "Ils n’existent qu’à droite. Ctrl Z les rend.",
      on: true,
      enabled: true,
    },
    binPaths: ["E:\\Sauvegarde\\Association\\brouillon-ag.docx", "E:\\Sauvegarde\\Association\\Photos\\affiche.png"],
    notes: [],
    checking: false,
    button: "Synchroniser et supprimer 2 fichiers",
    canGo: true,
  };
}
LOT6.comparer = (s) => comparing(s, false);
LOT6["comparer-asymetrique"] = (s) => comparing(s, true);
LOT6["comparer-confirmation"] = confirming;
LOT6["comparer-distant"] = (s) => comparingServer(s);
LOT6["comparer-distant-lecture"] = (s) =>
  comparingServer(s, { busy: "Comparaison… 1 240 fichiers lus · dates lues sur sauvegardes : 318 sur 1 204", end: null });
/** « Par contenu » checked: what it would download from the server, asked first. */
const ASKING = {
  options: { subfolders: true, contents: true, ignoreDate: false, asymmetric: false },
  busy: "Noms et tailles lus. En attente de votre accord pour le contenu.",
  end: null,
  download: {
    lead: "Pour comparer le contenu, Hold télécharge depuis sauvegardes les fichiers de même taille des deux côtés :",
    amount: "2 fichiers, 2,9 Mo.",
    warning: "Ils sont lus puis jetés : rien n’est gardé sur ce PC. Le fournisseur S3 peut facturer ce transfert.",
    button: "Télécharger 2,9 Mo et comparer",
  },
};
LOT6["comparer-distant-contenu"] = (s) => comparingServer(s, ASKING);
const COMPARE_STATES = ["comparer", "comparer-asymetrique", "comparer-confirmation"];
for (const name of [...COMPARE_STATES, "comparer-distant", "comparer-distant-lecture", "comparer-distant-contenu"])
  for (const size of [
    [1180, 760],
    [720, 420],
  ])
    STATES.push({ name: `${name}-${size[0]}x${size[1]}`, state: "normal", split: true, ops6: name, size });

// La palette de commandes (Ctrl K, docs/mockups/palette), as Rust writes it (crates/hold-core/tests/fixtures/palette.json);
// what is typed in it is window.cjs's
const PALETTE = require("../../crates/hold-core/tests/fixtures/palette.json").palette;
const PALETTES = { palette: "", "palette-recherche": "volet", "palette-impossible": "doubl", "palette-rien": "imprimer", "palette-etroite": "copi" };
module.exports.PALETTES = PALETTES;
for (const name of Object.keys(PALETTES)) {
  LOT6[name] = (s) => (s.palette = PALETTE);
  const size = name === "palette-etroite" ? [683, 760] : [1180, 760];
  STATES.push({ name, state: "normal", split: true, marked: ["Cargo.lock", "Cargo.toml", "CHANGELOG.md"], ops6: name, size });
}

// The toolbar of the shortcuts and its windows (docs/mockups/raccourcis, A)
const shortcut = (at, more) => ({ at, kind: "program", name: "", does: "", off: "", action: null, missing: false, icon: null, ...more });
const own = (at, action, name) => shortcut(at, { kind: "function", action, name, does: "Fonction de Hold" });
const SHORTCUTS = [
  own(0, "multiRename", "Renommage multiple"),
  own(1, "compress", "Compresser la sélection"),
  own(2, "compareFolders", "Comparer les dossiers"),
  own(3, "diskUsage", "Utilisation du disque"),
  shortcut(4, { kind: "separator" }),
  shortcut(5, { name: "Éditeur", does: "Ouvre le dossier du volet actif", icon: "t:exe:16" }),
  shortcut(6, { name: "Fusion", does: "Ouvre les dossiers des deux volets", off: "Il faut deux volets", icon: "t:exe:16" }),
  shortcut(7, { name: "Dessin", does: "Ouvre l’élément sous le curseur", off: "Programme introuvable", missing: true }),
];
const EDITOR = { name: "Éditeur", program: "C:\\Outils\\editeur.exe", give: "folder" };
const FUNCTIONS = PALETTE.lines.map(({ action, label, category }) => ({ action, label, category, there: action === "diskUsage" }));
const formOf = (program, at = null) => ({ kind: "form", id: 1, at, before: null, program, functions: at === null ? FUNCTIONS : [] });
const RACCOURCIS = {
  raccourcis: {},
  "raccourcis-noms": { names: true },
  "raccourcis-vide": { items: [] },
  "raccourcis-etroite": { names: true },
  "raccourcis-menu": {},
  "raccourcis-ajouter": { window: formOf(EDITOR) },
  "raccourcis-fonction": { window: formOf(null) },
  "raccourcis-ligne": { window: formOf({ ...EDITOR, give: "own", line: "-d {dossier}" }, 5) },
  "raccourcis-disparu": { window: { kind: "missing", id: 1, at: 7, name: "Dessin", program: "C:\\Outils\\dessin.exe" } },
};
for (const [name, more] of Object.entries(RACCOURCIS)) {
  LOT6[name] = (s) => (s.shortcuts = { ...s.shortcuts, shown: true, items: SHORTCUTS, ...more });
  STATES.push({ name, state: "normal", split: name !== "raccourcis", ops6: name, size: name === "raccourcis-etroite" ? [620, 560] : [1180, 760] });
}

// lot 8: Ctrl Maj F5, « Créer un lien », as Rust writes it (crates/hold-core/tests/fixtures/link.json): the junction
// and the hard link greyed with their reason; « lien » with every name free, « lien-refuse » with a name taken
const LINK = require("../../crates/hold-core/tests/fixtures/link.json").link;
function linking(s, refused) {
  s.link = refused
    ? LINK
    : {
        ...LINK,
        lines: LINK.lines.map((line) => ({ ...line, refusal: "" })),
        summary: "2 raccourcis dans E:\\Sauvegarde. Ctrl Z les retire.",
        canCreate: true,
      };
}
LOT6.lien = (s) => linking(s, false);
LOT6["lien-refuse"] = (s) => linking(s, true);
for (const name of ["lien", "lien-refuse"])
  for (const size of [
    [1180, 760],
    [720, 420],
  ])
    STATES.push({ name: `${name}-${size[0]}x${size[1]}`, state: "normal", split: true, ops6: name, size });

// lot 8, PR 35: « Comparer les fichiers » over « Comparer les dossiers », as Rust writes it
// (crates/hold-core/tests/fixtures/compare-files.json); its rows by slices (window.cjs `compare_files_lines`).
// (« ignoring » has no rows in the fixture: not drawn here, vitest covers its bar)
// « fichiers-modifie »: the left typed in, « ● modifié », « Copier vers… » greyed
const COMPARE_FILES = require("../../crates/hold-core/tests/fixtures/compare-files.json");
function comparingFiles(s, key, more = {}) {
  comparing(s, false);
  const view = COMPARE_FILES[key];
  s.compareFiles = { ...view, ...more, left: { ...view.left, ...more.left }, right: { ...view.right, ...more.right } };
  s.compareFilesLines = view.state === "lines" ? COMPARE_FILES.rows : null;
}
LOT6["fichiers-differences"] = (s) => comparingFiles(s, "differences");
LOT6["fichiers-non-texte"] = (s) => comparingFiles(s, "notText");
LOT6["fichiers-modifie"] = (s) => comparingFiles(s, "differences", { left: { modified: true } });
LOT6["fichiers-identiques"] = (s) => comparingFiles(s, "same");
LOT6["fichiers-trop-gros"] = (s) => comparingFiles(s, "tooBig");
// (#82: the right file on S3, read only; then while it is downloaded)
const ON_S3 = { path: "s3://sauvegardes/site/images/logo.svg", onServer: true, readOnly: true };
LOT6["fichiers-distant"] = (s) =>
  comparingFiles(s, "differences", {
    right: ON_S3,
    fromCompare: false,
    serverNote: "« logo.svg », à droite, est sur sauvegardes : il se compare, il ne se modifie pas. Les flèches vers lui sont retirées.",
  });
LOT6["fichiers-distant-lecture"] = (s) =>
  comparingFiles(s, "reading", {
    left: { size: "9,4 Mo", date: "18/12/2026 09:41" },
    right: { ...ON_S3, size: "9,4 Mo", date: "18/12/2026 09:41" },
    download: { text: "Téléchargement depuis sauvegardes…", amount: "6,1 Mo sur 9,4 Mo", done: 6100, total: 9400 },
  });
const FILE_STATES = ["fichiers-differences", "fichiers-non-texte", "fichiers-modifie", "fichiers-identiques", "fichiers-trop-gros"];
for (const name of [...FILE_STATES, "fichiers-distant", "fichiers-distant-lecture"])
  STATES.push({ name, state: "normal", split: true, ops6: name, size: [1180, 760] });

// « Quoi de neuf » open at start (mockup docs/mockups/quoi-de-neuf), on the notes and the clips of this Hold: « La vidéo ne
// se lit pas » without its clips; several versions, the older one made up; a single new thing; the smallest window
// (the newest there are, whatever their version: the clips the page plays go by it, and invented notes would have none)
const NEWS_FOLDER = path.join(root, "apps/hold/whats-new");
const NEWEST = fs.readdirSync(NEWS_FOLDER).sort((a, b) => b.localeCompare(a, "en", { numeric: true }))[0];
const NEWS = require(path.join(NEWS_FOLDER, NEWEST, "notes.json"));
const OLDER = {
  version: "0.11.0",
  features: [
    {
      id: "raccourcis",
      seconds: 11,
      title: "La barre de raccourcis",
      text: "Sous la barre de titre, vos fonctions de Hold et vos programmes à un clic. Ajoutez-en avec « + », ou déposez un programme sur la barre.",
    },
  ],
};
LOT6.nouveautes = (s) => (s.whatsNew = { open: { from: null, notes: [NEWS] }, latest: NEWS });
LOT6["nouveautes-versions"] = (s) => (s.whatsNew = { open: { from: "0.10.0", notes: [NEWS, OLDER] }, latest: NEWS });
LOT6["nouveautes-une"] = (s) => (s.whatsNew = { open: { from: null, notes: [OLDER] }, latest: OLDER });
for (const name of ["nouveautes", "nouveautes-versions", "nouveautes-une"]) STATES.push({ name, state: "normal", split: true, ops6: name });
STATES.push({ name: "nouveautes-etroite", state: "normal", ops6: "nouveautes", size: [720, 420] });
// Paramètres › À propos with those notes (captures `a-propos`, 1180 × 720), then their page opened again (`rouverte`)
LOT6["a-propos-nouveautes"] = (s) => (s.whatsNew = { open: null, latest: NEWS });
const about = { state: "normal", ops6: "a-propos-nouveautes", settingsSection: "À propos", size: [1180, 720] };
STATES.push({ ...about, name: "parametres-a-propos-nouveautes" });
STATES.push({ ...about, name: "parametres-rouverte", settingsAct: { click: '[data-row="news"] button' } });

// ---- The windows filmed for « Quoi de neuf » (tools/whats-new/record.mjs, the stories of apps/hold/whats-new) ----
/** « Tous les fichiers, sans les dossiers », step by step: `D:\Factures`, read flat, listed, three files marked, copied. */
const FILMED_FLAT = ["dossier", "lecture", "liste", "marque-1", "marque-2", "marque-3", "copier", "copie"];
/** The three files marked, in the list by name (`aplatcopier`): two contracts, the washing machine. */
const FILMED_MARKS = [14, 15, 16];
FILMED_FLAT.forEach((step, at) => {
  LOT5[`film-${step}`] = (s) => {
    const [left, right] = s.panes;
    const pages = step === "copier" ? LOT5.aplatcopier(s) : flatView(s);
    const { rows, folders } = pages[left.tab.id];
    // (each step is a new list for the view: it asks for its rows)
    left.tab = { ...left.tab, generation: left.tab.generation + at, cursorName: null, history: [], favorite: false };
    if (step === "dossier") {
      const list = [up, D("2024", "02/01/2025 10:20"), D("2025", "03/01/2026 09:02"), D("2026", "28/08/2026 19:05")].map((r) =>
        withKey(r, "details"),
      );
      list.push(...rows.filter((_, i) => folders[i][0] === ""));
      left.tab = { ...left.tab, flat: null, parentRow: true, rowCount: list.length, received: list.length, cursor: 1 };
      left.tab.summary = `3 dossiers · 2 fichiers, 413,1${NBSP}Ko`;
      return { [left.tab.id]: { rows: list } };
    }
    if (step === "lecture") {
      // (the four folders read first: « 7 fichiers dans 4 dossiers »)
      const read = rows.map((row, i) => [row, folders[i]]).filter(([, [dir]]) => dir === "" || dir.startsWith("2024"));
      left.tab = { ...left.tab, rowCount: read.length, received: read.length, summary: "7 fichiers" };
      left.tab.flat = { ...left.tab.flat, title: "Lecture…", status: "7 fichiers dans 4 dossiers", hint: "Échap arrête", reading: true };
      s.prompt = "D:\\Factures\\2024\\Énergie>";
      return { [left.tab.id]: { rows: read.map(([row]) => row), folders: read.map(([, dir]) => dir) } };
    }
    // the marks, one more at each step, gone once the copy starts; the prompt is the folder of the file under the cursor
    const marks = step === "copier" ? 3 : Number(/^marque-(\d)$/.exec(step)?.[1] ?? 0);
    const cursor = step === "copie" ? FILMED_MARKS[2] : marks ? FILMED_MARKS[marks - 1] : 0;
    for (const i of FILMED_MARKS.slice(0, marks)) rows[i] = rows[i].map((v, k) => (k === 6 ? v | MARKED : v));
    left.tab = { ...left.tab, cursor, marked: marks };
    if (marks) {
      const counted = marks === 1 ? "1 marqué" : `${marks} marqués`;
      left.tab.flat = { ...left.tab.flat, status: `19 fichiers dans 10 dossiers · ${counted}` };
      left.tab.summary = `19 fichiers · ${counted}, ${[`640${NBSP}Ko`, `1,3${NBSP}Mo`, `2,5${NBSP}Mo`][marks - 1]}`;
    }
    s.prompt = `${folders[cursor][1]}>`;
    if (step !== "copie") return pages;
    // the subfolders made again in the other pane
    const there = rightPane("details");
    const list = Array.from({ length: there.pane.tab.rowCount }, (_, i) => there.rows(i));
    list.splice(1, 0, ...["2025", "2026"].map((name) => withKey(D(name, "29/12/2026 10:12"), "details")));
    const counts = { rowCount: list.length, received: list.length, cursor: right.tab.cursor + 2, summary: `5 dossiers · 3 fichiers, 49,6${NBSP}Mo` };
    right.tab = { ...right.tab, ...counts, generation: right.tab.generation + 1 };
    return { ...pages, [right.tab.id]: { rows: list } };
  };
  STATES.push({ name: `film-aplat-${step}`, state: "normal", split: true, ops5: `film-${step}`, size: [1160, 600] });
});
/** « Vos connexions rangées en dossiers »: two connections in no folder yet, one in `Travail / Serveurs`. */
LOT6["film-connexions"] = (s) => {
  LOT6["reglages-connexions"](s);
  const { list, bastions } = s.connections;
  const named = (id, name, group, address) => ({ ...list[0], id, name, group, address, via: null });
  s.connections.list = [
    named("c20", "srv-recette", null, "alice@srv-recette.exemple.lan"),
    { ...named("c21", "documents", null, "s3://documents-exemple"), kind: "s3" },
    list[0],
  ];
  s.connections.groups = ["Travail", "Travail/Serveurs"];
  s.connections.bastions = [{ ...bastions[0], usedBy: ["c1"] }, bastions[1]];
  // (its page is opened once it is in the folder the clip makes)
  s.connectionForms.c20 = {
    ...s.connectionForms.c1,
    id: "c20",
    name: "srv-recette",
    group: "Clients/Recette",
    user: "alice",
    host: "srv-recette.exemple.lan",
  };
};
const filmed = { state: "normal", settingsSection: "Connexions" };
STATES.push({ ...filmed, name: "film-connexions", ops6: "film-connexions", size: [1116, 700] });
STATES.push({ ...filmed, name: "film-bastion", ops6: "reglages-bastions", size: [1116, 800] });
STATES.push({ ...filmed, name: "film-parametres", ops6: "general", settingsSection: "Général", size: [864, 540] });
