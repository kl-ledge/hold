// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/version/version.mjs at 34129a2, adapted for Hold.

// Version spots, semver ordering and the changelog section. Pure functions on file contents:
// release-version.mjs reads and writes the files, and runs git.

/** Workspace crates whose `[[package]]` entry in Cargo.lock carries the workspace version. */
export const CRATES = ["hold", "hold-archive", "hold-core", "hold-engine", "hold-mcp", "hold-remote", "hold-s3", "hold-win"];

/** Files that hold the version, relative to the repo root. */
export const FILES = {
  cargoToml: "Cargo.toml",
  cargoLock: "Cargo.lock",
  tauriConf: "apps/hold/src-tauri/tauri.conf.json",
  appPackage: "apps/hold/package.json",
};

const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?$/;

/**
 * Parses `X.Y.Z` or `X.Y.Z-pre.release`. Build metadata (`+…`) is refused: a tag has no use for it.
 * @returns {{ core: number[], pre: string[] } | null}
 */
export function parseVersion(text) {
  const m = SEMVER.exec(text);
  if (!m) return null;
  return { core: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] ? m[4].split(".") : [] };
}

/** Semver precedence (semver.org §11): negative if `a` < `b`, 0 if equal, positive if `a` > `b`. */
export function compareVersions(a, b) {
  const x = parseVersion(a);
  const y = parseVersion(b);
  if (!x || !y) throw new Error(`not a version: ${!x ? a : b}`);
  for (let i = 0; i < 3; i++) if (x.core[i] !== y.core[i]) return x.core[i] - y.core[i];
  if (!x.pre.length || !y.pre.length) return y.pre.length - x.pre.length;
  for (let i = 0; i < Math.min(x.pre.length, y.pre.length); i++) {
    const p = x.pre[i];
    const q = y.pre[i];
    if (p === q) continue;
    const pn = /^\d+$/.test(p);
    const qn = /^\d+$/.test(q);
    if (pn && qn) return Number(p) - Number(q);
    if (pn !== qn) return pn ? -1 : 1;
    return p < q ? -1 : 1;
  }
  return x.pre.length - y.pre.length;
}

// A Windows checkout may give CRLF (core.autocrlf). Parse on LF, write back with the file's own line ending.
const toLf = (text) => text.replace(/\r\n/g, "\n");
const sameEol = (original, text) => (original.includes("\r\n") ? text.replace(/\n/g, "\r\n") : text);

const JSON_VERSION = /^(\s*"version"\s*:\s*")([^"]*)(")/m;
const WORKSPACE_PACKAGE = /^\[workspace\.package\]\s*\n(?:(?!\[)[^\n]*\n)*?version\s*=\s*"([^"]*)"/m;

function lockEntry(name) {
  // A workspace member has no `source` line; cargo writes name, then version, then dependencies.
  return new RegExp(`(\\[\\[package\\]\\]\\nname = "${name}"\\nversion = ")([^"]*)(")(?![^\\[]*\\nsource = )`);
}

/**
 * Reads every version spot.
 * @param {Record<string, string>} files contents keyed by the paths in FILES
 * @returns {{ spot: string, version: string | undefined }[]}
 */
export function readSpots(files) {
  const spots = [];
  const ws = WORKSPACE_PACKAGE.exec(toLf(files[FILES.cargoToml] ?? ""));
  spots.push({ spot: `${FILES.cargoToml} [workspace.package]`, version: ws?.[1] });
  for (const name of CRATES) {
    const m = lockEntry(name).exec(toLf(files[FILES.cargoLock] ?? ""));
    spots.push({ spot: `${FILES.cargoLock} ${name}`, version: m?.[2] });
  }
  for (const path of [FILES.tauriConf, FILES.appPackage]) {
    let version;
    try {
      version = JSON.parse(files[path]).version;
    } catch {
      version = undefined;
    }
    spots.push({ spot: path, version: typeof version === "string" ? version : undefined });
  }
  return spots;
}

