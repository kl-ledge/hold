// Lays the views' renders (window.cjs) under the mockup's (mockup.cjs), region by region at
// device scale 2, to check alignments and sizes by eye.
// Usage: node tools/render/compare.cjs <outDir> [theme=dark|light] [state…]
// (outDir holds app-<state>-<theme>.png and mockup-<state>-<theme>.png)
const path = require("path");
const fs = require("fs");
const { launch } = require("./browser.cjs");
const { STATES } = require("./states.cjs");

const [outDir, theme = "dark", ...only] = process.argv.slice(2);
if (!outDir) throw new Error("usage: compare.cjs <outDir> [theme] [state…]");

/** Regions in CSS pixels of the 1280 × 800 window. */
const REGIONS = {
  haut: { x: 200, y: 0, width: 1080, height: 150 },
  lignes: { x: 200, y: 110, width: 620, height: 260 },
  colonnes: { x: 700, y: 110, width: 580, height: 260 },
  bas: { x: 200, y: 700, width: 1080, height: 100 },
  côté: { x: 0, y: 30, width: 260, height: 260 },
};

(async () => {
  const browser = await launch();
  const page = await browser.newPage({ deviceScaleFactor: 1 });
  for (const shot of STATES.filter((s) => only.length === 0 || only.includes(s.name))) {
    // (lot 5: the title bar and the list under its field)
    const regions = shot.whole
      ? { volet: { x: 0, y: 0, width: 760, height: 800 }, haut: REGIONS.haut }
      : shot.ops5
        ? { recherche: { x: 0, y: 0, width: 760, height: 620 }, haut: REGIONS.haut }
        : REGIONS;
    const files = ["mockup", "app"].map((kind) => path.join(outDir, `${kind}-${shot.name}-${theme}.png`));
    if (!files.every((f) => fs.existsSync(f))) continue;
    const [mock, app] = files.map((f) => `data:image/png;base64,${fs.readFileSync(f).toString("base64")}`);
    for (const [region, r] of Object.entries(regions)) {
      const w = r.width * 2;
      const h = r.height * 2;
      const crop = (src) =>
        `<div style="position:relative;width:${w}px;height:${h}px;overflow:hidden;outline:1px solid #888"><img src="${src}" style="position:absolute;left:${-r.x * 2}px;top:${-r.y * 2}px;width:2560px;height:1600px"></div>`;
      const html = `<body style="margin:0;padding:8px;background:#777;font:14px sans-serif;color:#fff">
        <div>maquette · ${shot.name} · ${region}</div>${crop(mock)}<div style="margin-top:6px">vues</div>${crop(app)}</body>`;
      await page.setViewportSize({ width: w + 16, height: 2 * h + 60 });
      await page.setContent(html);
      await page.waitForFunction(() => [...document.images].every((i) => i.complete));
      const file = path.join(outDir, `compare-${shot.name}-${region}-${theme}.png`);
      await page.screenshot({ path: file, fullPage: true });
      console.log(file);
    }
  }
  await browser.close();
})();
