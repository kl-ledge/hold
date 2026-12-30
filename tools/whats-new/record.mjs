// Copyright the kl-ledge authors (https://kl-ledge.dev). Apache License 2.0: see https://github.com/kl-ledge/ledge/blob/main/LICENSE.
// From Ledge apps/site/capture/zz-rec.ts and docs/whats-up/frame.ts at f2a791e96, adapted for Hold.

// `pnpm whats-new:record <x.y.z> <id>`: films a clip of « Quoi de neuf » in the built views (pnpm --filter @hold/app build),
// over the fake bridge of tools/render. The story is apps/hold/whats-new/<x.y.z>/<id>.story.mjs; the clip (<id>.webm), its
// still picture (<id>.webp) and its length (`seconds` in notes.json) are written beside it, once the take is known to be good:
// a refused one changes nothing there. Needs ffmpeg and ffprobe.
//
// A story exports `state`, a state of tools/render/states.cjs (its `size` is the window's), and a default function given:
// - `page`, the window, drawn; `wait(ms)`;
// - `shot`, the camera: `start(at, caption)` begins the clip, `look(at)` glides, `caption(text)` says the step,
//   `still()` takes the still picture there and not from the clip's first image;
// - `pointer`, the mouse seen in the clip: `park(x, y)`, `to`, `over`, `click`;
// - `bridge`, Rust's side: `on(command, answer)` answers what the views ask; `publish(next)` hands over the next snapshot.
// The clip ends with the function. One short sentence a step, 1.5 s to read it plus 0.5 s per five words; it covers nothing it
// explains. Invented names only.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { MAX_SECONDS, checkFolder, fileProblem } from "./check.mjs";

const require = createRequire(import.meta.url);
const { launch } = require("../render/browser.cjs");
const { STATES } = require("../render/states.cjs");
const { openContext, openWindow, sceneOf, serve, server } = require("../render/window.cjs");

/** The clip's size, a frame of the window at its own size: the page's stage is 16:10. */
const FRAME = { w: 864, h: 540 };
/** The captions' size, in the frame. */
const CAPTION_PX = 18;
/** The clips are dark, whatever the theme of the Hold that shows them. */
const THEME = "dark";

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/**
 * Draws a white arrow that follows the mouse, and a ripple on each press: a screencast has no pointer. Call before the page
 * opens.
 * @param page - The window.
 */
async function installCursor(page) {
  await page.addInitScript(() => {
    const boot = () => {
      const arrow = document.createElement("div");
      arrow.style.cssText =
        "position:fixed;left:0;top:0;width:22px;height:24px;z-index:2147483647;pointer-events:none;will-change:transform;transform:translate(-50px,-50px);filter:drop-shadow(0 1px 2px rgba(0,0,0,.55))";
      arrow.innerHTML =
        '<svg xmlns="http://www.w3.org/2000/svg" width="22" height="24" viewBox="0 0 22 24"><path d="M2 1.5 L2 18.5 L6.6 14.4 L9.7 21.6 L12.6 20.3 L9.5 13.3 L15.6 13.3 Z" fill="#fff" stroke="#141414" stroke-width="1.4" stroke-linejoin="round"/></svg>';
      document.documentElement.append(arrow);
      const place = (e) => (arrow.style.transform = `translate(${e.clientX - 2}px,${e.clientY - 1.5}px)`);
      window.addEventListener("mousemove", place, true);
      // (a drag and drop of the page moves no mouse)
      window.addEventListener("dragover", place, true);
      // (nor does a screencast show what is dragged, which Windows draws under the pointer)
      window.addEventListener("dragstart", (e) => {
        const box = e.target.getBoundingClientRect();
        const ghost = e.target.cloneNode(true);
        ghost.removeAttribute("data-id");
        ghost.removeAttribute("data-drop");
        ghost.style.cssText = `position:fixed;left:0;top:0;width:${box.width}px;height:${box.height}px;opacity:.85;border-radius:8px;background:#3a3630;z-index:2147483645;pointer-events:none`;
        const [x, y] = [e.clientX - box.x, e.clientY - box.y];
        const follow = (e) => (ghost.style.transform = `translate(${e.clientX - x}px,${e.clientY - y}px)`);
        follow(e);
        e.target.parentElement.append(ghost);
        window.addEventListener("dragover", follow, true);
        const end = () => {
          ghost.remove();
          window.removeEventListener("dragover", follow, true);
          for (const over of ["drop", "dragend"]) window.removeEventListener(over, end, true);
        };
        for (const over of ["drop", "dragend"]) window.addEventListener(over, end, true);
      });
      window.addEventListener(
        "mousedown",
        (e) => {
          place(e);
          const ring = document.createElement("div");
          ring.style.cssText = `position:fixed;left:${e.clientX - 16}px;top:${e.clientY - 16}px;width:32px;height:32px;border-radius:50%;border:2px solid rgba(255,255,255,.9);background:rgba(255,255,255,.18);z-index:2147483646;pointer-events:none`;
          document.documentElement.append(ring);
          const ripple = ring.animate(
            [
              { transform: "scale(.25)", opacity: 1 },
              { transform: "scale(1.25)", opacity: 0 },
            ],
            { duration: 480, easing: "ease-out" },
          );
          ripple.onfinish = () => ring.remove();
        },
        true,
      );
    };
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
    else boot();
  });
}

