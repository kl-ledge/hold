// Renders Hold's window, the built views with a fake Tauri bridge fed the mockup's states
// (states.cjs), to PNGs at 1280 × 800 and device scale 2. Modelled on Berth's tools/render.
// Usage: pnpm --filter @hold/app build && node tools/render/window.cjs <outDir> [theme=dark|light] [state…]
// Required, it renders nothing and lends its server and its bridge: tools/whats-new/record.mjs films the same views.
const path = require("path");
const fs = require("fs");
const http = require("http");
const { execFileSync } = require("child_process");
const { launch } = require("./browser.cjs");
const { scenario, STATES, LOT3, LOT4, LOT5, LOT6, BARRE, PALETTES } = require("./states.cjs");
const { painter, views } = require("./fixtures.cjs");

const root = path.resolve(__dirname, "../..");
const [outDir, theme = "dark", ...only] = require.main === module ? process.argv.slice(2) : [];

const MIME = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".woff2": "font/woff2",
  ".woff": "font/woff",
  // the clips of « Quoi de neuf »
  ".webm": "video/webm",
  ".webp": "image/webp",
};

/**
 * What a `Range` header asks, as Rust's `portion` reads it (crates/hold-engine/src/preview/media.rs).
 * @param range - The header.
 * @param total - How many bytes there are.
 * @returns The first and the last byte; `null` when none is there; nothing when it is all of it.
 */
function portion(range, total) {
  const [asked, from, to, count] = /^bytes=(?:(\d+)-(\d*)|-(\d+))$/.exec(range ?? "") ?? [];
  if (!asked || (to && Number(to) < Number(from))) return undefined;
  const start = count ? Math.max(0, total - Number(count)) : Number(from);
  return start < total ? [start, to ? Math.min(Number(to), total - 1) : total - 1] : null;
}

const dist = path.join(root, "apps/hold/dist");
const server = http.createServer((req, res) => {
  const name = new URL(req.url, "http://x").pathname;
  const file = path.join(dist, name === "/" ? "index.html" : name);
  if (!file.startsWith(dist) || !fs.existsSync(file)) return res.writeHead(404).end();
  const bytes = fs.readFileSync(file);
  const headers = { "content-type": MIME[path.extname(file)] || "application/octet-stream" };
  // the clips by ranges, as the application does (apps/hold/src-tauri/src/clips.rs)
  if (path.extname(file) !== ".webm") return res.writeHead(200, headers).end(bytes);
  headers["accept-ranges"] = "bytes";
  const part = portion(req.headers.range, bytes.length);
  if (part === undefined) return res.writeHead(200, headers).end(bytes);
  if (part === null) return res.writeHead(416, { ...headers, "content-range": `bytes */${bytes.length}` }).end();
  const [start, last] = part;
  const range = { "content-range": `bytes ${start}-${last}/${bytes.length}`, "content-length": last - start + 1 };
  res.writeHead(206, { ...headers, ...range }).end(bytes.subarray(start, last + 1));
});

/**
 * Serves the built views, on a free port of this machine only.
 * @returns Their address.
 */
async function serve() {
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return `http://127.0.0.1:${server.address().port}`;
}

/**
 * The bytes of a video (WebM, VP9) or a sound (WebM, Opus: its head says how long it is, where
 * an Ogg must be read to its end) for the player of lot 8 (PR 17), made
 * once by ffmpeg under `<outDir>/.media`: a dark stage, as the mockup's frame, as long as its scene says.
 * @param video - A video, or a sound.
 * @returns The bytes.
 */
