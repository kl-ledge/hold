// Captures for « Remplacer » without a safe replace: FTP without a safe rename (spec, l.311) and S3
// without conditions nor versions (l.314). Drawn from the validated Distant.dc.html; only the dialog changes.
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


// A dialog in the shape of the validated ones (Distant.dc.html), put over a scene.
// rows: { text } | { box: [{ k, v, color }] } | { check, on }; buttons: [text, kind, extra]
const dialog = (m, swap) => `c => {
  const render = c.renderVals.bind(c);
  c.renderVals = () => {
    const v = render();
    const m = ${JSON.stringify(m)};
    m.rows = m.rows.map((r) => (r.text !== undefined ? { mono: '', after: '', ...r } : r.check ? { ...r, ...c.rowCheck(r.check, r.on) } : r));
    m.buttons = m.buttons.map(([t, kind, x]) => c.btn(t, kind, x));
    v.modal = m;
    return v;
  };
  c.after = (d) => {
    const swap = ${JSON.stringify(swap || [])};
    const walk = d.createTreeWalker(d.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) for (const [a, b] of swap) if (walk.currentNode.data.includes(a)) walk.currentNode.data = walk.currentNode.data.split(a).join(b);
  };
}`;
// The copy dialog of the validated scene « copier », pointed at ovh-perso: only the last line changes.
const copyTo = (dest, line) => `c => {
  const modal = c.modal.bind(c);
  c.modal = (n) => {
    const m = modal(n);
    if (n !== 'copy') return m;
    m.rows[1].cells[0].v = ${JSON.stringify(dest)};
    m.rows[3].text = ${JSON.stringify(line)};
    return m;
  };
}`;

const box = (names) => ({ box: names.map((v) => ({ k: "", v, color: "var(--ink)" })) });
const SAFE = "« Garder les deux » est sans risque : le nouveau prend un autre nom.";
const FTP_LINE = "Sur ovh-perso, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé.";
const S3_ONE = "aws-compat ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. Si photo.jpg change entre cette question et la fin de l'envoi, ce changement sera perdu.";
const S3_MANY = "aws-compat ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. Si l'un de ces fichiers change entre cette question et la fin de l'envoi, ce changement sera perdu.";
const S3_F4 = "aws-compat ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. Si nginx.conf change entre cette question et la fin de l'envoi, ce changement sera perdu.";
const B1 = [["Remplacer", "quiet", { mr: "auto" }], ["Garder les deux"], ["Annuler", "primary"]];
const B3 = [["Remplacer les 3", "quiet", { mr: "auto" }], ["Garder les deux"], ["Annuler", "primary"]];
const BF4 = [["Remplacer", "quiet", { mr: "auto" }], ["Annuler", "primary"]];
const AWS = [["aws-perso", "aws-compat"]];

const SHOTS = [
  // FTP without a safe rename (current release)
  { name: "ftp-1-fenetre-copier", scene: "copier", setup: copyTo("ftp://ovh-perso/www/", FTP_LINE) },
  { name: "ftp-2-remplacer-un", scene: "ftp", setup: dialog({ title: "Remplacer sur ovh-perso", width: "480px", warn: true,
      rows: [{ text: FTP_LINE }, box(["index.php · 18,6 Ko · du 22/12/2026 à 18:40"]), { text: SAFE }], buttons: B1 }) },
  { name: "ftp-3-remplacer-plusieurs", scene: "ftp", setup: dialog({ title: "Remplacer 3 fichiers sur ovh-perso", width: "480px", warn: true,
      rows: [{ text: FTP_LINE }, box(["index.php", "robots.txt", "sitemap.xml"]), { text: SAFE }], buttons: B3 }) },
  { name: "ftp-4-renvoi-f4", scene: "ftp", setup: dialog({ title: "Remplacer sur ovh-perso", width: "480px", warn: true,
      rows: [{ text: FTP_LINE }, box(["index.php · renvoi de la copie modifiée"]), { check: "Ne plus demander pour index.php jusqu'à la fin de cette édition", on: false }], buttons: BF4 }) },
  // S3 without conditions nor versions (next release)
  { name: "s3-1-remplacer-un", scene: "s3", swap: AWS, setup: null, m: { title: "Remplacer sur aws-compat", width: "480px", warn: true,
      rows: [{ text: S3_ONE }, box(["photo.jpg · 4,1 Mo · du 21/12/2026 à 20:14"]), { text: SAFE }], buttons: B1 } },
  { name: "s3-2-remplacer-plusieurs", scene: "s3", swap: AWS, m: { title: "Remplacer 3 fichiers sur aws-compat", width: "480px", warn: true,
      rows: [{ text: S3_MANY }, box(["photo.jpg", "IMG_4102.jpg", "IMG_4103.jpg"]), { text: SAFE }], buttons: B3 } },
  { name: "s3-3-renvoi-f4", scene: "s3", swap: AWS, m: { title: "Remplacer sur aws-compat", width: "480px", warn: true,
      rows: [{ text: S3_F4 }, box(["nginx.conf · renvoi de la copie modifiée"]), { check: "Ne plus demander pour nginx.conf jusqu'à la fin de cette édition", on: false }], buttons: BF4 } },
];
for (const s of SHOTS) if (s.m) s.setup = dialog(s.m, s.swap);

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
      const props = { theme, scene: shot.scene };
      await page.goto(`${base}/Distant.dc.html?props=${encodeURIComponent(JSON.stringify(props))}&setup=${encodeURIComponent(shot.setup)}`);
      await page.waitForSelector("body[data-ready]");
      await page.evaluate(() => document.fonts.ready);
      const full = path.join(out, `${shot.name}-${theme}.png`);
      await page.screenshot({ path: full });
      const clip = await page.evaluate(() => {
        const b = document.querySelector("section[role=dialog]").getBoundingClientRect();
        return { x: b.left - 8, y: b.top - 8, width: b.width + 16, height: b.height + 16 };
      });
      const zoom = path.join(out, `zoom-${shot.name}-${theme}.png`);
      await page.screenshot({ path: zoom, clip });
      console.log(full);
      await context.close();
    }
  }
  await browser.close();
  server.close();
})();
