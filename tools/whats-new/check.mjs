// What a release's folder of « Quoi de neuf » must hold (apps/hold/whats-new/<x.y.z>): its notes, and
// for each new thing its clip and its still picture. Used by the tests and by `pnpm release-version`.
import { closeSync, lstatSync, openSync, readFileSync, readSync, readdirSync } from "node:fs";
import { basename, join } from "node:path";
import { compareVersions, parseVersion } from "../version/version.mjs";

/** The longest clip, in seconds. */
export const MAX_SECONDS = 45;
/** The heaviest clip, in bytes. */
const MAX_BYTES = 3 * 1024 * 1024;
/** How many versions the installer carries. */
const MAX_VERSIONS = 3;

const isVersion = (name) => parseVersion(name)?.pre.length === 0;
const written = (text) => typeof text === "string" && text.trim() !== "";

/** The start of a file, where a WebM names its codec. */
function headOf(file) {
  const fd = openSync(file, "r");
  try {
    const head = Buffer.alloc(4096);
    return head.toString("latin1", 0, readSync(fd, head));
  } finally {
    closeSync(fd);
  }
}

/**
 * What is wrong with a clip or its still picture.
 * @param file - Its path.
 * @returns The end of a sentence that begins with its name; `null` when all is well.
 */
export function fileProblem(file) {
  // (a link is not followed: it would lead out of the repository)
  const stat = lstatSync(file, { throwIfNoEntry: false });
  if (!stat) return "is missing";
  if (!stat.isFile()) return "is not a regular file";
  if (stat.size === 0) return "is empty";
  // (rounded up: one byte too many does not read « 3.00 MiB, over 3 MiB »)
  if (file.endsWith(".webm") && stat.size > MAX_BYTES)
    return `weighs ${(Math.ceil((stat.size / 1024 / 1024) * 100) / 100).toFixed(2)} MiB, over 3 MiB`;
  // (VP9 is decoded by the graphics card, and some fail: the clip is then missing for the person)
  if (file.endsWith(".webm") && !headOf(file).includes("V_VP8")) return "is not in VP8: film it again with `pnpm whats-new:record`";
  return null;
}

/**
 * Checks one version's folder.
 * @param dir - The folder, named after the version.
 * @returns A sentence for each problem, naming the file or the item; none when all is well.
 */
export function checkFolder(dir) {
  const version = basename(dir);
  const files = readdirSync(dir);
  const problems = [];
  if (!isVersion(version)) problems.push(`${version} is not a version folder: name it x.y.z`);
  if (!files.includes("notes.json")) return [...problems, `${version}/notes.json is missing`];
  let notes;
  try {
    notes = JSON.parse(readFileSync(join(dir, "notes.json"), "utf8"));
  } catch (error) {
    return [...problems, `${version}/notes.json is not valid JSON: ${error.message}`];
  }
  if (notes === null || typeof notes !== "object") return [...problems, `${version}/notes.json is not an object`];
  if (notes.version !== version) problems.push(`${version}/notes.json says version "${notes.version}", its folder is ${version}`);

  const features = Array.isArray(notes.features) ? notes.features : [];
  if (features.length === 0) problems.push(`${version}/notes.json has no feature`);
  const used = new Set(["notes.json"]);
  const ids = new Set();
  for (const [i, feature] of features.entries()) {
    if (feature === null || typeof feature !== "object") {
      problems.push(`${version}: feature ${i + 1} is not an object`);
      continue;
    }
    const { id, seconds, title, text } = feature;
    if (typeof id !== "string" || !/^[a-z0-9-]+$/.test(id)) {
      problems.push(`${version}: the id "${id}" is not made of a-z, 0-9 and -`);
      continue;
    }
    if (ids.has(id)) {
      problems.push(`${version}: the id "${id}" is used twice`);
      continue;
    }
    ids.add(id);
    if (!written(title)) problems.push(`${version}: ${id} has no title`);
    if (!written(text)) problems.push(`${version}: ${id} has no text`);
    if (!Number.isInteger(seconds) || seconds < 1 || seconds > MAX_SECONDS)
      problems.push(`${version}: ${id} lasts ${seconds} s, not 1 to ${MAX_SECONDS} whole seconds`);
    for (const file of [`${id}.webm`, `${id}.webp`]) {
      const problem = fileProblem(join(dir, file));
      if (problem) problems.push(`${version}/${file} ${problem}`);
    }
    for (const end of ["webm", "webp", "story.mjs"]) used.add(`${id}.${end}`);
  }
  for (const file of files) if (!used.has(file)) problems.push(`${version}/${file} belongs to no feature`);
  return problems;
}

/**
 * Checks every version's folder.
 * @param root - The folder that holds them: `apps/hold/whats-new`.
 * @returns The problems, as `checkFolder`.
 */
export function checkAll(root) {
  const entries = readdirSync(root, { withFileTypes: true });
  const versions = entries.filter((entry) => entry.isDirectory()).map((entry) => entry.name);
  const problems = versions.flatMap((version) => checkFolder(join(root, version)));
  // (a link to a folder too: hold-core's build.rs would follow it)
  for (const entry of entries) if (!entry.isDirectory()) problems.push(`${entry.name} is not a folder: only version folders go here`);
  if (versions.length > MAX_VERSIONS) {
    const oldest = versions.filter(isVersion).sort(compareVersions)[0];
    problems.push(`${versions.length} version folders, ${MAX_VERSIONS} at most: remove the oldest${oldest ? `, ${oldest}` : ""}`);
  }
  return problems;
}
