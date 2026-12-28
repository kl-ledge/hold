// Captures for Paramètres › Connexions with no connection yet (question M6 of PR 5), drawn from the
// validated Reglages.dc.html: the type step opens by itself (A), and the page after « Annuler » (B).
// Also the coral line of « Tester » refused in SMB because Hold already holds another account on the
// server (question M1), which reuses a validated sentence of the spec.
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

// Shared by A and B: no group, no connection; « Importer depuis Total Commander » is left out
// (abandoned on 2026-12-25).
const common = `
  const byText = (d, sel, t) => Array.from(d.querySelectorAll(sel)).find((e) => e.textContent.trim() === t);
  const dropImport = (d) => { const b = byText(d, 'button', 'Importer depuis Total Commander'); if (b) b.remove(); };
  const list = (d) => d.querySelector('div[style*="padding: 0 8px 12px"]');
  const form = (d) => d.querySelector('div[style*="padding: 20px 32px"]');
  const footer = (d) => d.querySelector('div[style*="padding: 12px 32px"]');
`;

// A: the type step opens by itself, its draft alone in the list (no group header), card 1 focused.
const typeStep = `c => {
  ${common}
  const render = c.renderVals.bind(c);
  c.renderVals = () => {
    const v = render();
    const draft = v.groups.flatMap((g) => g.rows).find((r) => r.name === 'Nouvelle connexion');
    v.groups = [{ name: '__draft', rows: [draft] }];
    v.types = v.types.map((t, i) => ({ ...t, on: i === 0 ? 'true' : 'false', ring: i === 0 ? '0 0 0 1px var(--coral)' : '0 0 0 1px var(--line)' }));
    return v;
  };
  c.after = (d) => {
    dropImport(d);
    const head = byText(d, 'div', '__draft');
    if (head) head.remove();
  };
}`;

// B: after « Annuler » (or with the draft closed): nothing in the list, a short page on the right,
// no footer (nothing to test or apply).
const empty = `c => {
  ${common}
  const render = c.renderVals.bind(c);
  c.renderVals = () => { const v = render(); v.groups = []; return v; };
  c.after = (d) => {
    dropImport(d);
    list(d).innerHTML = '<div style="padding: 10px 10px; font-size: 12px; line-height: 18px; color: var(--ink2)">Aucune connexion enregistrée.</div>';
    form(d).innerHTML = '<div style="display: flex; flex-direction: column; gap: 6px; max-width: 560px">'
      + '<span style="font-size: 16px; font-weight: 600">Aucune connexion</span>'
      + '<span style="color: var(--ink2)">Une connexion garde un serveur, son compte et son dossier de départ. Elle s’ouvre ensuite sous la puce du lecteur (Alt F1, Alt F2).</span>'
      + '<div style="padding-top: 8px"><button style="height: 32px; padding: 0 12px; border-radius: 8px; background: var(--raise)">Nouvelle connexion</button></div>'
      + '<span style="padding-top: 8px; font-size: 12px; color: var(--ink2)">Pour ouvrir un serveur une seule fois, tapez son adresse dans la ligne du chemin du volet : rien n’est enregistré.</span>'
      + '</div>';
    footer(d).remove();
  };
}`;

// M1: « Tester » refused, the sentence of the spec (l.133) without its buttons.
const refusal = `c => {
  const render = c.renderVals.bind(c);
  c.renderVals = () => {
    const v = render();
    v.status = 'Hold est déjà connecté à nas avec NAS\\\\admin.';
    v.statusColor = 'var(--coral)';
    return v;
  };
}`;

const SHOTS = [
  { name: "vide-a-choix-du-type", scene: "type", setup: typeStep },
  { name: "vide-b-apres-annuler", scene: "type", setup: empty },
  { name: "smb-tester-refuse", scene: "smb", setup: refusal, zoom: true },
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
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2, colorScheme: theme === "clair" ? "light" : "dark", locale: "fr-FR" });
      const page = await context.newPage();
      page.on("pageerror", (e) => console.log("pageerror:", e.message));
      await page.route(/fonts\.googleapis\.com/, (route) => route.fulfill({ contentType: "text/css", body: fontFaces(base) }));
      const props = { theme, scene: shot.scene };
      await page.goto(`${base}/Reglages.dc.html?props=${encodeURIComponent(JSON.stringify(props))}&setup=${encodeURIComponent(shot.setup)}`);
      await page.waitForSelector("body[data-ready]");
      await page.evaluate(() => document.fonts.ready);
      const full = path.join(out, `${shot.name}-${theme}.png`);
      await page.screenshot({ path: full });
      console.log(full);
      if (shot.zoom) {
        // the footer: « Tester », the coral line, the buttons
        const clip = await page.evaluate(() => {
          const b = document.querySelector('div[style*="padding: 12px 32px"]').getBoundingClientRect();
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
