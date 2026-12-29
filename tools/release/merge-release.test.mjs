import { strict as assert } from "node:assert";
import { test } from "node:test";
import { obstacles } from "./merge-release.mjs";

const REPO = "kl-ledge/hold";
const MAIN = "1".repeat(40);
const HEAD = "2".repeat(40);
const TRIAL = "3".repeat(40);
const TREE = "a".repeat(40);
const IDS = { "build-windows.yml": 1, "ci.yml": 2, "ci-windows.yml": 3 };

/** A GitHub with pull request 9; `tested` gives the tree each workflow tested, none if absent. */
function github({ pr = {}, main = MAIN, tested = { "build-windows.yml": TREE, "ci.yml": TREE, "ci-windows.yml": TREE } } = {}) {
  return (path) => {
    if (path === `repos/${REPO}/pulls/9`) {
      return {
        state: "open",
        base: { ref: "main" },
        head: { ref: "chore/release-v1.2.3", sha: HEAD },
        mergeable: true,
        merge_commit_sha: TRIAL,
        ...pr,
      };
    }
    if (path === `repos/${REPO}/commits/main`) return { sha: main };
    if (path === `repos/${REPO}/commits/${TRIAL}`) return { commit: { tree: { sha: TREE } }, parents: [{ sha: MAIN }, { sha: HEAD }] };
    const workflow = Object.keys(IDS).find((w) => path.includes(`/workflows/${w}/`));
    if (workflow) {
      const run = {
        id: IDS[workflow],
        html_url: "url",
        head_sha: HEAD,
        status: "completed",
        conclusion: "success",
        head_repository: { full_name: REPO },
      };
      return { workflow_runs: tested[workflow] ? [run] : [] };
    }
    const id = Number(path.match(/runs\/(\d+)\/artifacts/)[1]);
    return { artifacts: [{ name: `tested-tree-${tested[Object.keys(IDS).find((w) => IDS[w] === id)]}` }] };
  };
}
const why = (over) => obstacles(github(over), { repository: REPO, number: "9" }).why;

test("a release tested on the tree it would merge may be merged", () => {
  assert.deepEqual(why(), []);
});

test("main moved since the tests: not merged", () => {
  assert.match(why({ main: "4".repeat(40) }).join(), /trial merge is not of main/);
  const old = "b".repeat(40);
  const got = why({ tested: { "build-windows.yml": old, "ci.yml": old, "ci-windows.yml": old } });
  assert.equal(got.length, 4);
  assert.match(got[0], /build-windows\.yml: no pull request run tested tree/);
});

test("a workflow that did not run: not merged", () => {
  const got = why({ tested: { "build-windows.yml": TREE, "ci.yml": TREE } });
  assert.match(got[0], /^ci-windows\.yml: /);
});

test("another pull request, a closed one or a conflict: not merged", () => {
  assert.match(why({ pr: { head: { ref: "feat/x", sha: HEAD } } }).join(), /not a release branch/);
  assert.match(why({ pr: { state: "closed" } }).join(), /not open/);
  assert.match(why({ pr: { mergeable: false } }).join(), /conflict/);
});