function mediaBytes(video) {
  // (as long as the scenes' « Durée », states.cjs: 12:07 and 24:31, so the player's clock agrees with them;
  // one still frame a second keeps the video small)
  const seconds = video ? 12 * 60 + 7 : 24 * 60 + 31;
  const dir = path.join(outDir, ".media");
  const file = path.join(dir, video ? `film-${seconds}.webm` : `son-${seconds}.webm`);
  if (!fs.existsSync(file)) {
    fs.mkdirSync(dir, { recursive: true });
    const input = video
      ? [
          "-f",
          "lavfi",
          "-i",
          `gradients=s=1280x720:c0=0x2b3442:c1=0x3a2e25:x0=640:y0=0:x1=640:y1=720:d=${seconds}:speed=0:r=1`,
          "-vf",
          "drawbox=x=96:y=500:w=1088:h=220:color=0x5a4636:t=fill",
          "-c:v",
          "libvpx-vp9",
          "-b:v",
          "20k",
        ]
      : ["-f", "lavfi", "-i", `sine=frequency=440:duration=${seconds}`, "-c:a", "libopus", "-b:a", "16k"];
    execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...input, "-t", String(seconds), file]);
  }
  return fs.readFileSync(file);
}

/**
 * What a person does to reach a lot 2 state: the menus, the dialog and the quick jump are the
 * view's own, opened here by their keys.
 * @param page - The window.
 * @param name - The state's name.
 */
