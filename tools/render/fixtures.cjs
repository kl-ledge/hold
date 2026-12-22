// Pictures for the hold-icon protocol in the renders: headless Chromium has no shell, so a
// key is painted here as the mockup draws its row (the folder, the page, the mockup's
// thumbnails), with the app's own stylesheet and theme. A render of the views then lays
// over the mockup's: a picture that moves something shows in the comparison.
const fs = require("fs");
const path = require("path");
const { THUMBS, thumbOf } = require("./states.cjs");

const root = path.resolve(__dirname, "../..");
const FOLDER = '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>';
const PAGE = '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/>';

/**
 * The markup of a key's picture, at the size the key asks for, as the shell would answer it:
 * a square of its size for an icon (16 in Details; 72 in Icons, the mockup's folder, with its
 * page 56 within it), the mockup's thumbnail fitted in the key's box (96 × 80)
 * with its shape kept. A key asking for the wrong size gives a picture the view scales, and
 * the comparison with the mockup shows it.
 * @param key - A row's key.
 * @returns `{ html }`, or null for a key the mockup has no picture for.
 */
function markup(key) {
  const [kind, what, size] = key.split(":");
  const square = (n, inner) => `<div id="pic" style="width:${n}px;height:${n}px;display:grid;place-items:center">${inner}</div>`;
  if (kind === "t") {
    const n = Number(size);
    const big = n > 16;
    // the mockup's icon in Icons: the folder fills its 72 px, the page is 56
    const s = (part) => (big ? Math.round((n * part) / 72) : n);
    if (what === ".folder") {
      return {
        html: square(
          n,
          `<svg width="${s(72)}" height="${s(72)}" viewBox="0 0 24 24" class="hold-icon-folder" fill-opacity="${big ? 0.9 : 0.85}">${FOLDER}</svg>`,
        ),
      };
    }
    return {
      html: square(
        n,
        `<svg width="${s(56)}" height="${s(56)}" viewBox="0 0 24 24" class="hold-icon-file" stroke-width="${big ? 1.2 : 1.8}">${PAGE}</svg>`,
      ),
    };
  }
  const name = kind === "m" && thumbOf(key);
  if (!name) return null;
  const t = THUMBS[name];
  const [bw, bh] = size.split("x").map(Number);
  const k = Math.min(1, bw / t.width, bh / t.height);
  const [w, h] = [Math.round(t.width * k), Math.round(t.height * k)];
  const badge = t.video
    ? '<span style="position:absolute;left:4px;bottom:4px;padding:0 4px;border-radius:3px;background:rgba(0,0,0,.6);color:#fff;font-size:10px;line-height:14px">0:42</span>'
    : "";
  return {
    html: `<div id="pic" style="position:relative;width:${w}px;height:${h}px;border-radius:4px;overflow:hidden;background:${t.tint}"><svg width="100%" height="100%" viewBox="0 0 96 64" preserveAspectRatio="none"><circle cx="70" cy="18" r="8" fill="#ffffff" fill-opacity=".35"/><path d="M0 64 L28 30 L46 48 L62 36 L96 64Z" fill="#000000" fill-opacity=".28"/></svg>${badge}</div>`,
  };
}

/**
 * A painter of keys for one render: a page of its own with the app's stylesheet and theme.
 * @param browser - Chromium.
 * @param base - The address the built views are served at.
 * @param theme - dark or light.
 * @returns `paint(key, scale)`, giving PNG bytes or null.
 */
async function painter(browser, base, theme) {
  const css = fs.readdirSync(path.join(root, "apps/hold/dist/assets")).find((f) => f.endsWith(".css"));
  const pages = new Map();
  let queue = Promise.resolve();
  const pageAt = async (scale) => {
    if (!pages.has(scale)) {
      const context = await browser.newContext({ deviceScaleFactor: scale });
      const page = await context.newPage();
      await page.goto(`${base}/index.html?theme=${theme}`);
      await page.setContent(
        `<html data-theme="${theme}"><head><link rel="stylesheet" href="${base}/assets/${css}"></head><body style="margin:0;background:transparent"></body></html>`,
      );
      pages.set(scale, page);
    }
    return pages.get(scale);
  };
  const paint = async (key, scale) => {
    const m = markup(key);
    if (!m) return null;
    const page = await pageAt(scale);
    await page.evaluate((html) => (document.body.innerHTML = html), m.html);
    await page.evaluate(() => document.fonts.ready);
    return page.locator("#pic").screenshot({ omitBackground: true });
  };
  return (key, scale) => {
    const next = queue.then(() => paint(key, scale));
    queue = next.catch(() => null);
    return next;
  };
}

/** What the `hold-view` protocol and `preview_text` answer for the lot 4 states. */
const views = {
  /** The image of the mockup's viewer, taken from canvas/Apercu.dc.html. */
  image: () => {
    const mockup = fs.readFileSync(path.join(root, "docs/mockups/canvas/Apercu.dc.html"), "utf8");
    const svg = /<svg role="img"[\s\S]*?<\/svg>/.exec(mockup)[0];
    return svg.replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" ');
  },
  /** Page `n` of a PDF: a white A4 sheet of grey lines. */
  page: (n) => {
    const lines = Array.from(
      { length: 30 },
      (_, i) => `<rect x="90" y="${170 + i * 28}" width="${i % 6 === 5 ? 320 : 614}" height="9" fill="#c8c8c8"/>`,
    );
    return `<svg xmlns="http://www.w3.org/2000/svg" width="794" height="1123"><rect width="794" height="1123" fill="#fff"/><text x="90" y="120" font-family="sans-serif" font-size="32" fill="#222">Page ${n + 1}</text>${lines.join("")}</svg>`;
  },
  /** The text: this repository's AGENTS.md. */
  text: () => fs.readFileSync(path.join(root, "AGENTS.md"), "utf8"),
};

module.exports = { painter, views };
