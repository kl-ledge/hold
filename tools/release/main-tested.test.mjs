import { strict as assert } from "node:assert";
import { test } from "node:test";
import { decide, outsidePackages, staleCache } from "./main-tested.mjs";

const REPO = "kl-ledge/hold";
const HEAD = "2".repeat(40);
const COMMIT = "3".repeat(40);
const TREE = "a".repeat(40);

const lock = (hold, serde) => `version = 4

[[package]]
name = "hold-core"
version = "${hold}"
dependencies = [
 "serde",
]

[[package]]
name = "serde"
version = "${serde}"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "00"
`;

/** A GitHub whose pull request run tested `tested`. */
function api(tested) {
  return (path) => {
    if (path.endsWith(`/commits/${COMMIT}`)) return { commit: { tree: { sha: TREE } }, parents: [{ sha: "1".repeat(40) }, { sha: HEAD }] };
    if (path.includes("/workflows/")) {
      return {
        workflow_runs: [
          { id: 7, html_url: "run 7", head_sha: HEAD, status: "completed", conclusion: "success", head_repository: { full_name: REPO } },
        ],
      };
    }
    return { artifacts: [{ name: `tested-tree-${tested}` }] };
  };
}

const push = (over) =>
  decide({
    api: api(TREE),
    repository: REPO,
    workflow: "ci.yml",
    commit: COMMIT,
    changed: () => ["crates/hold-core/src/lib.rs"],
    read: () => "",
    ...over,
  });

test("a tree its pull request tested is not tested again", () => {
  assert.equal(push({}).skip, true);
});

test("a tree no pull request tested is tested", () => {
  assert.equal(push({ api: api("b".repeat(40)) }).skip, false);
});

test("a tested tree with new dependencies runs, for the cache", () => {
  const d = push({ changed: () => ["Cargo.lock"], read: (side) => lock("0.1.0", side === "before" ? "1.0.0" : "1.0.1") });
  assert.equal(d.skip, false);
  assert.match(d.says, /Cargo\.lock changes the Rust cache/);
});

test("a release, which changes Hold's own version alone, is not tested again", () => {
  const d = push({ changed: () => ["Cargo.lock", "Cargo.toml"], read: (side) => lock(side === "before" ? "0.1.0" : "0.2.0", "1.0.0") });
  assert.equal(d.skip, true);
});

test("changes that cannot be read are a doubt: the jobs run", () => {
  const d = push({
    changed: () => {
      throw new Error("bad revision");
    },
  });
  assert.equal(d.skip, false);
  assert.match(d.says, /bad revision/);
});

test("a crate's manifest and the toolchain make the cache stale, the vendored copy does not", () => {
  const none = () => "";
  assert.equal(staleCache(["crates/hold-win/Cargo.toml"], none), "crates/hold-win/Cargo.toml");
  assert.equal(staleCache(["rust-toolchain.toml"], none), "rust-toolchain.toml");
  assert.equal(staleCache(["vendor/rustyfiles/Cargo.toml", "docs/a.md"], none), undefined);
});

test("only packages with a source are from outside, whatever the line ends", () => {
  assert.match(outsidePackages(lock("1", "2")), /^name = "serde"/);
  assert.equal(outsidePackages(lock("1", "2").replaceAll("\n", "\r\n")), outsidePackages(lock("9", "2")));
});
