// What a release's folder of « Quoi de neuf » must hold (apps/hold/whats-new/<x.y.z>): its notes, and
// for each new thing its clip and its still picture. Used by the tests and by `pnpm release-version`.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { compareVersions, parseVersion } from "../version/version.mjs";

/** The longest clip, in seconds. */
export const MAX_SECONDS = 45;
/** The heaviest clip, in bytes. */
export const MAX_BYTES = 3 * 1024 * 1024;
/** How many versions the installer carries. */
const MAX_VERSIONS = 3;

const isVersion = (name) => parseVersion(name)?.pre.length === 0;
const written = (text) => typeof text === "string" && text.trim() !== "";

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
    for (const file of [`${id}.webm`, `${id}.webp`]) if (!files.includes(file)) problems.push(`${version}/${file} is missing`);
    if (files.includes(`${id}.webm`)) {
      const { size } = statSync(join(dir, `${id}.webm`));
      // (rounded up: one byte too many does not read « 3.00 MiB, over 3 MiB »)
      if (size > MAX_BYTES) problems.push(`${version}/${id}.webm weighs ${(Math.ceil((size / 1024 / 1024) * 100) / 100).toFixed(2)} MiB, over 3 MiB`);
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
  const versions = readdirSync(root, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name);
  const problems = versions.flatMap((version) => checkFolder(join(root, version)));
  if (versions.length > MAX_VERSIONS) {
    const oldest = versions.filter(isVersion).sort(compareVersions)[0];
    problems.push(`${versions.length} version folders, ${MAX_VERSIONS} at most: remove the oldest${oldest ? `, ${oldest}` : ""}`);
  }
  return problems;
}
