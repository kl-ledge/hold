// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/version/release-version.mjs at 34129a2, adapted for Hold.

// `pnpm release-version <x.y.z>`: sets the version everywhere and prepends a CHANGELOG.md section. A final version
// whose features have no clips of « Quoi de neuf » is refused first; `--no-notes` passes over that.
// `pnpm release-version --check`: exits 1 if the version spots disagree.
// It never commits, tags or pushes; it prints those commands.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { checkFolder } from "../whats-new/check.mjs";
import { FILES, changelogSection, compareVersions, currentVersion, parseVersion, prependSection, setVersion } from "./version.mjs";

const USAGE = "usage: pnpm release-version <x.y.z> [--no-notes] | --check";
const CHANGELOG = "CHANGELOG.md";
const WHATS_NEW = "apps/hold/whats-new";
const FEATURE = /^feat(?:\([^)]*\))?!?: ./;

function readFiles(root) {
  return Object.fromEntries(Object.values(FILES).map((p) => [p, readFileSync(join(root, p), "utf8")]));
}

function git(root, args) {
  return execFileSync("git", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
}

// A final release lists everything since the previous final release, so pre-release tags are skipped for it.
function lastTag(root, final) {
  try {
    const exclude = final ? ["--exclude", "v*-*"] : [];
    return git(root, ["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", ...exclude]).trim();
  } catch {
    return undefined;
  }
}

// What keeps the news of the final version `next` from being released: nothing when all is well.
function newsProblem(root, next, subjects) {
  const path = `${WHATS_NEW}/${next}`;
  if (existsSync(join(root, path))) {
    const problems = checkFolder(join(root, path));
    return problems.length ? `${path} is not ready:\n  ${problems.join("\n  ")}\nFix them, or pass --no-notes.` : undefined;
  }
  if (!subjects.some((subject) => FEATURE.test(subject))) return undefined;
  return `${next} has new features but no ${path}.\nFilm their clips there (CONTRIBUTING.md), or pass --no-notes if nobody will see the feature.`;
}

/**
 * Runs the command against the repo at `root`.
 * @returns {number} the exit code
 */
export function run(root, args, { log = console.log, error = console.error, date } = {}) {
  const noNotes = args.length === 2 && args[1] === "--no-notes";
  if ((args.length !== 1 && !noNotes) || args[0] === "--no-notes" || (noNotes && args[0] === "--check")) {
    error(USAGE);
    return 2;
  }
  let files;
  let current;
  try {
    files = readFiles(root);
    current = currentVersion(files);
  } catch (e) {
    error(`release-version: ${e.message}`);
    return 1;
  }
  if (args[0] === "--check") {
    log(`All version spots are at ${current}.`);
    return 0;
  }

  const next = args[0];
  if (/^v\d/.test(next)) {
    error(`release-version: give the version without the v ("${next.slice(1)}"); the tag gets it.\n${USAGE}`);
    return 2;
  }
  if (next.startsWith("-") || !parseVersion(next)) {
    error(`release-version: "${args[0]}" is not a version (x.y.z or x.y.z-pre).\n${USAGE}`);
    return 2;
  }
  if (compareVersions(next, current) <= 0) {
    error(`release-version: ${next} is not above the current version ${current}.`);
    return 1;
  }
  let changelog;
  try {
    changelog = readFileSync(join(root, CHANGELOG), "utf8");
  } catch {
    changelog = undefined;
  }
  if (changelog && new RegExp(`^## ${next.replace(/\./g, "\\.")}[ \\n]`, "m").test(changelog)) {
    error(`release-version: ${CHANGELOG} already has a ${next} section.`);
    return 1;
  }

  const final = parseVersion(next).pre.length === 0;
  const tag = lastTag(root, final);
  let subjects;
  try {
    const range = tag ? [`${tag}..HEAD`] : ["HEAD"];
    subjects = git(root, ["log", "--no-merges", "--format=%s", ...range])
      .split("\n")
      .filter(Boolean);
  } catch (e) {
    error(`release-version: git log failed: ${e.stderr || e.message}`);
    return 1;
  }

  const problem = final && !noNotes ? newsProblem(root, next, subjects) : undefined;
  if (problem) {
    error(`release-version: ${problem}`);
    return 1;
  }

  const now = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  const today = date ?? `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  const out = setVersion(files, next);
  out[CHANGELOG] = prependSection(changelog, changelogSection(next, today, subjects, tag));
  for (const [path, content] of Object.entries(out)) writeFileSync(join(root, path), content);

  const paths = Object.keys(out).join(" ");
  log(`${current} -> ${next}. Updated ${paths}.`);
  log(`${subjects.length} commit(s) since ${tag ?? "the start"}. Edit ${CHANGELOG} if a line needs it.`);
  log("");
  log("Next:");
  log(`  git add ${paths}`);
  log(`  git commit -m "chore: release v${next}"`);
  log("Once that commit is on main:");
  log(`  git tag -a v${next} -m "Hold ${next}"`);
  log(`  git push origin v${next}`);
  log("The tag runs .github/workflows/release.yml, which publishes the installer.");
  return 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
  process.exitCode = run(root, process.argv.slice(2));
}
