// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/release/release-notes.mjs at 695ee0c, adapted for Hold.

// `node tools/release/release-notes.mjs <out file>`: writes the CHANGELOG.md section of the
// version in apps/hold/src-tauri/tauri.conf.json, without its heading. It is the release's
// notes: release.yml puts it on the GitHub release and latest-json.mjs into latest.json.
// `pnpm release-version` writes that section and the release pull request reviews it.
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * The body of the `## <version>` section of a changelog: from below its heading to the next
 * `## ` heading, trimmed, with LF line endings.
 * @param {string} changelog - CHANGELOG.md's content.
 * @param {string} version - The version being released, such as 0.21.0 or 0.21.0-rc.1.
 * @returns {string}
 * @throws If the changelog has no section for this version, or an empty one.
 */
export function releaseNotes(changelog, version) {
  const lines = changelog.replace(/\r\n/g, "\n").split("\n");
  const start = lines.findIndex((l) => l === `## ${version}` || l.startsWith(`## ${version} `));
  if (start === -1) throw new Error(`CHANGELOG.md has no section for ${version}: run pnpm release-version ${version}`);
  const end = lines.findIndex((l, i) => i > start && l.startsWith("## "));
  const body = lines
    .slice(start + 1, end === -1 ? undefined : end)
    .join("\n")
    .trim();
  if (body === "") throw new Error(`the CHANGELOG.md section for ${version} is empty`);
  return body;
}

/** The notes of the version tauri.conf.json carries, read from the repository at `root`. */
export function repoReleaseNotes(root) {
  const conf = JSON.parse(readFileSync(join(root, "apps/hold/src-tauri/tauri.conf.json"), "utf8"));
  return { version: conf.version, notes: releaseNotes(readFileSync(join(root, "CHANGELOG.md"), "utf8"), conf.version) };
}

function main([out]) {
  if (!out) {
    console.error("usage: node tools/release/release-notes.mjs <out file>");
    process.exit(2);
  }
  const { version, notes } = repoReleaseNotes(resolve(fileURLToPath(import.meta.url), "../../.."));
  writeFileSync(out, `${notes}\n`);
  console.log(`wrote the notes of ${version} to ${out}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
