// Chromium for the renders: Playwright's own, or else the newest headless shell already in
// ~/.cache/ms-playwright (another project's Playwright may have fetched a later one), so that
// the renders run offline. Scroll bars are shown (headless hides them by default), so that the
// renders show what they take from the layout.
const path = require("path");
const fs = require("fs");
const os = require("os");
const { chromium } = require("playwright");

/** @returns A launched headless Chromium. */
async function launch() {
  // (composited in software, without SwiftShader either: under WSL its GPU process may start
  // and never give a frame, and every render then waits for ever)
  const options = { ignoreDefaultArgs: ["--hide-scrollbars"], args: ["--disable-gpu", "--disable-software-rasterizer"] };
  if (fs.existsSync(chromium.executablePath())) return chromium.launch(options);
  const cache = process.env.PLAYWRIGHT_BROWSERS_PATH || path.join(os.homedir(), ".cache/ms-playwright");
  const shells = fs.existsSync(cache) ? fs.readdirSync(cache).filter((d) => d.startsWith("chromium_headless_shell-")) : [];
  shells.sort((a, b) => Number(b.split("-")[1]) - Number(a.split("-")[1]));
  for (const dir of shells) {
    const exe = path.join(cache, dir, "chrome-headless-shell-linux64/chrome-headless-shell");
    if (fs.existsSync(exe)) return chromium.launch({ ...options, executablePath: exe });
  }
  throw new Error("no Chromium: run `pnpm exec playwright install chromium-headless-shell`");
}

module.exports = { launch };
