// The states of the lot 1 mockup (docs/mockups/lot-1/Window.dc.html, its `pane()` and
// `renderVals()`), as snapshots and rows the views render: the same folders, rows, tabs, drives
// and texts, so that a render of the views and a render of the mockup can be laid side by side.
// The snapshot's shape is pinned by crates/hold-core/tests/fixtures/snapshot.json.
const path = require("path");
const fs = require("fs");

const root = path.resolve(__dirname, "../..");
const fixture = JSON.parse(fs.readFileSync(path.join(root, "crates/hold-core/tests/fixtures/snapshot.json"), "utf8"));

const NBSP = "\u00a0";
/** Sizes as Rust writes them: a no-break space before the unit. */
const sz = (text) => text.replace(/ (o|Ko|Mo|Go|To)$/, `${NBSP}$1`);
const HIDDEN = 1;
const up = ["..", "", "<HAUT>", "", "up", null, 0];
const D = (name, date, hidden) => [name, "", "<DOSSIER>", date, "dir", null, hidden ? HIDDEN : 0];
const F = (name, ext, size, date, hidden) => [name, ext, sz(size), date, "file", null, hidden ? HIDDEN : 0];

// the drives of the mockup's popup (`drivesData()`): root, name, free, total, use, icon
const drives = [
  ["C:\\", "Système (C:)", "188,0 Go", "1,0 To", 0.81, "disk"],
  ["D:\\", "Données (D:)", "612,0 Go", "1,8 To", 0.66, "disk"],
  ["E:\\", "Sauvegarde (E:)", "1,1 To", "2,0 To", 0.45, "disk"],
  ["F:\\", "Lecteur USB (F:)", "12,4 Go", "15,9 Go", 0.22, "usb"],
  ["W:\\", "work (\\\\bxlvdevfs01) (W:)", "162,3 Go", "400,0 Go", 0.59, "net"],
  ["X:\\", "work (\\\\bxlvaccfs02) (X:)", "198,6 Go", "375,0 Go", 0.47, "net"],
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
 * @returns `{ snapshot, rows, rowCount }`: `rows(i)` gives row `i`.
 */
function scenario(state, hidden = false, update = "aucune") {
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
    cursor = 3;
    list = [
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
  const plain = typeof list === "function" ? list : (i) => list[i];
  const rows = (i) => withKey(plain(i), view);
  rowCount ??= list.length;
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
    alert: state === "alerte" ? { before: "Accès refusé : ", subject: "D:\\System Volume Information", after: "" } : null,
  };
  const snapshot = {
    panes: [{ tabs: tabs.map((title, n) => ({ id: n + 1, title, locked: state === "verrou" && n === 0 })), activeTab: 0, tab }],
    activePane: 0,
    drives: drives.map(([r, name, f, total, used, kind]) => ({
      root: r,
      name,
      free: `${sz(f)} libres sur ${sz(total)}`,
      kind,
      used,
      current: r.startsWith(drive),
    })),
    showHidden: hidden,
    keymap: fixture.keymap,
    update: UPDATES[update],
  };
  return { snapshot, rows, rowCount, generation };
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
  // (`..` has a plain folder's icon, as a folder)
  const key =
    row[4] === "up" || row[4] === "dir"
      ? `t:.folder:${size}`
      : view === "icons" && row[0] in THUMBS
        ? thumbKey(row[0])
        : `t:${row[1].toLowerCase()}:${size}`;
  return [...row.slice(0, 5), key, row[6]];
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
];

module.exports = { scenario, STATES, THUMBS, thumbOf };