async function act(page, name) {
  // Ctrl K's palette: what is typed in it
  if (name in PALETTES) await page.keyboard.type(PALETTES[name]);
  // the toolbar's menus, and the functions of its window
  if (name === "raccourcis-menu") await page.locator('.sc-btn[aria-label="Éditeur"]').click({ button: "right" });
  if (name === "raccourcis-etroite") await page.click(".sc-more");
  if (name === "raccourcis-fonction") await page.click("text=Fonction de Hold");
  // the measure's right-click menu (decision 260), and an entry gone since
  if (name.startsWith("mesure-menu")) await page.locator(".l8-urow").nth(1).click({ button: "right" });
  // the drives' window's complement: the cursor on raspberry; « /vp »; « /vpx », which finds nothing
  if (name === "connexionsbeaucoup") await page.locator('[data-connection="c10"]').focus();
  if (name === "connexionsfrappe" || name === "connexionsrien")
    for (const key of name === "connexionsrien" ? ["/", "v", "p", "x"] : ["/", "v", "p"]) await page.keyboard.press(key);
  // drag and drop (PR 15, mockups `glisser`, `glisser-bouton-droit`): three files from elsewhere over the first folder row,
  // through Tauri's own drop events; with the right button, let go there
  if (name.startsWith("glisser")) {
    const right = name.startsWith("glisser-bouton-droit");
    const at = await page.evaluate((right) => {
      const row = document.querySelector('.hold-pane[data-pane="0"] .hold-row[data-kind="dir"]');
      const place = row.querySelector(".hold-ellipsis").textContent;
      const r = row.getBoundingClientRect();
      window.__holdDrag = {
        keys: { ctrl: false, shift: false, alt: false, right },
        folder: `D:\\Projets\\${place}`,
        hint: { kind: "will", effect: "copy", label: `Copier dans ${place}` },
      };
      return { x: (r.left + 96) * devicePixelRatio, y: (r.top + r.height / 2) * devicePixelRatio };
    }, right);
    const paths = ["E:\\Photos\\a.jpg", "E:\\Photos\\b.jpg", "E:\\Photos\\c.jpg"];
    await page.evaluate(([paths, at]) => window.__holdEmit("tauri://drag-enter", { paths, position: at }), [paths, at]);
    await page.waitForSelector(".l8-drag-say");
    if (right) {
      await page.evaluate((at) => window.__holdEmit("tauri://drag-drop", { paths: [], position: at }), at);
      await page.waitForSelector(".l8-drop-menu");
    }
  }
  // lot 6 spec, « La fenêtre »: the title bar's background, right clicked, offers Paramètres
  if (name.startsWith("menu-barre-titre")) await page.click(".hold-titlebar-grip >> nth=0", { button: "right", position: { x: 120, y: 20 } });
  if (name === "favoris") {
    // the star, then « Projets » and its submenu on « hold », as the mockup draws it
    await page.click(".hold-star");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowDown");
  }
  if (name === "commande") {
    await page.keyboard.press("Control+/");
    await page.keyboard.type("notepad AGENTS.md");
  }
  // 0.8.1, review-qa C4: a command typed in a low window, longer and longer, cuts the status line, then hides it
  const typed = {
    court: "dir",
    moyen: "notepad AGENTS.md",
    long: "git log --oneline --graph --all -20",
    tres: "robocopy D:\\Projets\\berth E:\\Sauvegardes\\berth /MIR",
    cache: "robocopy D:\\Projets\\berth E:\\Sauvegardes\\berth /MIR /R:1 /W:1 /LOG:E:\\journal.txt",
  };
  const saisie = /^bas-saisie-(\w+)-/.exec(name);
  if (saisie && typed[saisie[1]]) {
    await page.keyboard.press("Control+/");
    await page.keyboard.type(typed[saisie[1]]);
  }
  if (name === "masque") await page.keyboard.press("NumpadAdd");
  if (name === "saut") await page.keyboard.press("Control+Alt+KeyC");
  if (name === "historique") await page.keyboard.press("Alt+ArrowDown");
  // lot 3: the queue unfolded, a card's « Détails »
  if (name === "copies" || name === "attente") await page.click("text=File d'attente (2)");
  if (name === "erreurs" || name === "testabime" || name === "testlong") await page.click("text=Détails");
  // lot 4: the keyboard in the quick view, the viewer's zoom
  if (name === "apercuclavier") await page.keyboard.press("Tab");
  if (name === "visionneusepagerefusee") await page.waitForSelector("text=Impossible d'afficher cette page.");
  // lot 5: Ctrl F puts the cursor in the field, its text selected, then at its end as typed (not
  // for the states without the field: Alt F7's window, a results tab)
  const fieldless = [
    "recherche-fermee",
    "recherche-loupe",
    "recherche-avancee",
    "recherche-resultats",
    "recherche-fin",
    "recherche-avanceeerreur",
    "recherche-plafond",
    "recherche-lente",
    "recherche-avanceeliste",
  ];
  if (name.startsWith("recherche-") && !fieldless.includes(name)) {
    await page.keyboard.press("Control+KeyF");
    await page.keyboard.press("End");
  }
  // Alt F7: « Dans » and its list open (Alt D, ↓ ↓), its notes in gray
  if (name === "recherche-avanceeliste" || name.startsWith("bas-avanceeliste-")) {
    await page.keyboard.press("Alt+KeyD");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
  }
  // the « Agents » panel: by its key, or by its indicator (the line under the keyboard then does not show); « Tout
  // montrer » in the window of the deletion
  if (/^agents-(?!barre|suppression|conflit|place)/.test(name)) {
    if (name.startsWith("agents-clavier")) {
      await page.keyboard.press("Control+Shift+KeyJ");
      for (let i = 0; i < 2; i++) await page.keyboard.press("ArrowDown");
      await page.keyboard.press("ArrowRight");
    } else await page.click(".hold-agents-chip");
  }
  // the sidebar: the group Photos unfolded, as the mockup draws it; the narrow window's bar opened over the panes
  if (/^barre(?!Masquee|Vide|SansSection|Lecteurs|Etroite|Connexions)/.test(name))
    await page.click('.hold-side-row[aria-expanded="false"] >> text=Photos');
  if (name === "barreEtroite" || name === "barreConnexionsEtroite") {
    await page.click("[data-side-toggle]");
    await page.click('.hold-side-row[aria-expanded="false"] >> text=Photos');
  }
  // the flat view: the folders skipped unfolded; the copy's subfolders kept
  if (name === "aplat-illisibles" || name === "aplat-etroit") await page.click(".hold-flat-skipped");
  if (name === "visionneusezoom") {
    await page.waitForSelector(".hold-view-image:not(.is-coming)");
    for (let i = 0; i < 4; i++) await page.keyboard.press("+");
  }
}

/**
 * What the bridge serves for a state.
 * @param shot - An entry of STATES.
 * @returns `snapshot`; `served`, each tab's rows; `six`, what its lot 6 scene returns.
 */
