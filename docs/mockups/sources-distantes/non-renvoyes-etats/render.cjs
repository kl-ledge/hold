// Captures of index.html (three states of « Modifications non renvoyées », fonts inside the page)
// and of the launch window « Modifications non renvoyées » (Distant.dc.html, scene « non-renvoyes »)
// in the same three states, its dialog patched with a stand-in for support.js.
// Usage: node render.cjs <fontsDir>   (fontsDir: Hold's built assets, apps/hold/dist/assets)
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
  if (component.after) component.after(document);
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

// The launch window, in the shape of the validated « unsent » dialog: rows and buttons replaced.
const dialog = (rows, buttons, after) => `c => {
  const modal = c.modal.bind(c);
  c.modal = (n) => {
    const m = modal(n);
    if (n !== 'unsent') return m;
    m.rows = ${JSON.stringify(rows)}.map((r) => (r.text ? { after: '', ...r } : r));
    m.buttons = ${JSON.stringify(buttons)}.map(([t, kind, x]) => c.btn(t, kind, x));
    return m;
  };
  c.after = ${after || "() => {}"};
}`;
const L = "%LOCALAPPDATA%\\Hold\\Édition\\";
const LAUNCH = "Hold s'est fermé avant de renvoyer ce fichier modifié. Rien n'a été effacé.";
// grey the buttons whose text is listed, and colour the line under the box
const greyAndWarn = (grey, warn) => `(d) => {
  for (const b of d.querySelectorAll('section[role=dialog] button')) if (${JSON.stringify(grey)}.includes(b.textContent.trim())) { b.style.opacity = '.45'; b.setAttribute('aria-disabled', 'true'); }
  const rows = Array.from(d.querySelectorAll('section[role=dialog] div')).filter((e) => e.textContent.trim() === ${JSON.stringify(warn || "")});
  for (const r of rows) r.style.color = 'var(--coral)';
}`;
const DIALOGS = [
  { name: "fenetre-1-renvoi-en-cours", setup: dialog([
      { text: LAUNCH },
      { box: [{ k: "Fichier", v: "nginx.conf · modifié à 09:41", color: "var(--ink)" }, { k: "Vers", v: "sftp://vps-prod/etc/nginx/nginx.conf", color: "var(--ink)" }, { k: "Copie", v: L + "e7f2\\nginx.conf", color: "var(--ink2)" }] },
      { text: "Renvoi à vps-prod…" }],
    [["Abandonner…", "quiet", { mr: "auto" }], ["Garder pour plus tard"], ["Ouvrir la copie"], ["Renvoyer…", "primary"]],
    greyAndWarn(["Abandonner…", "Renvoyer…"])) },
  { name: "fenetre-2-connexion-supprimee", setup: dialog([
      { text: LAUNCH },
      { box: [{ k: "Fichier", v: "deploy.yml · modifié à 10:12", color: "var(--ink)" }, { k: "Vers", v: "/srv/app/.github/workflows/deploy.yml", color: "var(--ink)" }, { k: "Copie", v: L + "91ac\\deploy.yml", color: "var(--ink2)" }] },
      { text: "Sa connexion a été supprimée : Hold ne sait plus vers quel serveur le renvoyer." }],
    [["Abandonner…", "quiet", { mr: "auto" }], ["Garder pour plus tard"], ["Ouvrir le dossier"], ["Ouvrir la copie", "primary"]],
    greyAndWarn([], "Sa connexion a été supprimée : Hold ne sait plus vers quel serveur le renvoyer.")) },
  { name: "fenetre-3-copie-absente", setup: dialog([
      { text: LAUNCH },
      { box: [{ k: "Fichier", v: "site.conf · modifié le 25/12/2026 à 18:20", color: "var(--ink)" }, { k: "Vers", v: "sftp://vps-prod/etc/nginx/sites-available/site.conf", color: "var(--ink)" }, { k: "Copie", v: L + "3c7e\\site.conf · absente", color: "var(--ink2)" }] },
      { text: "La copie n’est plus dans son dossier : il n’y a rien à renvoyer." }],
    [["Supprimer le dossier…", "quiet", { mr: "auto" }], ["Garder pour plus tard"], ["Ouvrir le dossier", "primary"]],
    greyAndWarn([], "La copie n’est plus dans son dossier : il n’y a rien à renvoyer.")) },
];

const server = http.createServer((req, res) => {
  const name = new URL(req.url, "http://x").pathname;
  if (name.endsWith("/support.js")) return res.writeHead(200, { "content-type": "text/javascript" }).end(support);
  const page = path.join(mockups, decodeURIComponent(name));
  if ((name.endsWith(".dc.html") || name.endsWith(".html")) && page.startsWith(mockups) && fs.existsSync(page))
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
  // the rubric: each figure of index.html
  {
    const context = await browser.newContext({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 2, locale: "fr-FR" });
    const page = await context.newPage();
    page.on("pageerror", (e) => console.log("pageerror:", e.message));
    await page.goto(`${base}/non-renvoyes-etats/index.html`);
    await page.evaluate(() => document.fonts.ready);
    for (const fig of await page.$$("figure")) {
      const id = await fig.getAttribute("id");
      const full = path.join(out, `rubrique-${id}.png`);
      await fig.screenshot({ path: full });
      console.log(full);
    }
    await context.close();
  }
  // the launch window
  for (const shot of DIALOGS) {
    for (const theme of ["sombre", "clair"]) {
      const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, colorScheme: theme === "clair" ? "light" : "dark", locale: "fr-FR" });
      const page = await context.newPage();
      page.on("pageerror", (e) => console.log("pageerror:", e.message));
      await page.route(/fonts\.googleapis\.com/, (route) => route.fulfill({ contentType: "text/css", body: fontFaces(base) }));
      const props = { theme, scene: "non-renvoyes" };
      await page.goto(`${base}/Distant.dc.html?props=${encodeURIComponent(JSON.stringify(props))}&setup=${encodeURIComponent(shot.setup)}`);
      await page.waitForSelector("body[data-ready]");
      await page.evaluate(() => document.fonts.ready);
      const clip = await page.evaluate(() => {
        const b = document.querySelector("section[role=dialog]").getBoundingClientRect();
        return { x: b.left - 8, y: b.top - 8, width: b.width + 16, height: b.height + 16 };
      });
      const zoom = path.join(out, `${shot.name}-${theme}.png`);
      await page.screenshot({ path: zoom, clip });
      console.log(zoom);
      await context.close();
    }
  }
  await browser.close();
  server.close();
})();
