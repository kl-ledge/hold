// Writes THIRD-PARTY-NOTICES.txt: what hold.exe, its interface and hold-mcp.exe ship of other people's
// work, with the copyright and licence texts found in each package.
//
//   node tools/licences/notices.mjs           writes the file
//   node tools/licences/notices.mjs --check   fails when the file does not match the lock files
//
// It needs cargo and `pnpm install`. Only what ships: the crates of hold.exe and hold-mcp.exe for Windows (no dev,
// build or proc-macro ones) and the npm packages of the interface's bundle.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const app = join(root, "apps/hold");
const out = join(root, "THIRD-PARTY-NOTICES.txt");
const target = "x86_64-pc-windows-msvc";

/** A package's own licence files. SPDX summaries are not licence texts. */
const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense)(?!.*\.(spdx|rs)$)/i;
/** zstd is used under its BSD licence: COPYING is the GPL it is also offered under. */
const NOT_USED = { "zstd-sys": ["zstd/COPYING"] };
/** Their code ends up in the bundle although they are development dependencies. */
const BUNDLED_TOOLS = [{ name: "vite", why: "its module preload helper is part of the bundle" }];
/** Source of what asks for its source to be offered, or is a weak copyleft. */
const COPYLEFT = /\b(MPL|EPL|CDDL|LGPL|GPL|OFL)\b/;

const text = (path) =>
  readFileSync(path, "utf8")
    .replace(/^\uFEFF/, "")
    .replace(/\r\n?/g, "\n");
const tidy = (s) => s.replace(/[ \t]+$/gm, "").replace(/^\n+|\s+$/g, "");
const run = (args) => execFileSync("cargo", args, { cwd: root, encoding: "utf8", maxBuffer: 256 << 20, stdio: ["ignore", "pipe", "inherit"] });
const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

const MIT = (holder) => `MIT License

Copyright (c) ${holder}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

const BSD3 = (holder) => `Copyright (c) ${holder}

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`;

/** The Apache License 2.0, as apache.org gives it (its appendix names no holder: none is put in). */
const APACHE2 = () => tidy(text(join(root, "tools/licences/apache-2.0.txt")));

/** The licence files of a package's folder, the ones of the code it carries included. */
function licenceFiles(name, dir, named) {
  const found = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() || e.parentPath.endsWith("LICENSES"))
    .map((e) =>
      join(e.parentPath, e.name)
        .slice(dir.length + 1)
        .replaceAll("\\", "/"),
    )
    .filter((f) => !/(^|\/)node_modules\//.test(f))
    .filter((f) => LICENCE_FILE.test(f.split("/").pop()) || /(^|\/)LICENSES\//.test(f));
  if (named) found.push(named.replaceAll("\\", "/"));
  return [...new Set(found)]
    .filter((f) => !NOT_USED[name]?.includes(f))
    .sort(order)
    .map((file) => ({ file, body: tidy(text(join(dir, file))) }))
    .filter((t) => t.body);
}

/** For a package without any licence file: the standard text of the licence it declares. */
function standard({ name, version, licence, holder }) {
  const [id, make] = /\bMIT\b/.test(licence)
    ? ["MIT", MIT]
    : /\bBSD-3-Clause\b/.test(licence)
      ? ["BSD-3-Clause", BSD3]
      : /\bApache-2\.0\b/.test(licence)
        ? ["Apache-2.0", APACHE2]
        : [];
  if (!make) throw new Error(`${name} ${version}: no licence file, and no standard text here for ${licence}`);
  return { note: `The package ships no licence text: below is the standard text of ${id}.`, texts: [{ file: id, body: make(holder) }] };
}

function crates() {
  const meta = JSON.parse(run(["metadata", "--format-version", "1", "--locked", "--filter-platform", target]));
  const tree = run([
    "tree",
    "--locked",
    "-p",
    "hold",
    "-p",
    "hold-mcp",
    "-e",
    "normal,no-proc-macro",
    "--target",
    target,
    "--prefix",
    "none",
    "-f",
    "{p}",
  ]);
  const shipped = new Set(tree.split("\n").map((line) => line.split(" ").slice(0, 2).join(" ")));
  return meta.packages
    .filter((p) => p.source && shipped.has(`${p.name} v${p.version}`))
    .map((p) => {
      const c = { kind: "Rust crate", name: p.name, version: p.version, licence: p.license ?? `see ${p.license_file}` };
      c.texts = licenceFiles(p.name, dirname(p.manifest_path), p.license_file);
      const holder = p.authors.join(", ") || `the ${p.name} authors (${p.repository})`;
      if (!c.texts.length) Object.assign(c, standard({ ...c, holder }));
      if (COPYLEFT.test(c.licence))
        c.source = `https://crates.io/api/v1/crates/${p.name}/${p.version}/download${p.repository ? ` and ${p.repository}` : ""}`;
      return c;
    });
}