/**
 * The one version every spot agrees on.
 * @throws {Error} listing each spot when they disagree or one is missing
 */
export function currentVersion(files) {
  const spots = readSpots(files);
  const versions = new Set(spots.map((s) => s.version));
  if (versions.size === 1 && !versions.has(undefined)) return spots[0].version;
  const lines = spots.map((s) => `  ${s.spot}: ${s.version ?? "(not found)"}`).join("\n");
  throw new Error(`the version spots disagree:\n${lines}`);
}

/**
 * Rewrites every spot to `version`. Only the version text changes; formatting stays.
 * @returns {Record<string, string>} the new contents of the files in FILES
 */
export function setVersion(files, version) {
  const out = {};
  const toml = files[FILES.cargoToml];
  out[FILES.cargoToml] = sameEol(
    toml,
    toLf(toml).replace(WORKSPACE_PACKAGE, (block, old) => block.slice(0, block.length - old.length - 1) + version + '"'),
  );
  let lock = toLf(files[FILES.cargoLock]);
  for (const name of CRATES) lock = lock.replace(lockEntry(name), `$1${version}$3`);
  out[FILES.cargoLock] = sameEol(files[FILES.cargoLock], lock);
  for (const path of [FILES.tauriConf, FILES.appPackage]) {
    out[path] = files[path].replace(JSON_VERSION, `$1${version}$3`);
  }
  const check = currentVersion(out);
  if (check !== version) throw new Error(`rewrite produced ${check}, expected ${version}`);
  return out;
}

const GROUPS = [
  ["Features", (type) => type === "feat"],
  ["Fixes", (type) => type === "fix"],
  ["Other", () => true],
];

/**
 * A changelog section built from commit subjects, newest first as `git log` gives them.
 * `type: text` becomes `text` under its group; a subject that is not a Conventional Commit goes to Other as is.
 * Release commits (`chore: release v…`) are left out.
 */
export function changelogSection(version, date, subjects, since) {
  const buckets = new Map(GROUPS.map(([title]) => [title, []]));
  for (const subject of subjects) {
    if (/^chore: release v/.test(subject)) continue;
    const m = /^([a-z]+)(?:\([^)]*\))?(!)?: (.+)$/.exec(subject);
    const type = m?.[1] ?? "";
    const text = m ? (m[2] ? `**breaking:** ${m[3]}` : m[3]) : subject;
    const [title] = GROUPS.find(([, match]) => match(type));
    buckets.get(title).push(text);
  }
  let section = `## ${version} - ${date}\n`;
  const filled = [...buckets].filter(([, items]) => items.length);
  if (!filled.length) section += `\nNo commits since ${since ?? "the start"}.\n`;
  for (const [title, items] of filled) {
    section += `\n### ${title}\n\n${items.map((t) => `- ${t}`).join("\n")}\n`;
  }
  return section;
}

// `## Unreleased` and what is written under it before its first list.
const UNRELEASED_INTRO = /^(## Unreleased[^\n]*)\n+((?!#)[^\n]+\n(?:(?!#)[^\n]*\n)*)/m;

/**
 * Inserts `section` above the first `## ` heading, or at the end of the intro. What `Unreleased` says before
 * its lists moves under the new heading; the lists stay, to be moved by hand. Keeps the file's line ending.
 */
export function prependSection(changelog, section) {
  const original = changelog ?? "# Changelog\n";
  let text = toLf(original);
  const words = UNRELEASED_INTRO.exec(text)?.[2].trim();
  if (words) {
    text = text.replace(UNRELEASED_INTRO, "$1\n\n");
    section = section.replace("\n", () => `\n\n${words}\n`);
  }
  const at = text.search(/^## /m);
  const out = at === -1 ? `${text.replace(/\n*$/, "\n\n")}${section}` : `${text.slice(0, at)}${section}\n${text.slice(at)}`;
  return sameEol(original, out);
}
