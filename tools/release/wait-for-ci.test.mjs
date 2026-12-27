// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.

// wait-for-ci.sh run as release.yml runs it, against a fake `gh` that answers from a table and
// notes every path asked.

import { strict as assert } from "node:assert";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("./wait-for-ci.sh", import.meta.url));
const REPO = "kl-ledge/hold-app";
const MAIN = "1".repeat(40);
const HEAD = "2".repeat(40);
const COMMIT = "3".repeat(40);
const TREE = "a".repeat(40);

// `gh api <path> [--jq <filter>]`: the answer to <path>, as JSON; one given as a string is
// already filtered and printed as it is. A path not in the table fails, as GitHub's 404.
const FAKE_GH = `#!/usr/bin/env node
const fs = require("node:fs");
const [, , verb, path] = process.argv;
fs.appendFileSync(process.env.FAKE_GH_LOG, path + "\\n");
const answers = JSON.parse(fs.readFileSync(process.env.FAKE_GH_ANSWERS, "utf8"));
if (verb !== "api" || !(path in answers)) {
  process.stderr.write("gh: Not Found (HTTP 404)\\n");
  process.exit(1);
}
const a = answers[path];
process.stdout.write(typeof a === "string" ? a + "\\n" : JSON.stringify(a));
`;

const commitAnswer = { sha: COMMIT, commit: { tree: { sha: TREE } }, parents: [{ sha: MAIN }, { sha: HEAD }] };
const prRuns = (workflow) => `repos/${REPO}/actions/workflows/${workflow}/runs?head_sha=${HEAD}&event=pull_request&status=success&per_page=20`;
const pushState = (workflow) => `repos/${REPO}/actions/workflows/${workflow}/runs?head_sha=${COMMIT}&event=push&per_page=1`;
const prRun = (id) => ({
  id,
  html_url: `https://github.com/${REPO}/actions/runs/${id}`,
  head_sha: HEAD,
  status: "completed",
  conclusion: "success",
  head_repository: { full_name: REPO },
});

/** Runs the script for COMMIT against these answers: its exit code, output and the paths asked. */
function waitForCi(answers) {
  const dir = mkdtempSync(join(tmpdir(), "wait-for-ci-"));
  try {
    writeFileSync(join(dir, "gh"), FAKE_GH);
    chmodSync(join(dir, "gh"), 0o755);
    writeFileSync(join(dir, "answers.json"), JSON.stringify(answers));
    writeFileSync(join(dir, "asked.log"), "");
    const r = spawnSync("bash", [SCRIPT, COMMIT], {
      encoding: "utf8",
      timeout: 30_000,
      env: {
        ...process.env,
        PATH: `${dir}:${process.env.PATH}`,
        GH_TOKEN: "fake",
        GITHUB_REPOSITORY: REPO,
        WAIT_START: "0",
        WAIT_END: "0",
        FAKE_GH_LOG: join(dir, "asked.log"),
        FAKE_GH_ANSWERS: join(dir, "answers.json"),
      },
    });
    const asked = readFileSync(join(dir, "asked.log"), "utf8").split("\n").filter(Boolean);
    return { code: r.status, out: r.stdout + r.stderr, asked };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const smokeProven = {
  [`repos/${REPO}/commits/${COMMIT}`]: commitAnswer,
  [prRuns("build-windows.yml")]: { workflow_runs: [prRun(13)] },
  [`repos/${REPO}/actions/runs/13/artifacts?per_page=100`]: { artifacts: [{ name: `tested-tree-${TREE}` }] },
};

const proven = {
  ...smokeProven,
  [prRuns("ci.yml")]: { workflow_runs: [prRun(11)] },
  [prRuns("ci-windows.yml")]: { workflow_runs: [prRun(12)] },
  [`repos/${REPO}/actions/runs/11/artifacts?per_page=100`]: { artifacts: [{ name: `tested-tree-${TREE}` }] },
  [`repos/${REPO}/actions/runs/12/artifacts?per_page=100`]: { artifacts: [{ name: `tested-tree-${TREE}` }] },
};

test("pull request runs that tested the tagged tree are enough: main's runs are not waited for", () => {
  const r = waitForCi(proven);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /build-windows\.yml: .*runs\/13/);
  assert.match(r.out, /ci\.yml: .*runs\/11/);
  assert.match(r.out, /ci-windows\.yml: .*runs\/12/);
  assert.deepEqual(
    r.asked.filter((p) => p.includes("event=push")),
    [],
  );
});

test("without the smoke test's proof nothing is published, even with CI and CI Windows proved", () => {
  const r = waitForCi({
    ...proven,
    [`repos/${REPO}/actions/runs/13/artifacts?per_page=100`]: { artifacts: [] },
    [pushState("build-windows.yml")]: "success",
  });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /build-windows\.yml: no pull request run tested tree/);
  assert.match(r.out, /run the smoke test on the release pull request/);
  assert.match(r.out, /nothing is published/);
});

test("the smoke test is never waited for on main: a push run of build-windows is not asked for", () => {
  const r = waitForCi({
    ...proven,
    [prRuns("build-windows.yml")]: { workflow_runs: [] },
    [pushState("build-windows.yml")]: "success",
  });
  assert.equal(r.code, 1, r.out);
  assert.deepEqual(
    r.asked.filter((p) => p.includes("event=push")),
    [],
  );
});

test("the smoke test's proof comes first: CI's runs are not waited for when it is missing", () => {
  const r = waitForCi({ ...proven, [prRuns("build-windows.yml")]: { workflow_runs: [] } });
  assert.equal(r.code, 1, r.out);
  assert.deepEqual(
    r.asked.filter((p) => p.includes("/ci.yml/") || p.includes("/ci-windows.yml/")),
    [],
  );
});

test("without that proof, main's push runs are waited for, as before", () => {
  const r = waitForCi({
    ...proven,
    [`repos/${REPO}/actions/runs/12/artifacts?per_page=100`]: { artifacts: [] },
    [pushState("ci-windows.yml")]: "success",
  });
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /ci-windows\.yml: no pull request run tested tree/);
  assert.match(r.out, /ci-windows\.yml: success/);
  assert.deepEqual(
    r.asked.filter((p) => p.includes("event=push")),
    [pushState("ci-windows.yml")],
  );
});

test("without that proof, a failed push run still publishes nothing", () => {
  const r = waitForCi({
    ...proven,
    [`repos/${REPO}/actions/runs/11/artifacts?per_page=100`]: { artifacts: [] },
    [pushState("ci.yml")]: "failure",
  });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /nothing is published/);
});

test("GitHub not answering CI's proof questions falls back to the push runs, never to a release", () => {
  const r = waitForCi({ ...smokeProven, [pushState("ci.yml")]: "none", [pushState("ci-windows.yml")]: "none" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /ci\.yml: no proof/);
  assert.match(r.out, /still "none"/);
});

test("GitHub not answering at all publishes nothing", () => {
  const r = waitForCi({});
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /build-windows\.yml: no proof/);
  assert.match(r.out, /nothing is published/);
});
