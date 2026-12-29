// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/version/version.test.mjs at 34129a2, adapted for Hold.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { run } from "./release-version.mjs";
import { CRATES, FILES, changelogSection, compareVersions, currentVersion, parseVersion, prependSection, setVersion } from "./version.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const repoFiles = () => Object.fromEntries(Object.values(FILES).map((p) => [p, readFileSync(join(REPO, p), "utf8")]));

test("parseVersion takes x.y.z and a pre-release, nothing else", () => {
  assert.deepEqual(parseVersion("1.2.3"), { core: [1, 2, 3], pre: [] });
  assert.deepEqual(parseVersion("1.2.3-rc.1"), { core: [1, 2, 3], pre: ["rc", "1"] });
  for (const bad of ["1.2", "v1.2.3", "01.2.3", "1.2.3+build", "1.2.3-", "x.y.z", ""]) {
    assert.equal(parseVersion(bad), null, bad);
  }
});

test("compareVersions follows semver precedence", () => {
  const ordered = [
    "0.1.0",
    "0.1.1",
    "0.2.0-alpha",
    "0.2.0-alpha.1",
    "0.2.0-alpha.beta",
    "0.2.0-beta.2",
    "0.2.0-beta.11",
    "0.2.0-rc.1",
    "0.2.0",
    "0.10.0",
    "1.0.0",
  ];
  for (let i = 0; i < ordered.length - 1; i++) {
    assert.ok(compareVersions(ordered[i], ordered[i + 1]) < 0, `${ordered[i]} < ${ordered[i + 1]}`);
    assert.ok(compareVersions(ordered[i + 1], ordered[i]) > 0, `${ordered[i + 1]} > ${ordered[i]}`);
  }
  assert.equal(compareVersions("0.1.0", "0.1.0"), 0);
});

test("the version spots are Hold's", () => {
  assert.deepEqual(CRATES, ["hold", "hold-archive", "hold-core", "hold-engine", "hold-mcp", "hold-remote", "hold-s3", "hold-win"]);
  assert.deepEqual(Object.values(FILES), ["Cargo.toml", "Cargo.lock", "apps/hold/src-tauri/tauri.conf.json", "apps/hold/package.json"]);
});

test("every crate of the repo is a version spot", () => {
  // (a crate of the repo has no `source` in Cargo.lock; one left out of CRATES keeps its old
  // version there, and --check would not see it)
  const lock = readFileSync(join(REPO, FILES.cargoLock), "utf8");
  const local = lock
    .split("[[package]]")
    .slice(1)
    .filter((p) => !/^source = /m.test(p))
    .map((p) => /^name = "([^"]+)"/m.exec(p)[1])
    .sort();
  assert.deepEqual(local, [...CRATES].sort());
});

test("the repo's own spots agree", () => {
  assert.match(currentVersion(repoFiles()), /^\d+\.\d+\.\d+/);
});

test("setVersion changes only the version text in every spot", () => {
  const files = repoFiles();
  const before = currentVersion(files);
  const out = setVersion(files, "9.8.7");
  assert.equal(currentVersion(out), "9.8.7");
  for (const path of Object.values(FILES)) {
    const a = files[path].split("\n");
    const b = out[path].split("\n");
    assert.equal(a.length, b.length, path);
    const changed = a.filter((line, i) => line !== b[i]);
    const expected = path === FILES.cargoLock ? CRATES.length : 1;
    assert.equal(changed.length, expected, path);
    for (const line of changed) assert.ok(line.includes(before), `${path}: ${line}`);
  }
});

test("setVersion leaves a registry crate with the same version alone", () => {
  const lock = readFileSync(join(REPO, FILES.cargoLock), "utf8");
  const out = setVersion(repoFiles(), "9.8.7")[FILES.cargoLock];
  const registry = (text) => text.split("[[package]]").filter((b) => b.includes("\nsource = "));
  assert.deepEqual(registry(out), registry(lock));
});