function sceneOf(shot) {
  const { snapshot, rows } = scenario(shot.state, shot.hidden, shot.update, {
    split: shot.split,
    active: shot.popupPane === "droit" ? 1 : 0,
    marked: shot.marked,
  });
  // (a lot 3 scene may bring its own rows: a bucket's, PR 11)
  const three = shot.ops3 ? LOT3[shot.ops3](snapshot) : undefined;
  if (shot.ops4) LOT4[shot.ops4](snapshot);
  // (a lot 6 scene may give its rows another face: the Attr. letters, Ext. kept in Nom)
  const six = shot.ops6 ? LOT6[shot.ops6](snapshot) : undefined;
  // the sidebar: drawn in its own states (BARRE), as its mockup; hidden in the others, as theirs (Paramètres keeps the setting)
  if (shot.barre) BARRE[shot.barre](snapshot);
  else if (!shot.settingsSection) snapshot.sidebar = { ...snapshot.sidebar, settings: { ...snapshot.sidebar.settings, visible: false } };
  const rowOf = six?.row ? (id, i) => six.row(rows(id, i), i) : rows;
  // (a results tab brings its rows and their folders)
  const pages = (shot.ops5 && LOT5[shot.ops5](snapshot)) || three?.pages || {};
  const served = Object.fromEntries(
    snapshot.panes.map(({ tab }) => [
      tab.id,
      pages[tab.id] ?? { rows: Array.from({ length: Math.min(tab.rowCount, 1024) }, (_, i) => rowOf(tab.id, i)) },
    ]),
  );
  return { snapshot, served, six };
}

/**
 * A browser context where the built views find the fake bridge and the pictures of a state.
 * `window.__holdPublish(snapshot, served)` publishes a later snapshot, as Rust does, and its rows if they changed; `window.__holdStory(cmd, args)`, when the page
 * has it, is asked first what a command answers: `{ value }`, or nothing for the bridge's own answer.
 * @param browser - Chromium.
 * @param base - The server's address.
 * @param shot - An entry of STATES.
 * @param o - `theme`, dark or light; `scale`, the pixels of a CSS px.
 * @returns The context, and what `sceneOf` gives.
 */
