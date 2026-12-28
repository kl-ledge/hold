// Captures for the question asked when Hold closes with F4 copies changed and not sent back
// (spec, « Copies temporaires et F4 », À la fermeture), drawn from the validated Distant.dc.html
// (scene « non-renvoyes »): only the dialog changes.
// Usage: node render.cjs <fontsDir>   (fontsDir: Hold's built assets, apps/hold/dist/assets)
// Like tools/render/mockup.cjs, a stand-in runs the component (support.js is not in the repo).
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

// The dialogs, in the shape of the validated « Modifications non renvoyées » (unsent) one.
const dialog = (m) => `c => {
  const modal = c.modal.bind(c);
  c.modal = (n) => {
    if (n !== 'unsent') return modal(n);
    const m = ${JSON.stringify(m)};
    m.rows = m.rows.map((r) => (r.text ? { after: "", ...r } : r));
    m.buttons = m.buttons.map(([t, kind, x]) => c.btn(t, kind, x));
    return m;
  };
}`;

const KEEP = "« Garder la copie » la laisse sur ce PC : Hold vous la remontrera au prochain lancement.";

const SHOTS = [
  // one copy: the sentence of the spec, the box of the launch window, three answers
  { name: "1-une-copie", setup: dialog({ title: "nginx.conf modifié n'a pas été renvoyé à vps-prod", width: "520px", warn: true, rows: [
      { box: [{ k: "Fichier", v: "nginx.conf · modifié à 09:41", color: "var(--ink)" }, { k: "Vers", v: "sftp://vps-prod/etc/nginx/nginx.conf", color: "var(--ink)" }, { k: "Copie", v: "%LOCALAPPDATA%\\Hold\\Édition\\e7f2\\nginx.conf", color: "var(--ink2)" }] },
      { text: KEEP }],
    buttons: [["Abandonner les changements…", "quiet", { mr: "auto" }], ["Garder la copie"], ["Renvoyer", "primary"]] }) },
  // several copies: one window for all of them
  { name: "2-plusieurs-copies", setup: dialog({ title: "3 fichiers modifiés n'ont pas été renvoyés", width: "560px", warn: true, rows: [
      { box: [{ k: "", v: "nginx.conf · à vps-prod · modifié à 09:41", color: "var(--ink)" }, { k: "", v: "site.conf · à vps-prod · modifié à 09:52", color: "var(--ink)" }, { k: "", v: "notes.md · à ovh-perso · modifié à 10:03", color: "var(--ink)" }] },
      { text: "« Garder les copies » les laisse sur ce PC : Hold vous les remontrera au prochain lancement." }],
    buttons: [["Abandonner les changements…", "quiet", { mr: "auto" }], ["Garder les copies"], ["Tout renvoyer", "primary"]] }) },
  // the confirmation of « Abandonner les changements… »
  { name: "3-confirmer-abandon", setup: dialog({ title: "Abandonner les changements de nginx.conf ?", width: "460px", warn: true, rows: [
      { text: "La copie modifiée sera effacée. vps-prod garde nginx.conf tel qu'il était avant vos changements." }],
    buttons: [["Abandonner les changements", "plain", { color: "var(--coral)", mr: "auto" }], ["Annuler", "primary"]] }) },
  { name: "4-confirmer-abandon-plusieurs", setup: dialog({ title: "Abandonner les changements des 3 fichiers ?", width: "460px", warn: true, rows: [
      { text: "Les 3 copies modifiées seront effacées. vps-prod et ovh-perso gardent ces fichiers tels qu'ils étaient avant vos changements." }],
    buttons: [["Abandonner les changements", "plain", { color: "var(--coral)", mr: "auto" }], ["Annuler", "primary"]] }) },
];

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
      const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, colorScheme: theme === "clair" ? "light" : "dark", locale: "fr-FR" });
      const page = await context.newPage();
      page.on("pageerror", (e) => console.log("pageerror:", e.message));
      await page.route(/fonts\.googleapis\.com/, (route) => route.fulfill({ contentType: "text/css", body: fontFaces(base) }));
      const props = { theme, scene: "non-renvoyes" };
      await page.goto(`${base}/Distant.dc.html?props=${encodeURIComponent(JSON.stringify(props))}&setup=${encodeURIComponent(shot.setup)}`);
      await page.waitForSelector("body[data-ready]");
      await page.evaluate(() => document.fonts.ready);
      const full = path.join(out, `${shot.name}-${theme}.png`);
      await page.screenshot({ path: full });
      console.log(full);
      {
        // the dialog
        const clip = await page.evaluate(() => {
          const b = document.querySelector("section[role=dialog]").getBoundingClientRect();
          return { x: b.left, y: b.top - 8, width: b.width, height: b.height + 16 };
        });
        const zoom = path.join(out, `zoom-${shot.name}-${theme}.png`);
        await page.screenshot({ path: zoom, clip });
        console.log(zoom);
      }
      await context.close();
    }
  }
  await browser.close();
  server.close();
})();
