// `pnpm release-merge <pull request>`: merges a release pull request, only if a tag on the merge
// can be published. GitHub's own trial merge of the pull request says what the merge would hold:
// it must start from main as it is now, and the smoke test, CI and CI Windows must each have
// passed on that very tree (pr-proof.mjs), as release.yml will ask. Otherwise nothing is merged.
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { gh, proof } from "./pr-proof.mjs";

const WORKFLOWS = ["build-windows.yml", "ci.yml", "ci-windows.yml"];

/** Why the pull request must not be merged now (empty: it may), and its head. */
export function obstacles(api, { repository, number }) {
  const pr = api(`repos/${repository}/pulls/${number}`);
  const why = [];
  if (pr.state !== "open") why.push(`#${number} is not open`);
  if (pr.base.ref !== "main") why.push(`#${number} goes into ${pr.base.ref}, not main`);
  if (!pr.head.ref.startsWith("chore/release-v")) why.push(`${pr.head.ref} is not a release branch (chore/release-v*)`);
  if (why.length > 0) return { why, head: pr.head.sha };
  if (pr.mergeable !== true || !pr.merge_commit_sha) {
    return { why: ["GitHub has no trial merge yet, or there is a conflict: try again in a moment"], head: pr.head.sha };
  }
  const trial = api(`repos/${repository}/commits/${pr.merge_commit_sha}`);
  const main = api(`repos/${repository}/commits/main`).sha;
  if (trial.parents[0]?.sha !== main || trial.parents[1]?.sha !== pr.head.sha) {
    return { why: ["GitHub's trial merge is not of main and the branch as they are now: try again in a moment"], head: pr.head.sha };
  }
  for (const workflow of WORKFLOWS) {
    const p = proof(api, { repository, workflow, commit: pr.merge_commit_sha });
    if (p.run === undefined) why.push(`${workflow}: ${p.says}`);
  }
  if (why.length > 0) why.push("if main moved since, merge it into the release branch and wait for every check again");
  return { why, head: pr.head.sha };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const number = process.argv[2];
  if (!/^\d+$/.test(number ?? "")) {
    console.error("usage: pnpm release-merge <pull request number>");
    process.exit(2);
  }
  const repository = process.env.GITHUB_REPOSITORY ?? "kl-ledge/hold";
  const { why, head } = obstacles(gh, { repository, number });
  if (why.length > 0) {
    console.error(`#${number} is not merged:\n${why.map((w) => `- ${w}`).join("\n")}`);
    process.exit(1);
  }
  execFileSync("gh", ["pr", "merge", number, "--repo", repository, "--merge", "--match-head-commit", head], { stdio: "inherit" });
  console.log(`#${number} is merged: tag the merge commit now, before anything else enters main.`);
}
