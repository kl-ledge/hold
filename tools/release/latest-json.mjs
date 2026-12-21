// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/release/latest-json.mjs at 34129a2, adapted for Hold.

// `node tools/release/latest-json.mjs <nsis dir> <download base URL> <notes file>`: writes
// latest.json, the update manifest tauri-plugin-updater reads, next to the signed NSIS installer
// of the version in apps/hold/src-tauri/tauri.conf.json. Its notes are the release's, cut from
// CHANGELOG.md by changelog-notes.mjs. The base URL is where the release serves its assets,
// such as https://github.com/kl-ledge/hold/releases/download/v0.3.0. See ADR 0006.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;
// The installer's name becomes a path segment of the URL every installed Hold downloads:
// only characters that need no encoding, and no `/`, `%` or space to reshape it.
const INSTALLER_NAME = /^[A-Za-z0-9._-]+$/;

/**
 * The update manifest for one Windows x64 installer.
 * @param {{version: string, pubDate: Date, signature: string, url: string, notes: string}} release
 * @returns {object} The latest.json content.
 */
export function updateManifest({ version, pubDate, signature, url, notes }) {
  if (!VERSION.test(version)) throw new Error(`bad version: ${version}`);
  const sig = signature.trim();
  if (sig === "") throw new Error("empty signature");
  if (!url.startsWith("https://")) throw new Error(`the installer URL must be https: ${url}`);
  const text = (notes ?? "").trim();
  if (text === "") throw new Error("empty notes");
  return {
    version,
    notes: text,
    pub_date: pubDate.toISOString(),
    platforms: { "windows-x86_64": { signature: sig, url } },
  };
}

/**
 * Finds the installer of `version` and its signature among the files of the NSIS bundle folder,
 * which may still hold an older build's.
 * @param {string[]} files - File names in the folder.
 * @param {string} version - The version being released.
 * @returns {{exe: string, sig: string}}
 * @throws If the installer or its signature is missing, or its name has a character outside
 * `[A-Za-z0-9._-]`.
 */
export function pickInstaller(files, version) {
  const exe = files.find((f) => f.endsWith("-setup.exe") && f.includes(`_${version}_`));
  if (!exe) throw new Error(`no installer for ${version}`);
  if (!INSTALLER_NAME.test(exe)) throw new Error(`bad installer name: ${JSON.stringify(exe)}`);
  const sig = `${exe}.sig`;
  if (!files.includes(sig)) throw new Error(`no signature for ${exe}`);
  return { exe, sig };
}

/**
 * @param {string} base - The release's download URL, with or without a final slash.
 * @param {string} file - The asset's file name.
 * @returns {string} The asset's URL.
 */
export function assetUrl(base, file) {
  return `${base.replace(/\/+$/, "")}/${encodeURIComponent(file)}`;
}

function main([dir, base, notesFile]) {
  if (!dir || !base || !notesFile) {
    console.error("usage: node tools/release/latest-json.mjs <nsis dir> <download base URL> <notes file>");
    process.exit(2);
  }
  const root = resolve(fileURLToPath(import.meta.url), "../../..");
  const conf = JSON.parse(readFileSync(join(root, "apps/hold/src-tauri/tauri.conf.json"), "utf8"));
  const { exe, sig } = pickInstaller(readdirSync(dir), conf.version);
  const manifest = updateManifest({
    version: conf.version,
    pubDate: new Date(),
    signature: readFileSync(join(dir, sig), "utf8"),
    url: assetUrl(base, exe),
    notes: readFileSync(notesFile, "utf8"),
  });
  const out = join(dir, "latest.json");
  writeFileSync(out, `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`wrote ${out} for ${exe}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
