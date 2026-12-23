// Renders the states of the lot 1 mockup (docs/mockups/lot-1/Window.dc.html) to PNGs at
// 1280 × 800 and device scale 2, to lay beside the views' renders (window.cjs). A state with a
// `mockup` renders a canvas mockup instead (canvas/Main.dc.html, canvas/Prototype.dc.html: 1440 × 900,
// dark only), its `setup` setting the component's state before it renders; or a lot's mockup
// (lot-5/Recherche.dc.html: 1280 × 800, dark and light, `themes`), with `props` of its own.
// Usage: pnpm --filter @hold/app build && node tools/render/mockup.cjs <outDir> [theme=dark|light] [state…]
// The mockup is a template (`sc-if`, `sc-for`, `{{…}}`) driven by its own `Component`, whose
// runtime (support.js) is not in the repository: a stand-in runs it with the artboard's
// attributes and expands the template (Berth's tools/render/mockup-cc.cjs). It asks Google Fonts
// for Geist; Hold's own font files stand in, offline.
const path = require("path");
const fs = require("fs");
const http = require("http");
const { launch } = require("./browser.cjs");
const { STATES } = require("./states.cjs");

const root = path.resolve(__dirname, "../..");
const [outDir, theme = "dark", ...only] = process.argv.slice(2);
if (!outDir) throw new Error("usage: mockup.cjs <outDir> [theme] [state…]");
fs.mkdirSync(outDir, { recursive: true });
const mockups = path.join(root, "docs/mockups");
const fonts = path.join(root, "apps/hold/dist/assets");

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
        const out = document.createDocumentFragment();
        const items = tag === "sc-if"
          ? (run(child.getAttribute("value").slice(2, -2), scope) ? [scope] : [])
          : run(child.getAttribute("list").slice(2, -2), scope).map((item) => ({ ...scope, [child.getAttribute("as")]: item }));
        for (const inner of items) {
          const copy = child.cloneNode(true);
          expand(copy, inner);
          out.append(...copy.childNodes);
        }
        child.replaceWith(out);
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
  for (const shot of STATES.filter((s) => only.length === 0 || only.includes(s.name))) {
    if (shot.mockup && !shot.mockup.themes && theme !== "dark") {
      console.log(`${shot.name}: ${shot.mockup.file} is dark only`);
      continue;
    }
    const props = {
      theme: theme === "dark" ? "sombre" : "clair",
      state: shot.state,
      hidden: !!shot.hidden,
      ...(shot.popup && { popup: shot.popup }),
      ...(shot.update && { update: shot.update }),
      ...(shot.split && { split: true }),
      ...(shot.popupPane && { popupPane: shot.popupPane }),
      ...shot.mockup?.props,
    };
    const file = shot.mockup ? shot.mockup.file : "lot-1/Window.dc.html";
    // (the canvas mockups are 1440 × 900; the lot mockups, as lot 1's, 1280 × 800)
    const [width, height] = shot.mockup && shot.mockup.file.startsWith("canvas/") ? [1440, 900] : [1280, 800];
    const setup = shot.mockup?.setup ? `&setup=${encodeURIComponent(shot.mockup.setup)}` : "";
    const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme: theme, locale: "fr-FR" });
    const page = await context.newPage();
    page.on("pageerror", (e) => console.log("pageerror:", e.message));
    await page.route(/fonts\.googleapis\.com/, (route) => route.fulfill({ contentType: "text/css", body: fontFaces(base) }));
    await page.goto(`${base}/${file}?props=${encodeURIComponent(JSON.stringify(props))}${setup}`);
    await page.waitForSelector("body[data-ready]");
    await page.evaluate(() => document.fonts.ready);
    const png = path.join(outDir, `mockup-${shot.name}-${theme}.png`);
    await page.screenshot({ path: png });
    console.log(png);
    await context.close();
  }
  await browser.close();
  server.close();
})();
