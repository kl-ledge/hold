import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { checkAll, checkFolder } from "./check.mjs";

const feature = (id, more = {}) => ({ id, seconds: 12, title: "Un titre", text: "Un texte.", ...more });

/** The start of a clip in VP8, as far as the check reads it. */
const VP8 = "webm V_VP8 video";

/**
 * A releases' folder with one version in it, right unless `more` says otherwise.
 * @param t - The test, which deletes it at its end.
 * @param more - `notes`, over the notes; `files`, over the files of the folder (`null`: not there).
 * @returns The two folders.
 */
function release(t, { version = "0.13.0", notes = {}, files = {} } = {}) {
  const root = mkdtempSync(join(tmpdir(), "whats-new-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const add = (name) => {
    const dir = join(root, name);
    mkdirSync(dir);
    const all = {
      "notes.json": JSON.stringify({ version: name, features: [feature("bastion")], ...notes }),
      "bastion.webm": VP8,
      "bastion.webp": "still",
      "bastion.story.mjs": "story",
      ...files,
    };
    for (const [file, content] of Object.entries(all)) if (content !== null) writeFileSync(join(dir, file), content);
    return dir;
  };
  return { root, dir: add(version), add };
}

/** What the check says of one version's folder. */
const said = (t, more) => checkFolder(release(t, more).dir);
/** The same, for its features. */
const saidOf = (t, features, files) => said(t, { notes: { features }, files });

test("a complete folder has no problem", (t) => {
  assert.deepEqual(said(t), []);
});

test("a story is not required, nor taken for a stray file", (t) => {
  assert.deepEqual(said(t, { files: { "bastion.story.mjs": null } }), []);
});

test("a folder without notes, or with notes that cannot be read", (t) => {
  assert.deepEqual(said(t, { files: { "notes.json": null } }), ["0.13.0/notes.json is missing"]);
  const [problem, ...rest] = said(t, { files: { "notes.json": "{" } });
  assert.match(problem, /^0\.13\.0\/notes\.json is not valid JSON/);
  assert.deepEqual(rest, []);
  assert.deepEqual(said(t, { files: { "notes.json": "null" } }), ["0.13.0/notes.json is not an object"]);
});

test("a version that is not its folder's name", (t) => {
  assert.deepEqual(said(t, { notes: { version: "0.12.0" } }), ['0.13.0/notes.json says version "0.12.0", its folder is 0.13.0']);
});

test("a folder that is not named after a final version", (t) => {
  assert.deepEqual(said(t, { version: "next" }), ["next is not a version folder: name it x.y.z"]);
});

test("no feature", (t) => {
  const files = { "bastion.webm": null, "bastion.webp": null, "bastion.story.mjs": null };
  assert.deepEqual(saidOf(t, [], files), ["0.13.0/notes.json has no feature"]);
  assert.deepEqual(saidOf(t, undefined, files), ["0.13.0/notes.json has no feature"]);
});

test("an id used twice", (t) => {
  assert.deepEqual(saidOf(t, [feature("bastion"), feature("bastion")]), ['0.13.0: the id "bastion" is used twice']);
});

test("an id that is not a file name in small letters", (t) => {
  assert.deepEqual(saidOf(t, [feature("bastion"), feature("Mon Bastion")]), ['0.13.0: the id "Mon Bastion" is not made of a-z, 0-9 and -']);
  assert.deepEqual(saidOf(t, [feature("bastion"), feature("../x")]), ['0.13.0: the id "../x" is not made of a-z, 0-9 and -']);
  assert.deepEqual(saidOf(t, [feature("bastion"), feature(undefined)]), ['0.13.0: the id "undefined" is not made of a-z, 0-9 and -']);
  assert.deepEqual(saidOf(t, [feature("bastion"), null]), ["0.13.0: feature 2 is not an object"]);
});

test("an empty title or text", (t) => {
  assert.deepEqual(saidOf(t, [feature("bastion", { title: " " })]), ["0.13.0: bastion has no title"]);
  assert.deepEqual(saidOf(t, [feature("bastion", { text: undefined })]), ["0.13.0: bastion has no text"]);
});

test("a length that is not 1 to 45 whole seconds", (t) => {
  for (const seconds of [0, 46, 12.5, "12"])
    assert.deepEqual(saidOf(t, [feature("bastion", { seconds })]), [`0.13.0: bastion lasts ${seconds} s, not 1 to 45 whole seconds`]);
  for (const seconds of [1, 45]) assert.deepEqual(saidOf(t, [feature("bastion", { seconds })]), []);
});

test("a missing clip or still picture", (t) => {
  assert.deepEqual(said(t, { files: { "bastion.webm": null } }), ["0.13.0/bastion.webm is missing"]);
  assert.deepEqual(said(t, { files: { "bastion.webp": null } }), ["0.13.0/bastion.webp is missing"]);
});

test("a clip or a still picture that is a link to nothing, a folder, or empty", (t) => {
  for (const file of ["bastion.webm", "bastion.webp"]) {
    const { dir } = release(t, { files: { [file]: null } });
    symlinkSync("nowhere", join(dir, file));
    assert.deepEqual(checkFolder(dir), [`0.13.0/${file} is not a regular file`]);
    rmSync(join(dir, file));
    mkdirSync(join(dir, file));
    assert.deepEqual(checkFolder(dir), [`0.13.0/${file} is not a regular file`]);
    assert.deepEqual(said(t, { files: { [file]: "" } }), [`0.13.0/${file} is empty`]);
  }
});

test("a clip over 3 MiB", (t) => {
  const limit = 3 * 1024 * 1024;
  const clip = (size) => Buffer.concat([Buffer.from(VP8), Buffer.alloc(size - VP8.length)]);
  assert.deepEqual(said(t, { files: { "bastion.webm": clip(limit) } }), []);
  assert.deepEqual(said(t, { files: { "bastion.webm": clip(limit + 1) } }), ["0.13.0/bastion.webm weighs 3.01 MiB, over 3 MiB"]);
});

test("a clip that is not in VP8: a graphics card may fail to decode it", (t) => {
  assert.deepEqual(said(t, { files: { "bastion.webm": "webm V_VP9 video" } }), [
    "0.13.0/bastion.webm is not in VP8: film it again with `pnpm whats-new:record`",
  ]);
});

test("a file no feature uses", (t) => {
  assert.deepEqual(said(t, { files: { "ancien.webm": "video" } }), ["0.13.0/ancien.webm belongs to no feature"]);
  assert.deepEqual(said(t, { files: { "bastion.mp4": "video" } }), ["0.13.0/bastion.mp4 belongs to no feature"]);
});

test("every problem of a folder is said", (t) => {
  const problems = said(t, { notes: { version: "0.12.0", features: [feature("bastion", { title: "" })] }, files: { "bastion.webm": null } });
  assert.equal(problems.length, 3);
});

test("three versions at most, and each one checked", (t) => {
  const { root, add } = release(t);
  add("0.12.0");
  add("0.14.0");
  assert.deepEqual(checkAll(root), []);
  add("0.9.0");
  assert.deepEqual(checkAll(root), ["4 version folders, 3 at most: remove the oldest, 0.9.0"]);
  rmSync(join(root, "0.12.0", "bastion.webp"));
  assert.ok(checkAll(root).includes("0.12.0/bastion.webp is missing"));
});

test("anything beside the version folders: a file, a link to a folder", (t) => {
  const { root } = release(t);
  writeFileSync(join(root, "README.md"), "stray");
  symlinkSync(join(root, "0.13.0"), join(root, "0.12.0"));
  assert.deepEqual(checkAll(root).sort(), [
    "0.12.0 is not a folder: only version folders go here",
    "README.md is not a folder: only version folders go here",
  ]);
});

test("the notes and the clips of this repository", () => {
  assert.deepEqual(checkAll(fileURLToPath(new URL("../../apps/hold/whats-new", import.meta.url))), []);
});
