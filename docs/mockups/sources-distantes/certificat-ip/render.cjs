// Captures for the Certificat window reached by an IP address that the certificate does not name
// (question of hold-pc, feat/remote-tls-ip): « Nom » lists the certificate's IP addresses too.
// Drawn from the validated Distant.dc.html (scene « certificat »), patching only the dialog.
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

// A certificate issued for srv.exemple.lan and 192.0.2.10, reached at 192.0.2.99 (typed address).
// « Nom » lists every name of the certificate, host names then IP addresses, as the certificate
// orders them, all of them (the box wraps); the reason names the first three, then « et N autres ».
const cert = (names, reason) => `c => {
  const modal = c.modal.bind(c);
  c.modal = (n) => {
    const m = modal(n);
    if (n !== 'cert') return m;
    m.title = 'Le certificat de 192.0.2.99 n\\'est pas valide';
    m.rows[0].text = ${JSON.stringify(reason)};
    const box = m.rows[1].box;
    box[0].v = ${JSON.stringify(names)};
    box[0].color = 'var(--coral)';
    box[1].v = 'du 02/10/2026 au 31/12/2027';
    box[1].color = 'var(--ink)';
    return m;
  };
  c.after = (d) => {
    const swap = [['Connexion à ovh-perso…', 'Connexion à 192.0.2.99…'], ['moi@ftp.cluster0.exemple.fr:21', 'moi@192.0.2.99:21']];
    const walk = d.createTreeWalker(d.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) for (const [a, b] of swap) if (walk.currentNode.data.includes(a)) walk.currentNode.data = walk.currentNode.data.split(a).join(b);
  };
}`;

const TAIL = " Hold ne s'est pas connecté, et ne passe jamais en FTP sans chiffrement à votre place.";
const SHOTS = [
  { name: "certificat-ip", setup: cert("srv.exemple.lan, 192.0.2.10",
    "Le certificat est émis pour srv.exemple.lan et 192.0.2.10, pas pour 192.0.2.99." + TAIL) },
  { name: "certificat-ip-beaucoup", setup: cert("srv.exemple.lan, www.exemple.lan, ftp.exemple.lan, 192.0.2.10, 192.0.2.11",
    "Le certificat est émis pour srv.exemple.lan, www.exemple.lan, 192.0.2.10 et 2 autres, pas pour 192.0.2.99." + TAIL) },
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
      const props = { theme, scene: "certificat" };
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