async function openContext(browser, base, shot, { theme, scale = 2 }) {
  const { snapshot, served, six } = sceneOf(shot);
  const [width, height] = shot.size ?? [1280, 800];
  // Taille de l'interface is the webview's zoom: the same window holds fewer CSS px, drawn with more pixels each
  const zoom = (snapshot.theme.uiScale ?? 100) / 100;
  const context = await browser.newContext({
    viewport: { width: Math.round(width / zoom), height: Math.round(height / zoom) },
    deviceScaleFactor: scale * zoom,
    colorScheme: theme,
    locale: "fr-FR",
  });
  await context.addInitScript(
    ({ snap, served, text }) => {
      let callbacks = 0;
      // the handlers the views listen with, so that a scene can publish a later snapshot as Rust does
      const handlers = new Map();
      const listening = {};
      window.__holdEmit = (event, payload) => (listening[event] ?? []).forEach((id) => handlers.get(id)?.({ event, id, payload }));
      window.__holdPublish = (next, pages) => {
        snap = next;
        served = pages ?? served;
        window.__holdEmit("hold://snapshot", next);
      };
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        transformCallback: (callback) => (handlers.set(++callbacks, callback), callbacks),
        invoke: async (cmd, args) => {
          const said = await window.__holdStory?.(cmd, args);
          if (said) return said.value;
          if (cmd === "get_snapshot") return snap;
          if (cmd === "plugin:event|listen") return ((listening[args.event] ??= []).push(args.handler), args.handler);
          if (cmd === "preview_text") return text;
          // the window of the toolbar's shortcuts: the command, as Rust writes it
          if (cmd === "shortcut_preview")
            return { command: `"${args.program.program}" ${args.program.give === "own" ? "-d " : ""}"D:\\Projets\\berth"`, off: "", valid: true };
          // the file a scene picks in Windows' open dialog (states.cjs `openPath`); none otherwise
          if (cmd === "plugin:dialog|open") return snap.openPath ?? null;
          // Raccourcis clavier: what the scene's combination answers (states.cjs, lot 6)
          // Ctrl M's lines, by slices of the window's version (states.cjs `renaming`)
          if (cmd === "multi_rename_lines")
            return snap.renameLines
              ? { version: snap.multiRename.version, start: args.start, lines: snap.renameLines.slice(args.start, args.start + args.count) }
              : null;
          // « Comparer les dossiers »'s lines, by slices of the window's version (states.cjs `comparing`)
          if (cmd === "compare_lines")
            return snap.compareLines
              ? {
                  version: snap.compare.version,
                  start: args.start,
                  total: snap.compareLines.length,
                  lines: snap.compareLines.slice(args.start, args.start + args.count),
                }
              : null;
          // « Comparer les fichiers »'s rows, by slices of the screen's version (states.cjs `comparingFiles`)
          if (cmd === "compare_files_lines")
            return snap.compareFilesLines
              ? { ...snap.compareFilesLines, start: args.start, rows: snap.compareFilesLines.rows.slice(args.start, args.start + args.count) }
              : null;
          // Paramètres › Connexions: a connection's form as Rust writes it (states.cjs `connectionForms`)
          if (cmd === "connection_form") return snap.connectionForms?.[args.id] ?? null;
          // « Bastion » and the bastions (states.cjs, `bastionScenes`)
          if (cmd === "connection_route")
            return {
              jump: args.form.host === "labo" && !args.form.bastion ? "rebond.exemple.fr" : null,
              program: null,
              line: args.form.bastion === "b9" ? "Le bastion de srv-perdu n'existe plus : choisissez-en un autre dans la connexion." : null,
            };
          if (cmd === "bastion_create_from") return { id: "b3", line: null, refusals: [], gone: false };
          if (cmd === "bastion_route") return { jump: null, program: args.form.address?.includes("client") ? "connect.exe" : null, line: null };
          if (cmd === "bastion_form") return snap.bastionForms?.[args.id] ?? null;
          // a folder renamed: refused (states.cjs `folderRefusal`), else as Rust answers one that is gone
          if (cmd === "connection_folder_rename") {
            if (snap.folderRefusal) throw snap.folderRefusal;
            return args.path;
          }
          if (cmd === "bastion_delete_question") return snap.bastionDelete ?? null;
          // the AWS profiles of an S3 connection's « Profil » (states.cjs `s3Profiles`; the mockup's « perso »)
          if (cmd === "s3_profiles") return snap.s3Profiles ?? ["default", "perso"];
          // the account Windows keeps for the share's server (« Mon compte Windows », A; states.cjs `serverKept`)
          if (cmd === "connection_server_kept") return snap.serverKept ?? null;
          if (cmd === "keymap_try") return snap.keyTry ?? { kind: "free", keys: args.keys, shown: args.keys };
          // drag and drop (PR 15): what the scene's drag answers (`act`, « glisser »)
          if (cmd === "drag_keys") return window.__holdDrag?.keys ?? { ctrl: false, shift: false, alt: false, right: false };
          if (cmd === "row_folder") return window.__holdDrag?.folder ?? null;
          if (cmd === "drop_hint") return window.__holdDrag?.hint ?? null;
          if (cmd === "rows")
            return {
              generation: args.generation,
              start: args.start,
              rows: served[args.tab].rows.slice(args.start, args.start + args.count),
              ...(served[args.tab].folders && { folders: served[args.tab].folders.slice(args.start, args.start + args.count) }),
            };
          return null;
        },
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    },
    { snap: snapshot, served, text: views.text() },
  );
  // the shell's pictures, painted as the mockup draws its rows (fixtures.cjs)
  const paint = await painter(browser, base, theme);
  await context.route("http://hold-icon.localhost/**", async (route) => {
    const url = new URL(route.request().url());
    const png = await paint(decodeURIComponent(url.pathname.slice(1)), Number(url.searchParams.get("scale")) || 1);
    await (png ? route.fulfill({ status: 200, contentType: "image/png", body: png }) : route.fulfill({ status: 404, body: "" }));
  });
  // the images and the pages of the previews
  await context.route("http://hold-view.localhost/**", async (route) => {
    const url = route.request().url();
    // lot 8: a video or a sound, by pieces in Hold, whole here; the file that does not answer, a sound without a cover
    if (url.endsWith("/media")) {
      if (shot.name === "apercu-erreur") return route.fulfill({ status: 404, body: "" });
      const video = shot.name !== "apercu-son";
      return route.fulfill({ status: 200, contentType: video ? "video/webm" : "audio/webm", body: mediaBytes(video) });
    }
    if (shot.name === "apercu-son" && url.endsWith("/image")) return route.fulfill({ status: 404, body: "" });
    const page = /\/page\/(\d+)\?/.exec(url);
    if (shot.name === "visionneusepagerefusee") return route.fulfill({ status: 404, body: "" });
    await route.fulfill({ status: 200, contentType: "image/svg+xml", body: page ? views.page(Number(page[1])) : views.image() });
  });
  return { context, snapshot, served, six };
}

