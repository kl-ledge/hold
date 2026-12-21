// Chromium for the renders: Playwright's own, or else the newest headless shell already in
// ~/.cache/ms-playwright (another project's Playwright may have fetched a later one), so that
// the renders run offline.
const path = require("path");
const fs = require("fs");
const os = require("os");
const { chromium } = require("playwright");

/** @returns A launched headless Chromium. */
async function launch() {
  if (fs.existsSync(chromium.executablePath())) return chromium.launch();
  const cache = process.env.PLAYWRIGHT_BROWSERS_PATH || path.join(os.homedir(), ".cache/ms-playwright");
  const shells = fs.existsSync(cache) ? fs.readdirSync(cache).filter((d) => d.startsWith("chromium_headless_shell-")) : [];
  shells.sort((a, b) => Number(b.split("-")[1]) - Number(a.split("-")[1]));
  for (const dir of shells) {
    const exe = path.join(cache, dir, "chrome-headless-shell-linux64/chrome-headless-shell");
    if (fs.existsSync(exe)) return chromium.launch({ executablePath: exe });
  }
  throw new Error("no Chromium: run `pnpm exec playwright install chromium-headless-shell`");
}

module.exports = { launch };