/** The mouse, moved smoothly. It stays in the frame: a move that ends out of it stops the recording. */
class Pointer {
  constructor(page, area) {
    this.page = page;
    this.area = area;
  }
  /** Puts it at `x`, `y` at once: before the clip starts. */
  async park(x, y) {
    await this.page.mouse.move(x, y);
    this.x = x;
    this.y = y;
  }
  async to(x, y, ms = 750) {
    // By the clock, not by a step count: a page slow to answer a move still gets there in `ms`.
    const [x0, y0, t0] = [this.x, this.y, Date.now()];
    for (;;) {
      const t = Math.min(1, (Date.now() - t0) / ms);
      const e = t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2;
      await this.page.mouse.move(x0 + (x - x0) * e, y0 + (y - y0) * e);
      if (t >= 1) break;
      await sleep(10);
    }
    this.x = x;
    this.y = y;
    const f = this.area();
    if (x < f.x || y < f.y || x > f.x + FRAME.w - 16 || y > f.y + FRAME.h - 22) throw new Error(`the pointer leaves the frame, at ${x}, ${y}`);
  }
  async over(locator, ms) {
    const b = await locator.boundingBox();
    if (!b) throw new Error(`the pointer looks for ${locator}, not on screen`);
    await this.to(Math.round(b.x + b.width / 2), Math.round(b.y + b.height / 2), ms);
  }
  async click(locator, ms) {
    await this.over(locator, ms);
    await sleep(220);
    await this.page.mouse.down();
    await sleep(90);
    await this.page.mouse.up();
  }
}

/** The smallest rectangle that holds `at`: a rectangle of the page, an element, or several. */
async function boxOf(at) {
  if ("width" in at) return at;
  const boxes = await Promise.all([at].flat().map((locator) => locator.boundingBox()));
  if (boxes.includes(null)) throw new Error("the camera looks for an element that is not on screen");
  const x = Math.min(...boxes.map((b) => b.x));
  const y = Math.min(...boxes.map((b) => b.y));
  return { x, y, width: Math.max(...boxes.map((b) => b.x + b.width)) - x, height: Math.max(...boxes.map((b) => b.y + b.height)) - y };
}

/** One edge of the crop over time, as an ffmpeg expression of `t`: from `from`, then each move eased in and out. */
function cropExpression(from, moves, axis) {
  let expression = String(from);
  let at = from;
  for (const move of moves) {
    const p = `clip((t-${move.t.toFixed(3)})/${(move.ms / 1000).toFixed(3)},0,1)`;
    if (move[axis] !== at) expression += `+(${move[axis] - at})*${p}*${p}*(3-2*${p})`;
    at = move[axis];
  }
  return expression;
}