test("CRLF files from a Windows checkout parse and keep CRLF when rewritten", () => {
  const crlf = Object.fromEntries(Object.entries(repoFiles()).map(([p, t]) => [p, t.replace(/\r?\n/g, "\r\n")]));
  const before = currentVersion(repoFiles());
  assert.equal(currentVersion(crlf), before);
  const out = setVersion(crlf, "9.8.7");
  assert.equal(currentVersion(out), "9.8.7");
  for (const path of Object.values(FILES)) {
    assert.equal(out[path].replace(/\r\n/g, ""), out[path].replace(/\r\n/g, "").replace(/\n/g, ""), `${path} has a bare LF`);
    assert.equal(out[path].length, crlf[path].length + (path === FILES.cargoLock ? CRATES.length : 1) * ("9.8.7".length - before.length), path);
  }
  const changelog = prependSection("# Changelog\r\n\r\n## 0.1.0\r\n", "## 0.2.0 - x\n\n- new\n");
  assert.equal(changelog, "# Changelog\r\n\r\n## 0.2.0 - x\r\n\r\n- new\r\n\r\n## 0.1.0\r\n");
});

test("currentVersion names each spot when they disagree", () => {
  const files = repoFiles();
  files[FILES.appPackage] = files[FILES.appPackage].replace(/"version": "[^"]*"/, '"version": "0.0.9"');
  assert.throws(() => currentVersion(files), /apps\/hold\/package\.json: 0\.0\.9/);
  delete files[FILES.cargoLock];
  assert.throws(() => currentVersion(files), /Cargo\.lock hold-core: \(not found\)/);
});

test("changelogSection groups Conventional Commit subjects", () => {
  const section = changelogSection(
    "0.2.0",
    "2026-12-09",
    [
      "chore: release v0.1.9",
      "feat: add the dock (#3)",
      "fix(shell): keep the taskbar",
      "feat!: drop settings v0",
      "docs: explain the bench",
      "Tweak things",
    ],
    "v0.1.0",
  );
  assert.equal(
    section,
    [
      "## 0.2.0 - 2026-12-09",
      "",
      "### Features",
      "",
      "- add the dock (#3)",
      "- **breaking:** drop settings v0",
      "",
      "### Fixes",
      "",
      "- keep the taskbar",
      "",
      "### Other",
      "",
      "- explain the bench",
      "- Tweak things",
      "",
    ].join("\n"),
  );
  assert.match(changelogSection("0.2.0", "2026-12-09", [], "v0.1.0"), /No commits since v0\.1\.0\./);
});

test("prependSection puts the new section above the newest one", () => {
  const existing = "# Changelog\n\nIntro.\n\n## 0.1.0 - 2026-12-08\n\nFirst.\n";
  assert.equal(
    prependSection(existing, "## 0.2.0 - 2026-12-09\n\n- new\n"),
    "# Changelog\n\nIntro.\n\n## 0.2.0 - 2026-12-09\n\n- new\n\n## 0.1.0 - 2026-12-08\n\nFirst.\n",
  );
  assert.equal(prependSection(undefined, "## 0.1.0 - x\n"), "# Changelog\n\n## 0.1.0 - x\n");
});

test("prependSection moves the introduction of Unreleased under the new heading, and only that", () => {
  const section = "## 0.2.0 - x\n\n### Features\n\n- new\n";
  const old = "## 0.1.0 - w\n\nFirst.\n";
  const lists = "### Features\n\n- by hand\n\n";
  const moved = `# Changelog\n\n## 0.2.0 - x\n\nNot tried by the owner.\n\nTwo paragraphs.\n\n### Features\n\n- new\n\n## Unreleased\n\n${lists}${old}`;
  const existing = `# Changelog\n\n## Unreleased\n\nNot tried by the owner.\n\nTwo paragraphs.\n\n${lists}${old}`;
  assert.equal(prependSection(existing, section), moved);
  assert.equal(prependSection(existing.replace(/\n/g, "\r\n"), section), moved.replace(/\n/g, "\r\n"));
  // with no blank line under the heading, or two
  for (const gap of ["\n", "\n\n\n"]) {
    assert.equal(prependSection(existing.replace("## Unreleased\n\n", `## Unreleased${gap}`), section), moved);
  }
  // without one, nothing moves
  assert.equal(
    prependSection(`# Changelog\n\n## Unreleased\n\n${lists}${old}`, section),
    `# Changelog\n\n${section}\n## Unreleased\n\n${lists}${old}`,
  );
  assert.equal(prependSection(`# Changelog\n\n## Unreleased\n\n${old}`, section), `# Changelog\n\n${section}\n## Unreleased\n\n${old}`);
});

