// `node tools/release/changelog-notes.mjs <x.y.z> <out file>`: writes the release notes of a
// version, its `## x.y.z` section of CHANGELOG.md (the common source of Ledge, Berth and Hold,
// decided on 2026-12-21). `pnpm release-version` writes that section and the release pull
// request reviews it. A version without a section, or with an empty one, fails the release.
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;

/**
 * The notes of `version`: the body of its `## version` section (heading left out, date or not),
 * up to the next `## ` heading, trimmed.
 * @param {string} changelog - CHANGELOG.md's text.
 * @param {string} version - The version being released, without its `v`.
 * @returns {string} The section's body.
 * @throws If `version` is not x.y.z(-pre), or its section is missing or empty.
 */
export function changelogSection(changelog, version) {
  if (!VERSION.test(version)) throw new Error(`${JSON.stringify(version)} is not a version`);
  const lines = changelog.replace(/\r\n/g, "\n").split("\n");
  const start = lines.findIndex((l) => l === `## ${version}` || l.startsWith(`## ${version} `));
  if (start < 0) throw new Error(`CHANGELOG.md has no "## ${version}" section`);
  const rest = lines.slice(start + 1);
  const end = rest.findIndex((l) => l.startsWith("## "));
  const body = (end < 0 ? rest : rest.slice(0, end)).join("\n").trim();
  if (body === "") throw new Error(`the "## ${version}" section of CHANGELOG.md is empty`);
  return body;
}

function main([version, out]) {
  if (!version || !out) {
    console.error("usage: node tools/release/changelog-notes.mjs <x.y.z> <out file>");
    process.exit(2);
  }
  const root = resolve(fileURLToPath(import.meta.url), "../../..");
  const notes = changelogSection(readFileSync(join(root, "CHANGELOG.md"), "utf8"), version);
  writeFileSync(out, `${notes}\n`);
  console.log(`wrote ${out} from CHANGELOG.md ## ${version}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (e) {
    console.error(`changelog-notes: ${e.message}`);
    process.exit(1);
  }
}