/** Films the 864 × 540 frame of the page, which glides from one place to the next with its caption. */
class Shot {
  constructor(page, frames) {
    this.page = page;
    this.dir = frames;
    this.frames = [];
    this.moves = [];
  }
  /** The frame around `at`, kept in the page. A target it cannot hold is cut, and said: look at what the cut hides. */
  async place(at) {
    const b = await boxOf(at);
    const view = this.page.viewportSize();
    if (b.width > FRAME.w || b.height > FRAME.h)
      console.warn(`frame: ${Math.round(b.width)} × ${Math.round(b.height)} is cut by the ${FRAME.w} × ${FRAME.h} frame`);
    const clamp = (v, max) => Math.round(Math.min(Math.max(v, 0), max));
    return { x: clamp(b.x + b.width / 2 - FRAME.w / 2, view.width - FRAME.w), y: clamp(b.y + b.height / 2 - FRAME.h / 2, view.height - FRAME.h) };
  }
  /** The frame now, in the page: where the pointer may go. */
  area() {
    return this.frame;
  }
  /** Draws the caption: `text` (`null` keeps it), moved in `ms` with the frame. */
  async draw(text, ms) {
    // (no line ends at a hyphen, « ajoutez-en »)
    const whole = text?.replaceAll("-", "-\u2060") ?? null;
    const { x, y, width, height } = this.inside ?? { ...this.frame, width: FRAME.w, height: FRAME.h };
    await this.page.evaluate(
      ([text, x, y, wide, px, ms]) => {
        let el = document.getElementById("whats-new-caption");
        if (!el) {
          el = Object.assign(document.createElement("div"), { id: "whats-new-caption" });
          el.style.cssText =
            "position:fixed;transform:translate(-50%,-100%);z-index:2147483646;box-sizing:border-box;width:max-content;padding:8px 16px;border-radius:10px;" +
            `background:rgba(20,18,16,.92);color:#fff;font:500 ${px}px/1.35 "Geist",sans-serif;text-align:center;text-wrap:balance;` +
            "pointer-events:none;box-shadow:0 0 0 1px rgba(255,255,255,.14),0 4px 16px rgba(0,0,0,.45)";
          document.body.append(el);
        }
        // (this curve is the camera's own, 3p² - 2p³: the caption stands still in the frame)
        const curve = `${ms}ms cubic-bezier(.33333,0,.66667,1)`;
        el.style.transition = `left ${curve}, top ${curve}`;
        el.style.maxWidth = `${wide}px`;
        el.style.left = `${x}px`;
        el.style.top = `${y}px`;
        if (text !== null) el.textContent = text;
      },
      [whole, x + width / 2, y + height - 14, width - 32, CAPTION_PX, ms],
    );
  }
  /**
   * The step's caption, at the bottom of the frame; `inside`: at the bottom of this element or rectangle of the page, where
   * nothing is hidden.
   */
  async caption(text, { inside = null } = {}) {
    this.inside = inside && (await boxOf(inside));
    await this.draw(text, 0);
  }
  /** Begins the clip on `at`, its first caption already there: the still picture is this image, unless `still` takes another. */
  async start(at, text, where) {
    this.frame = await this.place(at);
    this.first = this.frame;
    await this.caption(text, where);
    await sleep(300);
    const cdp = await this.page.context().newCDPSession(this.page);
    cdp.on("Page.screencastFrame", ({ data, metadata, sessionId }) => {
      const file = join(this.dir, `${String(this.frames.length).padStart(5, "0")}.jpg`);
      this.frames.push({ file, t: metadata.timestamp });
      writeFileSync(file, Buffer.from(data, "base64"));
      cdp.send("Page.screencastFrameAck", { sessionId }).catch(() => {});
    });
    await cdp.send("Page.startScreencast", { format: "jpeg", quality: 95, everyNthFrame: 1 });
    this.cdp = cdp;
  }
  /** Glides the frame, its caption with it, onto `at` in `ms`; back once there. */
  async look(at, ms = 900) {
    const next = await this.place(at);
    if (next.x === this.frame.x && next.y === this.frame.y) return;
    this.frame = next;
    this.moves.push({ t: Date.now() / 1000, ...next, ms });
    await this.draw(null, ms);
    await sleep(ms + 60);
  }
  /** The still picture is what the clip shows now. */
  still() {
    this.picture = { file: this.frames.at(-1).file, ...this.frame };
  }
  /** Ends the clip and writes `<to>.webm` and `<to>.webp`. */
  async stop(to) {
    if (!this.cdp) throw new Error("the story never called shot.start");
    await sleep(120);
    const end = Date.now() / 1000;
    await this.cdp.send("Page.stopScreencast");
    await sleep(200);
    const { frames, first } = this;
    if (frames.length === 0) throw new Error("the browser gave no image");
    const picture = this.picture ?? { file: frames[0].file, ...first };
    // a frame comes when the page changes: each is held until the next one
    const lines = frames.map(({ file, t }, i) => `file '${file}'\nduration ${Math.max(0.001, (frames[i + 1]?.t ?? end) - t).toFixed(4)}`);
    writeFileSync(join(this.dir, "list.txt"), lines.concat(`file '${frames.at(-1).file}'`).join("\n"));
    const moves = this.moves.map((move) => ({ ...move, t: move.t - frames[0].t }));
    const crop = `crop=${FRAME.w}:${FRAME.h}:x='${cropExpression(first.x, moves, "x")}':y='${cropExpression(first.y, moves, "y")}'`;
    const length = (end - frames[0].t).toFixed(3);
    // (nothing of the machine that films in the files)
    const bare = ["-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact"];
    const ffmpeg = (...args) => execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...args], { stdio: "inherit" });
    // (VP8, which WebView2 decodes by itself: some graphics cards fail on VP9, and the page then has no clip)
    const vp8 = ["-c:v", "libvpx", "-b:v", "1200k", "-crf", "12", "-quality", "good", "-cpu-used", "1", "-auto-alt-ref", "1", "-lag-in-frames", "16"];
    const plain = ["-pix_fmt", "yuv420p", "-an"];
    ffmpeg(
      "-f",
      "concat",
      "-safe",
      "0",
      "-i",
      join(this.dir, "list.txt"),
      "-vf",
      `fps=30,${crop}`,
      "-t",
      length,
      ...vp8,
      ...plain,
      ...bare,
      `${to}.webm`,
    );
    const still = `crop=${FRAME.w}:${FRAME.h}:${picture.x}:${picture.y}`;
    ffmpeg("-i", picture.file, "-vf", still, "-frames:v", "1", "-c:v", "libwebp", "-quality", "90", ...bare, `${to}.webp`);
    // images per 2 s of the story: where the page was slow to draw
    const per = Array.from({ length: Math.ceil(Number(length) / 2) }, () => 0);
    for (const { t } of frames) per[Math.min(per.length - 1, Math.floor((t - frames[0].t) / 2))]++;
    console.log(`images per 2 s: ${per.join(" ")}`);
  }
}

