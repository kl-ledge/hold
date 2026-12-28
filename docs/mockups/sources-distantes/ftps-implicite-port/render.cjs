// Captures for the FTPS implicit port question: the two validated FTP screens as they are
// (Distant.dc.html scene « nouvelle-ftp », Reglages.dc.html scene « ftp »), then the proposal
// (FTPS implicite → port 990, unless the port was typed by hand), drawn by patching the same
// components so that everything else stays the validated mockup.
// Usage: node render.cjs <fontsDir>   (fontsDir: Hold's built assets, apps/hold/dist/assets)
// Like tools/render/mockup.cjs, a stand-in runs the components (support.js is not in the repo).
const path = require("path");
const fs = require("fs");
const http = require("http");
const { launch } = require("../../../../tools/render/browser.cjs");

const fonts = process.argv[2];
if (!fonts) throw new Error("usage: render.cjs <fontsDir>");
const here = __dirname;
const mockups = path.resolve(here, "..");
const out = path.join(here, "captures");
fs.mkdirSync(out, { recursive: true });

const support = `
class DCLogic { constructor(props) { this.props = props; } setState() {} }
window.addEventListener("DOMContentLoaded", () => {
  const source = document.querySelector("script[data-dc-script]").textContent;
  const Component = new Function("DCLogic", source + "; return Component;")(DCLogic);
  const query = new URLSearchParams(location.search);
  const component = new Component(JSON.parse(query.get("props")));
  if (query.get("setup")) new Function("return (" + query.get("setup") + ")")()(component);
  const vals = component.renderVals();
  const run = (expr, scope) => new Function("scope", "with (scope) { return (" + expr + "); }")(scope);
  const fill = (text, scope) => text.replace(/{{([^}]*)}}/g, (_, expr) => {
    const value = run(expr, scope);
    return typeof value === "function" ? "" : String(value);
  });
  const expand = (node, scope) => {
    for (const child of Array.from(node.childNodes)) {
      if (child.nodeType === 3) { child.data = fill(child.data, scope); continue; }
      if (child.nodeType !== 1) continue;
      const tag = child.tagName.toLowerCase();
      if (tag === "sc-if" || tag === "sc-for") {
        const frag = document.createDocumentFragment();
        const items = tag === "sc-if"
          ? (run(child.getAttribute("value").slice(2, -2), scope) ? [scope] : [])
          : run(child.getAttribute("list").slice(2, -2), scope).map((item) => ({ ...scope, [child.getAttribute("as")]: item }));
        for (const inner of items) {
          const copy = child.cloneNode(true);
          expand(copy, inner);
          frag.append(...copy.childNodes);
        }
        child.replaceWith(frag);
        continue;
      }
      for (const attr of Array.from(child.attributes)) {
        if (/^on/i.test(attr.name)) child.removeAttribute(attr.name);
        else attr.value = fill(attr.value, scope);
      }
      expand(child, scope);
    }
  };
  expand(document.querySelector("x-dc"), vals);
  document.body.dataset.ready = "true";
});
`;

const fontFaces = (base) => {
  const face = (family, prefix, w) => {
    const file = fs.readdirSync(fonts).find((f) => f.startsWith(`${prefix}-latin-${w}-normal`) && f.endsWith(".woff2"));
    return `@font-face{font-family:'${family}';font-weight:${w};src:url(${base}/fonts/${file}) format('woff2')}`;
  };
  return [400, 500, 600].map((w) => face("Geist", "geist", w)).join("") + [400, 500].map((w) => face("Geist Mono", "geist-mono", w)).join("");
};

const HELP ="Le FTPS implicite utilise en général le port 990.";

// Nouvelle connexion (Distant.dc.html): rows 2 = Hôte (host, port), 3 = Chiffrement (a list)
const nouvelle = (chiffrement, port, hint, portFocus) => `c => {
  const modal = c.modal.bind(c);
  c.modal = (n) => {
    const m = modal(n);
    if (n !== 'nouvelle-ftp') return m;
    const host = m.rows[2], enc = m.rows[3];
    host.cells[1] = c.input(${JSON.stringify(port)}, { flex: '0 0 64px'${portFocus ? ", focus: true" : ""} });
    enc.cells = [c.select(${JSON.stringify(chiffrement)})];
    enc.hint = ${JSON.stringify(hint)};
    enc.hintColor = 'var(--ink2)';
    return m;
  };
}`;

// Paramètres (Reglages.dc.html): the port lives in the address; field 0 = Chiffrement (segment)
const parametres = (on, port, hint) => `c => {
  const render = c.renderVals.bind(c);
  c.renderVals = () => {
    const v = render();
    v.address = 'ftps://moiperso@ftp.cluster021.web.exemple.fr:${port}/www';
    v.fields = [c.f('Chiffrement', [c.seg(['FTPS explicite', 'FTPS implicite', 'Aucun : FTP simple'], ${on})], ${JSON.stringify(hint)}), ...v.fields.slice(1)];
    return v;
  };
}`;