/** Where `from` finds the package `name`, as Node does. */
function resolvePackage(name, from) {
  for (let dir = from; dir !== dirname(dir); dir = dirname(dir)) {
    const found = join(dir, "node_modules", name);
    if (existsSync(join(found, "package.json"))) return realpathSync(found);
  }
  throw new Error(`${name} is not installed: run pnpm install`);
}

function npm() {
  const found = new Map();
  const add = (name, from, follow) => {
    const dir = resolvePackage(name, from);
    const pkg = JSON.parse(text(join(dir, "package.json")));
    const id = `${pkg.name} ${pkg.version}`;
    if (found.has(id)) return found.get(id);
    const kind = pkg.name.startsWith("@fontsource") ? "Font" : "npm package";
    const c = { kind, name: pkg.name, version: pkg.version, licence: pkg.license };
    c.texts = licenceFiles(pkg.name, dir);
    if (!c.texts.length) Object.assign(c, standard({ ...c, holder: pkg.author?.name ?? pkg.author ?? `the ${pkg.name} authors` }));
    if (COPYLEFT.test(c.licence)) c.source = `https://www.npmjs.com/package/${pkg.name}/v/${pkg.version}`;
    found.set(id, c);
    if (follow) for (const dep of Object.keys(pkg.dependencies ?? {})) add(dep, dir, true);
    return c;
  };
  for (const name of Object.keys(JSON.parse(text(join(app, "package.json"))).dependencies)) add(name, app, true);
  for (const { name, why } of BUNDLED_TOOLS) {
    const c = add(name, app, false);
    c.note = `Not a dependency of the interface: ${why}.`;
    // (the rest of the file is about what Vite itself runs on, which is not shipped)
    for (const t of c.texts) t.body = tidy(t.body.split(/^# Licenses of bundled dependencies/m)[0]);
  }
  return [...found.values()];
}

/** What is linked or embedded that no package manager lists as such. */
function others(shipped) {
  const list = [
    {
      kind: "Library",
      name: "Rust standard library",
      version: "of the stable toolchain that built hold.exe and hold-mcp.exe",
      licence: "MIT OR Apache-2.0",
      note: "The toolchain ships no text with the library: below is the standard text of MIT.",
      source: "https://github.com/rust-lang/rust",
      texts: [{ file: "MIT", body: MIT("The Rust Project Contributors") }],
    },
    {
      kind: "Artwork",
      name: "@lobehub/icons-static-svg",
      version: "1.102.0",
      licence: "MIT",
      note: "Not a dependency: the path data of three marks (Anthropic, OpenAI, Cursor) is copied into apps/hold/src/views/agentLogos.tsx. The package ships no licence text: below is the standard text of MIT with the holder of github.com/lobehub/lobe-icons.",
      source: "https://www.npmjs.com/package/@lobehub/icons-static-svg/v/1.102.0",
      texts: [{ file: "MIT", body: MIT("2023 LobeHub") }],
    },
  ];
  const loader = shipped.find((c) => c.name === "webview2-com-sys");
  if (loader)
    list.push({
      kind: "Library",
      name: "Microsoft Edge WebView2 Loader",
      version: `as carried by webview2-com-sys ${loader.version}`,
      licence: "BSD-3-Clause",
      note: "The crate ships no text for it: below is LICENSE.txt of Microsoft's WebView2 SDK (NuGet Microsoft.Web.WebView2 1.0.4402.50).",
      texts: [{ file: "LICENSE.txt", body: tidy(text(join(root, "tools/licences/webview2-loader.txt"))) }],
    });
  return list;
}

/** Whether deny.toml's `allow` (or an exception of that crate) covers an SPDX expression. */
function allowed({ name, licence }) {
  const deny = text(join(root, "deny.toml"));
  const strings = (s) => [...s.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  const ok = new Set(strings(deny.match(/^allow = \[([^\]]*)\]/m)[1]));
  for (const m of deny.matchAll(/allow = \[([^\]]*)\], crate = "([^"]+)"/g)) if (m[2] === name) strings(m[1]).forEach((l) => ok.add(l));
  const expr = licence
    .replace(/\s*\/\s*/g, " OR ")
    .replace(/[^\s()]+ WITH [^\s()]+|[^\s()]+/g, (t) => (t === "OR" ? "||" : t === "AND" ? "&&" : String(ok.has(t))));
  return /^(true|false|\|\||&&|[\s()])+$/.test(expr) && Function(`return ${expr}`)();
}

function render(components) {
  components.sort((a, b) => order(a.kind, b.kind) || order(a.name, b.name) || order(a.version, b.version));
  const texts = new Map();
  const list = components.map((c) => {
    const numbers = c.texts.map(({ file, body }) => {
      // (the same words wrapped or indented another way are the same text)
      const key = body.replace(/\s+/g, " ");
      if (!texts.has(key)) texts.set(key, { number: texts.size + 1, body, by: [] });
      texts.get(key).by.push(`${c.name} ${c.kind === "Library" ? "" : c.version + " "}(${file})`);
      return `[${texts.get(key).number}]`;
    });
    return [
      `${c.name} ${c.version}`,
      `  ${c.kind}, ${c.licence}. Texts: ${[...new Set(numbers)].join(" ")}`,
      ...(c.note ? [`  ${c.note}`] : []),
      ...(c.source ? [`  Source: ${c.source}`] : []),
    ].join("\n");
  });
  const rule = "=".repeat(80);
  return [
    "Third-party notices of Hold",
    "",
    "Generated by tools/licences/notices.mjs: do not edit. LICENSE is Hold's own licence; NOTICE credits the",
    "code Hold copied into its sources.",
    "",
    `Hold ships the ${components.length} components below: the Rust crates linked into hold.exe and hold-mcp.exe, the npm`,
    "packages and fonts of the interface, two libraries no package list names, and the path data of three logos.",
    "Each is under the licence shown; where it offers a choice, the texts of all the choices found in its",
    "package are given. zstd (in zstd-sys) is used under its BSD licence. The components under the Mozilla",
    "Public License 2.0 are shipped unmodified, and their source is available at the address given.",
    "",
    rule,
    "Components",
    rule,
    "",
    list.join("\n\n"),
    "",
    ...[...texts.values()].flatMap((t) => [rule, `[${t.number}] ${t.by.join(", ")}`, rule, "", t.body, ""]),
  ].join("\n");
}

const rust = crates();
const components = [...rust, ...npm(), ...others(rust)];
for (const c of components) if (!allowed(c)) console.error(`outside deny.toml's list: ${c.name} ${c.version}, ${c.licence}`);
const notices = render(components);

if (process.argv.includes("--check")) {
  if (!existsSync(out) || text(out) !== notices) {
    console.error("THIRD-PARTY-NOTICES.txt does not match the lock files: run node tools/licences/notices.mjs");
    process.exit(1);
  }
} else {
  writeFileSync(out, notices);
}
console.log(`THIRD-PARTY-NOTICES.txt: ${components.length} components`);
