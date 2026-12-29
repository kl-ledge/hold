// Whether a push on main can skip a workflow's jobs: its pull request already tested the very
// same tree (pr-proof.mjs), and main's Rust cache does not have to be made again.
//
// Only main writes the Rust cache (.github/actions/setup). Its key follows the packages of
// Cargo.lock that come from outside, the crates' Cargo.toml and rust-toolchain.toml: a merge that
// changes one of them runs the jobs even when it is proved, or no later pull request would find
// its dependencies built. A new version of Hold alone changes none of them.
//
// Usage: GH_TOKEN=… GITHUB_REPOSITORY=owner/name node tools/release/main-tested.mjs <workflow> <commit>
// from a checkout that has the commit and its first parent. Writes `skip=true` or `skip=false` to
// $GITHUB_OUTPUT. Any doubt is `false`: the jobs run.

import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { gh, proof } from "./pr-proof.mjs";

/** The packages of a Cargo.lock that are not the workspace's own, as one text to compare. */
export function outsidePackages(lock) {
  return lock
    .replaceAll("\r\n", "\n")
    .split("[[package]]\n")
    .slice(1)
    .filter((p) => /^source = /m.test(p))
    .map((p) => p.trim())
    .join("\n\n");
}

/** The file whose change makes main's Rust cache stale, or undefined. `read(side, path)` gives a file's text. */
export function staleCache(changed, read) {
  return changed.find((path) => {
    if (path === "rust-toolchain.toml") return true;
    if (path === "Cargo.lock") return outsidePackages(read("before", path)) !== outsidePackages(read("after", path));
    // (the root Cargo.toml is not in the cache's key: it holds no package)
    return path.endsWith("/Cargo.toml") && !path.startsWith("vendor/");
  });
}

/** `{ skip, says }` for a commit of main. */
export function decide({ api, repository, workflow, commit, changed, read }) {
  const p = proof(api, { repository, workflow, commit });
  if (p.run === undefined) return { skip: false, says: p.says };
  try {
    const stale = staleCache(changed(), read);
    if (stale !== undefined) return { skip: false, says: `${p.says}, but ${stale} changes the Rust cache` };
  } catch (e) {
    return { skip: false, says: `${p.says}, but what it changes is not known: ${e.message.trim()}` };
  }
  return { skip: true, says: p.says };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [workflow, commit] = process.argv.slice(2);
  const repository = process.env.GITHUB_REPOSITORY;
  if (!workflow || !commit || !repository) {
    console.error("usage: GITHUB_REPOSITORY=owner/name node tools/release/main-tested.mjs <workflow> <commit>");
    process.exit(2);
  }
  const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  const d = decide({
    api: gh,
    repository,
    workflow,
    commit,
    changed: () => git("diff", "--name-only", `${commit}^1`, commit).split("\n").filter(Boolean),
    read: (side, path) => git("show", `${side === "before" ? `${commit}^1` : commit}:${path}`),
  });
  console.log(`${d.skip ? "skipped" : "run"}: ${d.says}`);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `skip=${d.skip}\n`);
}