/**
 * Opens the window of a state, drawn: the files' window, or Paramètres on the state's section.
 * @param page - A page of `openContext`.
 * @param base - The server's address.
 * @param shot - An entry of STATES.
 * @param theme - dark or light.
 */
async function openWindow(page, base, shot, theme) {
  // the Settings window (lot 6): its own page, opened on the section the mockup draws
  await page.goto(`${base}/index.html?${shot.settingsSection ? "window=settings&" : ""}theme=${theme}`);
  await page.waitForSelector(shot.settingsSection ? ".hold-settings" : ".hold-pane");
  await page.evaluate(() => document.fonts.ready);
  if (shot.settingsSection) await page.click(`.hold-set-nav-item >> text="${shot.settingsSection}"`);
}

/**
 * Renders one state.
 * @param browser - Chromium.
 * @param base - The server's address.
 * @param shot - An entry of STATES.
 * @returns The PNG's path.
 */
async function render(browser, base, shot) {
  const [width, height] = shot.size ?? [1280, 800];
  const { context, snapshot, six } = await openContext(browser, base, shot, { theme });
  const page = await context.newPage();
  // (a scene that dates its lines, « il y a 2 min », sets the clock the view reads)
  if (six?.now) await page.clock.setFixedTime(six.now);
  // a snapshot or a page of rows the view refuses leaves an empty window: fail rather than take that picture
  const refused = [];
  page.on("console", (m) => /^(rows failed|invalid snapshot rejected)/.test(m.text()) && refused.push(m.text()));
  page.on("pageerror", (e) => console.log("pageerror:", e.message));
  page.on("console", (m) => m.type() === "error" && console.log("console:", m.text()));
  if (shot.settingsSection) {
    await openWindow(page, base, shot, theme);
    // (a change Rust publishes after the opening: the bottom line says it, with Annuler)
    if (shot.settingsAct?.last)
      await page.evaluate((next) => window.__holdEmit("hold://snapshot", next), {
        ...snapshot,
        settings: { ...snapshot.settings, last: shot.settingsAct.last },
      });
    if (shot.settingsAct?.type) await page.fill(".hold-set-search input", shot.settingsAct.type);
    if (shot.settingsAct?.click) await page.click(shot.settingsAct.click);
    if (shot.settingsAct?.key) await page.keyboard.press(shot.settingsAct.key);
    if (shot.settingsAct?.fill) await page.fill(shot.settingsAct.fill[0], shot.settingsAct.fill[1]);
    for (const k of shot.settingsAct?.press ?? []) await page.keyboard.press(k);
    // (clicks one after the other, and fields filled, then what Rust publishes: the test of a bastion)
    for (const [what, value] of shot.settingsAct?.steps ?? []) {
      // a click; a text typed; `{ press }`, a key on it
      if (value === undefined) await page.click(what);
      else if (typeof value === "string") await page.fill(what, value);
      else await page.press(what, value.press);
    }
    if (shot.settingsAct?.connections)
      await page.evaluate((next) => window.__holdEmit("hold://snapshot", next), {
        ...snapshot,
        connections: { ...snapshot.connections, ...shot.settingsAct.connections },
        ...(shot.settingsAct.go && { settings: { ...snapshot.settings, go: shot.settingsAct.go } }),
      });
    if (shot.settingsAct?.steps) await page.waitForTimeout(200);
    // (scrolls an element to its end, to show what lies under a scrolling body)
    if (shot.settingsAct?.scrollEnd) await page.$eval(shot.settingsAct.scrollEnd, (e) => (e.scrollTop = e.scrollHeight));
    await page.mouse.move(width - 1, height - 1);
    const file = path.join(outDir, `app-${shot.name}-${theme}.png`);
    await page.screenshot({ path: file });
    await context.close();
    return file;
  }
  await openWindow(page, base, shot, theme);
  if (shot.state === "verrou") await page.click('[role="tab"] >> nth=0', { button: "right" });
  if (shot.popup === "lecteurs") await page.click(`.hold-crumb.is-root >> nth=${shot.popupPane === "droit" ? 1 : 0}`);
  await act(page, shot.name);
  // the summary's « Lecture… » comes after 100 ms; the rows after their page; a file's own
  // picture once the list stands still (100 ms), then its painting
  await page.waitForTimeout(300);
  await page.waitForFunction(() => [...document.querySelectorAll(".hold-pic img")].every((i) => i.complete));
  await page.waitForTimeout(100);
  await page.waitForFunction(() => [...document.querySelectorAll(".hold-pic img")].every((i) => i.complete));
  await page.waitForFunction(() => [...document.querySelectorAll(".hold-view-box img")].every((i) => i.complete));
  // a video shows its first image once it has it (readyState 2); a media that does not come is gone
  await page.waitForFunction(() => [...document.querySelectorAll(".hold-view-box video, .hold-view-box audio")].every((m) => m.readyState >= 2));
  const pictures = await page.evaluate(() => [
    document.querySelectorAll(".hold-pic.is-loaded").length,
    document.querySelectorAll(".hold-pic").length,
  ]);
  console.log(`${shot.name}: ${pictures[0]} of ${pictures[1]} pictures loaded`);
  await page.mouse.move(width - 1, height - 1);
  // Taille and Modifié stay under their headers, with or without a scroll bar
  const drift = await page.evaluate(() => {
    const size = document.querySelector(".hold-row-size");
    const date = size?.closest(".hold-pane")?.querySelector(".hold-row-date");
    if (!size || !date) return null;
    // (the headers of the row's own pane: the first pane may be empty)
    const head = (name) =>
      [...size.closest(".hold-pane").querySelectorAll(".hold-column")].find((c) => c.textContent.startsWith(name)).getBoundingClientRect();
    return { size: head("Taille").right - size.getBoundingClientRect().right, date: head("Modifié").left - date.getBoundingClientRect().left };
  });
  if (drift && (Math.abs(drift.size) > 0.5 || Math.abs(drift.date) > 0.5))
    throw new Error(`${shot.name}: columns drift from their headers by ${JSON.stringify(drift)} px`);
  if (refused.length > 0) throw new Error(`${shot.name}: the view refused its rows: ${refused[0]}`);
  // « Comparer les dossiers »: a picture without its lines (a slice the guard refused) proves nothing
  if (snapshot.compareLines) {
    const drawn = await page.evaluate(() => document.querySelectorAll(".hold-cmp-row:not(.is-head):not(.is-dir)").length);
    if (drawn === 0) throw new Error(`${shot.name}: no line of the comparison drawn`);
    console.log(`${shot.name}: ${drawn} lines of the comparison drawn`);
  }
  // « Comparer les fichiers »: the same, for its rows
  if (snapshot.compareFilesLines) {
    await page.waitForSelector(".hold-cmpf-row", { timeout: 5000 }).catch(() => {});
    const drawn = await page.evaluate(() => document.querySelectorAll(".hold-cmpf-row").length);
    if (drawn === 0) throw new Error(`${shot.name}: no row of the two files drawn`);
    console.log(`${shot.name}: ${drawn} rows of the two files drawn`);
  }
  const file = path.join(outDir, `app-${shot.name}-${theme}.png`);
  await page.screenshot({ path: file });
  await context.close();
  return file;
}

async function main() {
  if (!outDir) throw new Error("usage: window.cjs <outDir> [theme] [state…]");
  fs.mkdirSync(outDir, { recursive: true });
  const base = await serve();
  const browser = await launch();
  for (const shot of STATES.filter((s) => only.length === 0 || only.includes(s.name))) console.log(await render(browser, base, shot));
  await browser.close();
  server.close();
}

if (require.main === module) main();

module.exports = { server, serve, sceneOf, openContext, openWindow };
