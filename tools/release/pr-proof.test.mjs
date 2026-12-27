// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.

import { strict as assert } from "node:assert";
import { test } from "node:test";
import { proof } from "./pr-proof.mjs";

const REPO = "kl-ledge/hold-app";
const MAIN = "1".repeat(40);
const HEAD = "2".repeat(40);
const COMMIT = "3".repeat(40);
const TREE = "a".repeat(40);
const OTHER_TREE = "b".repeat(40);

const RUNS = `repos/${REPO}/actions/workflows/ci.yml/runs?head_sha=${HEAD}&event=pull_request&status=success&per_page=20`;

function run(id, over = {}) {
  return {
    id,
    html_url: `https://github.com/${REPO}/actions/runs/${id}`,
    head_sha: HEAD,
    status: "completed",
    conclusion: "success",
    head_repository: { full_name: REPO },
    ...over,
  };
}

/** A GitHub that answers these paths, and fails on any other. */
function github(answers) {
  const base = {
    [`repos/${REPO}/commits/${COMMIT}`]: {
      sha: COMMIT,
      commit: { tree: { sha: TREE } },
      parents: [{ sha: MAIN }, { sha: HEAD }],
    },
    [RUNS]: { workflow_runs: [run(7)] },
    [`repos/${REPO}/actions/runs/7/artifacts?per_page=100`]: { artifacts: [{ name: `tested-tree-${TREE}` }] },
  };
  const all = { ...base, ...answers };
  return (path) => {
    if (!(path in all)) throw new Error(`unexpected ${path}`);
    if (all[path] instanceof Error) throw all[path];
    return all[path];
  };
}

const prove = (api) => proof(api, { repository: REPO, workflow: "ci.yml", commit: COMMIT });

test("a pull request run that tested the commit's own tree proves it", () => {
  const got = prove(github({}));
  assert.equal(got.run, 7);
  assert.equal(got.url, `https://github.com/${REPO}/actions/runs/7`);
  assert.match(got.says, /tested the same tree/);
});

test("a run that tested another tree (main moved since) proves nothing", () => {
  const got = prove(github({ [`repos/${REPO}/actions/runs/7/artifacts?per_page=100`]: { artifacts: [{ name: `tested-tree-${OTHER_TREE}` }] } }));
  assert.equal(got.run, undefined);
  assert.match(got.says, /no pull request run tested tree a{40}/);
});

test("a run without the artifact (made before this workflow wrote it) proves nothing", () => {
  const got = prove(github({ [`repos/${REPO}/actions/runs/7/artifacts?per_page=100`]: { artifacts: [] } }));
  assert.equal(got.run, undefined);
});

test("the second run may prove it when the first does not", () => {
  const got = prove(
    github({
      [RUNS]: { workflow_runs: [run(8), run(7)] },
      [`repos/${REPO}/actions/runs/8/artifacts?per_page=100`]: { artifacts: [{ name: `tested-tree-${OTHER_TREE}` }] },
    }),
  );
  assert.equal(got.run, 7);
});

test("a run that did not succeed, or not on this head, or from a fork, proves nothing", () => {
  for (const over of [
    { conclusion: "failure" },
    { status: "in_progress", conclusion: null },
    { head_sha: MAIN },
    { head_repository: { full_name: "someone/hold" } },
    { head_repository: null },
  ]) {
    const got = prove(github({ [RUNS]: { workflow_runs: [run(7, over)] } }));
    assert.equal(got.run, undefined, JSON.stringify(over));
  }
});

test("no run of the pull request proves nothing", () => {
  const got = prove(github({ [RUNS]: { workflow_runs: [] } }));
  assert.equal(got.run, undefined);
});

test("a commit that is not a merge of two parents proves nothing", () => {
  for (const parents of [[{ sha: MAIN }], [{ sha: MAIN }, { sha: HEAD }, { sha: COMMIT }]]) {
    const got = prove(github({ [`repos/${REPO}/commits/${COMMIT}`]: { sha: COMMIT, commit: { tree: { sha: TREE } }, parents } }));
    assert.equal(got.run, undefined);
    assert.match(got.says, /not a merge/);
  }
});

test("a tree that is not a commit id proves nothing", () => {
  const got = prove(
    github({
      [`repos/${REPO}/commits/${COMMIT}`]: { sha: COMMIT, commit: { tree: { sha: "x y" } }, parents: [{ sha: MAIN }, { sha: HEAD }] },
    }),
  );
  assert.equal(got.run, undefined);
});

test("GitHub failing to answer proves nothing, and says so", () => {
  const got = prove(github({ [RUNS]: new Error("HTTP 502") }));
  assert.equal(got.run, undefined);
  assert.match(got.says, /HTTP 502/);
});