const SHOTS = [
  // the validated screens, as they are
  { name: "valide-nouvelle-ftp", file: "Distant.dc.html", scene: "nouvelle-ftp", size: [1280, 800], zoom: "nouvelle" },
  { name: "valide-parametres-ftp", file: "Reglages.dc.html", scene: "ftp", size: [1440, 900], zoom: "parametres" },
  // the proposal, Nouvelle connexion
  { name: "reco-nouvelle-1-explicite-21", file: "Distant.dc.html", scene: "nouvelle-ftp", size: [1280, 800], zoom: "nouvelle",
    setup: nouvelle("FTPS explicite", "21", "") },
  { name: "reco-nouvelle-2-implicite-990", file: "Distant.dc.html", scene: "nouvelle-ftp", size: [1280, 800], zoom: "nouvelle",
    setup: nouvelle("FTPS implicite", "990", HELP) },
  { name: "reco-nouvelle-3-port-a-la-main", file: "Distant.dc.html", scene: "nouvelle-ftp", size: [1280, 800], zoom: "nouvelle",
    setup: nouvelle("FTPS implicite", "2121", HELP, true) },
  // the proposal, Paramètres
  { name: "reco-parametres-1-explicite-21", file: "Reglages.dc.html", scene: "ftp", size: [1440, 900], zoom: "parametres",
    setup: parametres(0, "21", "") },
  { name: "reco-parametres-2-implicite-990", file: "Reglages.dc.html", scene: "ftp", size: [1440, 900], zoom: "parametres",
    setup: parametres(1, "990", HELP) },
  { name: "reco-parametres-3-port-a-la-main", file: "Reglages.dc.html", scene: "ftp", size: [1440, 900], zoom: "parametres",
    setup: parametres(1, "2121", HELP) },
];

// the zoom: the rows from Hôte (or the address) down to the row after Chiffrement
const zoomBox = (kind) => {
  const exact = (t) => Array.from(document.querySelectorAll("body *")).find((e) => e.children.length === 0 && e.textContent.trim() === t);
  // (the connection list shows the address too: the form's field is the last one)
  const top = kind === "nouvelle" ? exact("Hôte") : Array.from(document.querySelectorAll("body *")).filter((e) => e.children.length === 0 && e.textContent.trim().startsWith("ftps://moiperso@")).pop();
  const after = kind === "nouvelle" ? exact("Utilisateur") : exact("Mot de passe");
  let box = top;
  // (wide enough to take the labels: the dialog, or the form's grid in Paramètres)
  while (box && box.getBoundingClientRect().width < (kind === "nouvelle" ? 480 : 700)) box = box.parentElement;
  const b = box.getBoundingClientRect(), t = top.getBoundingClientRect(), a = after.getBoundingClientRect();
  const y = t.top - 14;
  return { x: Math.max(0, b.left - 8), y, width: b.width + 16, height: a.top - y - 4 };
};

const server = http.createServer((req, res) => {
  const name = new URL(req.url, "http://x").pathname;
  if (name.endsWith("/support.js")) return res.writeHead(200, { "content-type": "text/javascript" }).end(support);
  const page = path.join(mockups, decodeURIComponent(name));
  if (name.endsWith(".dc.html") && page.startsWith(mockups) && fs.existsSync(page))
    return res.writeHead(200, { "content-type": "text/html" }).end(fs.readFileSync(page));
  if (name.startsWith("/fonts/")) {
    const file = path.join(fonts, path.basename(name));
    if (fs.existsSync(file)) return res.writeHead(200, { "content-type": "font/woff2" }).end(fs.readFileSync(file));
  }
  res.writeHead(404).end();
});

(async () => {
  await new Promise((resolve) => server.listen(0, resolve));
  const base = `http://127.0.0.1:${server.address().port}`;
  const browser = await launch();
  for (const shot of SHOTS) {
    for (const theme of ["sombre", "clair"]) {
      const [width, height] = shot.size;
      const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme: theme === "clair" ? "light" : "dark", locale: "fr-FR" });
      const page = await context.newPage();
      page.on("pageerror", (e) => console.log("pageerror:", e.message));
      await page.route(/fonts\.googleapis\.com/, (route) => route.fulfill({ contentType: "text/css", body: fontFaces(base) }));
      const props = { theme, scene: shot.scene };
      const setup = shot.setup ? `&setup=${encodeURIComponent(shot.setup)}` : "";
      await page.goto(`${base}/${shot.file}?props=${encodeURIComponent(JSON.stringify(props))}${setup}`);
      await page.waitForSelector("body[data-ready]");
      await page.evaluate(() => document.fonts.ready);
      const full = path.join(out, `${shot.name}-${theme}.png`);
      await page.screenshot({ path: full });
      const clip = await page.evaluate(zoomBox, shot.zoom);
      const zoom = path.join(out, `zoom-${shot.name}-${theme}.png`);
      await page.screenshot({ path: zoom, clip });
      console.log(full);
      console.log(zoom);
      await context.close();
    }
  }
  await browser.close();
  server.close();
})();