function scratch() {
  const dir = mkdtempSync(join(tmpdir(), "hold-version-"));
  for (const path of Object.values(FILES)) {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    cpSync(join(REPO, path), join(dir, path));
  }
  // Hold's CHANGELOG.md may have no section yet: the scratch one has the current version's.
  writeFileSync(join(dir, "CHANGELOG.md"), `# Changelog\n\n## ${currentVersion(repoFiles())} - 2026-12-08\n\nFirst.\n`);
  const g = (...args) =>
    execFileSync("git", ["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...args], {
      cwd: dir,
      encoding: "utf8",
    });
  g("init", "-q", "-b", "main");
  g("config", "user.email", "test@example.invalid");
  g("config", "user.name", "test");
  // Windows runners set core.autocrlf: a checkout would rewrite the copies in CRLF.
  g("config", "core.autocrlf", "false");
  g("add", ".");
  g("commit", "-q", "-m", "feat: first");
  return { dir, g, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

function capture(dir, args) {
  const out = [];
  const err = [];
  const code = run(dir, args, { log: (m) => out.push(m), error: (m) => err.push(m), date: "2026-12-09" });
  return { code, out: out.join("\n"), err: err.join("\n") };
}

test("run bumps every file and lists commits since the last tag", (t) => {
  const { dir, g, cleanup } = scratch();
  t.after(cleanup);
  const current = currentVersion(repoFiles());
  g("tag", "-a", `v${current}`, "-m", "tag");
  g("commit", "-q", "--allow-empty", "-m", "fix: second (#2)");
  g("checkout", "-q", "-b", "side");
  g("commit", "-q", "--allow-empty", "-m", "feat: third");
  g("checkout", "-q", "main");
  g("merge", "-q", "--no-ff", "side", "-m", "Merge branch side");

  const r = capture(dir, ["99.0.0", "--no-notes"]);
  assert.equal(r.code, 0, r.err);
  const files = Object.fromEntries(Object.values(FILES).map((p) => [p, readFileSync(join(dir, p), "utf8")]));
  assert.equal(currentVersion(files), "99.0.0");
  const changelog = readFileSync(join(dir, "CHANGELOG.md"), "utf8");
  const section = changelog.slice(changelog.indexOf("## 99.0.0"), changelog.indexOf(`## ${current}`));
  assert.equal(section, "## 99.0.0 - 2026-12-09\n\n### Features\n\n- third\n\n### Fixes\n\n- second (#2)\n\n");
  assert.match(r.out, /git commit -m "chore: release v99\.0\.0"/);
  assert.match(r.out, /git push origin v99\.0\.0/);
  assert.equal(g("log", "--format=%s", "-1").trim(), "Merge branch side", "no commit made");
  assert.equal(g("tag").trim(), `v${current}`, "no tag made");

  assert.equal(capture(dir, ["--check"]).code, 0);
  assert.equal(capture(dir, ["99.0.0"]).code, 1, "same version again");
});

test("run without a tag takes every commit", (t) => {
  const { dir, cleanup } = scratch();
  t.after(cleanup);
  const r = capture(dir, ["99.0.0", "--no-notes"]);
  assert.equal(r.code, 0, r.err);
  assert.match(readFileSync(join(dir, "CHANGELOG.md"), "utf8"), /## 99\.0\.0 - 2026-12-09\n\n### Features\n\n- first\n/);
  assert.match(r.out, /since the start/);
});

test("run refuses a lower, equal or malformed version and changes nothing", (t) => {
  const { dir, g, cleanup } = scratch();
  t.after(cleanup);
  const current = currentVersion(repoFiles());
  assert.equal(capture(dir, [current]).code, 1);
  assert.equal(capture(dir, ["0.0.1"]).code, 1);
  assert.equal(capture(dir, ["1.2"]).code, 2);
  assert.equal(capture(dir, ["--force"]).code, 2);
  assert.equal(capture(dir, []).code, 2);
  assert.equal(g("status", "--porcelain").trim(), "");
});

test("--check fails when a spot disagrees", (t) => {
  const { dir, cleanup } = scratch();
  t.after(cleanup);
  const path = join(dir, FILES.tauriConf);
  writeFileSync(path, readFileSync(path, "utf8").replace(/"version": "[^"]*"/, '"version": "5.0.0"'));
  const r = capture(dir, ["--check"]);
  assert.equal(r.code, 1);
  assert.match(r.err, /tauri\.conf\.json: 5\.0\.0/);
  assert.equal(capture(dir, ["99.0.0"]).code, 1, "no bump from a split state");
});

test("a final release skips pre-release tags; a pre-release does not", (t) => {
  const { dir, g, cleanup } = scratch();
  t.after(cleanup);
  g("tag", "-a", "v0.0.1", "-m", "tag");
  g("commit", "-q", "--allow-empty", "-m", "feat: before the rc");
  g("tag", "-a", "v0.0.2-rc.1", "-m", "tag");
  g("commit", "-q", "--allow-empty", "-m", "fix: after the rc");

  const rc = capture(dir, ["99.0.0-rc.1"]);
  assert.equal(rc.code, 0, rc.err);
  let changelog = readFileSync(join(dir, "CHANGELOG.md"), "utf8");
  assert.match(rc.out, /since v0\.0\.2-rc\.1/);
  assert.doesNotMatch(changelog.slice(0, changelog.indexOf(`## ${currentVersion(repoFiles())} `)), /before the rc/);

  g("checkout", "-q", "--", ".");
  const final = capture(dir, ["99.0.0", "--no-notes"]);
  assert.equal(final.code, 0, final.err);
  changelog = readFileSync(join(dir, "CHANGELOG.md"), "utf8");
  assert.match(final.out, /since v0\.0\.1\./);
  assert.match(changelog, /## 99\.0\.0 - 2026-12-09\n\n### Features\n\n- before the rc\n\n### Fixes\n\n- after the rc\n/);
});

test("run rejects a leading v with a clear message", (t) => {
  const { dir, g, cleanup } = scratch();
  t.after(cleanup);
  const r = capture(dir, ["v99.0.0"]);
  assert.equal(r.code, 2);
  assert.match(r.err, /without the v \("99\.0\.0"\)/);
  assert.equal(g("status", "--porcelain").trim(), "");
});

const NEWS = "apps/hold/whats-new/99.0.0";

/** A scratch repo whose commits since the last final release are `subjects`. */
function released(t, ...subjects) {
  const repo = scratch();
  t.after(repo.cleanup);
  repo.g("tag", "-a", "v0.0.1", "-m", "tag");
  for (const subject of subjects) repo.g("commit", "-q", "--allow-empty", "-m", subject);
  return repo;
}

/** Commits the news of 99.0.0, with the files of its one feature, or without those `missing`. */
function addNews({ dir, g }, missing = []) {
  const folder = join(dir, NEWS);
  mkdirSync(folder, { recursive: true });
  const feature = { id: "demo", seconds: 5, title: "Titre", text: "Texte." };
  writeFileSync(join(folder, "notes.json"), JSON.stringify({ version: "99.0.0", features: [feature] }));
  for (const file of ["demo.webm", "demo.webp"]) if (!missing.includes(file)) writeFileSync(join(folder, file), "V_VP8");
  g("add", ".");
  g("commit", "-q", "-m", "chore: clips");
}

test("a final release with a feature and no news is refused before anything is written", (t) => {
  for (const subject of ["feat: a", "feat(shell): a", "feat!: a", "feat(shell)!: a"]) {
    const { dir, g } = released(t, subject, "fix: b");
    const r = capture(dir, ["99.0.0"]);
    assert.equal(r.code, 1, subject);
    assert.equal(
      r.err,
      `release-version: 99.0.0 has new features but no ${NEWS}.\n` +
        "Film their clips there (CONTRIBUTING.md), or pass --no-notes if nobody will see the feature.",
    );
    assert.equal(r.out, "");
    assert.equal(g("status", "--porcelain").trim(), "", subject);
  }
});

test("a final release with its news goes through", (t) => {
  const repo = released(t, "feat: a");
  addNews(repo);
  const r = capture(repo.dir, ["99.0.0"]);
  assert.equal(r.code, 0, r.err);
});

test("a final release whose news are not whole is refused, the problem named", (t) => {
  // (a folder is checked even when no commit is a feature)
  for (const subject of ["feat: a", "fix: b"]) {
    const repo = released(t, subject);
    addNews(repo, ["demo.webp"]);
    const r = capture(repo.dir, ["99.0.0"]);
    assert.equal(r.code, 1, subject);
    assert.equal(r.err, `release-version: ${NEWS} is not ready:\n  99.0.0/demo.webp is missing\nFix them, or pass --no-notes.`);
    assert.equal(repo.g("status", "--porcelain").trim(), "", subject);
    assert.equal(capture(repo.dir, ["99.0.0", "--no-notes"]).code, 0, subject);
  }
});

test("--no-notes releases a feature without news", (t) => {
  const { dir } = released(t, "feat: a");
  const r = capture(dir, ["99.0.0", "--no-notes"]);
  assert.equal(r.code, 0, r.err);
});

test("no news are asked of fixes, nor of the word feat elsewhere", (t) => {
  const { dir } = released(t, "fix: a feat: of no kind", "docs(feat): b", "feature: c", "chore: feat", "Feat of arms");
  const r = capture(dir, ["99.0.0"]);
  assert.equal(r.code, 0, r.err);
});

test("a feature already in a final release asks for nothing", (t) => {
  const { dir, g } = released(t, "feat: a");
  g("tag", "-a", "v0.0.2", "-m", "tag");
  g("commit", "-q", "--allow-empty", "-m", "fix: b");
  const r = capture(dir, ["99.0.0"]);
  assert.equal(r.code, 0, r.err);
});

test("a pre-release is never held back", (t) => {
  const repo = released(t, "feat: a");
  addNews(repo, ["demo.webm"]);
  const r = capture(repo.dir, ["99.0.0-rc.1"]);
  assert.equal(r.code, 0, r.err);
});

test("an unknown option after a version is refused and writes nothing", (t) => {
  const { dir, g } = released(t, "fix: a");
  const r = capture(dir, ["99.0.0", "--force"]);
  assert.equal(r.code, 2);
  assert.match(r.err, /usage: pnpm release-version <x\.y\.z> \[--no-notes\] \| --check/);
  assert.equal(g("status", "--porcelain").trim(), "");
});

test("--no-notes goes with a version, and after it", (t) => {
  const { dir, g } = released(t, "fix: a");
  for (const args of [["--no-notes"], ["--check", "--no-notes"], ["--no-notes", "99.0.0"], ["--no-notes", "--no-notes"]]) {
    const r = capture(dir, args);
    assert.equal(r.code, 2, args.join(" "));
    assert.match(r.err, /usage: pnpm release-version <x\.y\.z> \[--no-notes\] \| --check/, args.join(" "));
  }
  assert.equal(g("status", "--porcelain").trim(), "");
});
