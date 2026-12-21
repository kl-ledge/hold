// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/release/release-notes.test.mjs at 695ee0c, adapted for Hold.

import { strict as assert } from "node:assert";
import { test } from "node:test";
import { releaseNotes } from "./release-notes.mjs";

const CHANGELOG = `# Changelog

Newest first.

## 0.21.0-rc.1 - 2026-12-22

### Fixes

- a pre-release fix (#150)

## 0.20.0 - 2026-12-20

### Features

- show apps asking for attention (#137)

### Other

- what's new for v0.20.0 (#138)

## 0.19.1 - 2026-12-19

### Fixes

- keep the size pill above its tile (#135)
`;

test("the section of the version, without its heading, up to the next one", () => {
  assert.equal(
    releaseNotes(CHANGELOG, "0.20.0"),
    "### Features\n\n- show apps asking for attention (#137)\n\n### Other\n\n- what's new for v0.20.0 (#138)",
  );
});

test("the last section runs to the end, and a pre-release has its own", () => {
  assert.equal(releaseNotes(CHANGELOG, "0.19.1"), "### Fixes\n\n- keep the size pill above its tile (#135)");
  assert.equal(releaseNotes(CHANGELOG, "0.21.0-rc.1"), "### Fixes\n\n- a pre-release fix (#150)");
});

test("CRLF line endings give the same notes", () => {
  assert.equal(releaseNotes(CHANGELOG.replace(/\n/g, "\r\n"), "0.19.1"), "### Fixes\n\n- keep the size pill above its tile (#135)");
});

test("a missing or empty section is an error, and a prefix is not a match", () => {
  assert.throws(() => releaseNotes(CHANGELOG, "0.22.0"), /no section for 0\.22\.0/);
  assert.throws(() => releaseNotes(CHANGELOG, "0.21.0"), /no section for 0\.21\.0/);
  assert.throws(() => releaseNotes("# Changelog\n\n## 0.3.0 - 2026-12-08\n\n## 0.2.0\n", "0.3.0"), /empty/);
});