const [version, id] = process.argv.slice(2);
if (!version || !id) throw new Error("usage: pnpm whats-new:record <x.y.z> <id>");
const root = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const folder = join(root, "apps/hold/whats-new", version);
const notesFile = join(folder, "notes.json");
const notes = JSON.parse(readFileSync(notesFile, "utf8"));
const feature = notes.features.find((f) => f.id === id);
if (!feature) throw new Error(`${notesFile} has no feature "${id}"`);
if (!existsSync(join(root, "apps/hold/dist/index.html"))) throw new Error("no built views: run `pnpm --filter @hold/app build`");
const story = await import(pathToFileURL(join(folder, `${id}.story.mjs`)).href);
const stateOf = (name) => {
  const found = STATES.find((s) => s.name === name);
  if (!found) throw new Error(`tools/render/states.cjs has no state "${name}"`);
  return found;
};

let temporary, browser;
try {
  temporary = mkdtempSync(join(tmpdir(), "whats-new-"));
  browser = await launch();
  const base = await serve();
  const state = stateOf(story.state);
  const scene = await openContext(browser, base, state, { theme: THEME, scale: 1 });
  const page = await scene.context.newPage();
  page.setDefaultTimeout(8000);
  // (what the views refuse or drop would be filmed as an empty window)
  const wrong = [];
  page.on("pageerror", (e) => wrong.push(e.message));
  page.on("console", (m) => (m.type() === "error" || /^(rows failed|invalid snapshot rejected)/.test(m.text())) && wrong.push(m.text()));

  let { snapshot } = scene;
  const answers = new Map();
  const bridge = {
    /** What `command` answers: `answer(args)`, its result given back to the views. */
    on: (command, answer) => void answers.set(command, answer),
    /** The next snapshot: another state's, by its name (its rows too), or what changes in this one: `(snapshot) => ({ connections })`. */
    publish: async (next) => {
      const scene = typeof next === "string" ? sceneOf(stateOf(next)) : { snapshot: { ...snapshot, ...next(snapshot) } };
      snapshot = scene.snapshot;
      await page.evaluate(([s, rows]) => window.__holdPublish(s, rows), [snapshot, scene.served]);
    },
  };
  await page.exposeFunction("__holdStory", async (command, args) => {
    const answer = answers.get(command);
    return answer ? { value: (await answer(args)) ?? null } : null;
  });
  await installCursor(page);
  await openWindow(page, base, state, THEME);
  await sleep(600);

  const shot = new Shot(page, temporary);
  const pointer = new Pointer(page, () => shot.area());
  await story.default({ page, shot, pointer, bridge, wait: sleep });
  const take = join(temporary, id);
  await shot.stop(take);
  if (wrong.length > 0) throw new Error(`the window said:\n${wrong.join("\n")}`);
  const probe = ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", `${take}.webm`];
  const seconds = Number(execFileSync("ffprobe", probe, { encoding: "utf8" }));
  if (!(seconds <= MAX_SECONDS)) throw new Error(`the clip lasts ${seconds} s, over ${MAX_SECONDS}`);
  for (const end of ["webm", "webp"]) {
    const problem = fileProblem(`${take}.${end}`);
    if (problem) throw new Error(`${id}.${end} ${problem}`);
  }

  // the take is good: its files take their place (copied: the temporary folder may be on another disk)
  for (const end of ["webm", "webp"]) copyFileSync(`${take}.${end}`, join(folder, `${id}.${end}`));
  feature.seconds = Math.max(1, Math.round(seconds));
  writeFileSync(notesFile, `${JSON.stringify(notes, null, 2)}\n`);
  console.log(`${id}: ${seconds.toFixed(1)} s`);
} finally {
  await browser?.close();
  server.close();
  if (temporary) rmSync(temporary, { recursive: true, force: true });
}
for (const problem of checkFolder(folder)) console.warn(problem);
