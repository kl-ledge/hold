import { strict as assert } from "node:assert";
import { test } from "node:test";
import { changelogSection } from "./changelog-notes.mjs";

const CHANGELOG = `# Changelog

Newest first.

## 0.2.0 - 2026-12-22

### Features

- two panes (#5)

## 0.2.0-rc.1 - 2026-12-21

### Fixes

- a fix (#4)

## 0.1.0 - 2026-12-21

### Features

- a window that lists (#2)
`;

test("a version's notes are its section, without its heading, up to the next one", () => {
  assert.equal(changelogSection(CHANGELOG, "0.2.0"), "### Features\n\n- two panes (#5)");
  assert.equal(changelogSection(CHANGELOG, "0.1.0"), "### Features\n\n- a window that lists (#2)");
});

test("a pre-release has its own section, not its final version's", () => {
  assert.equal(changelogSection(CHANGELOG, "0.2.0-rc.1"), "### Fixes\n\n- a fix (#4)");
});

test("a heading without a date is read too", () => {
  assert.equal(changelogSection("## 1.0.0\n\n- x\n", "1.0.0"), "- x");
});

test("a missing or empty section is refused", () => {
  assert.throws(() => changelogSection(CHANGELOG, "0.3.0"), /no "## 0\.3\.0" section/);
  assert.throws(() => changelogSection("## 0.3.0 - 2026-12-23\n\n## 0.2.0\n\n- x\n", "0.3.0"), /empty/);
  assert.throws(() => changelogSection(CHANGELOG, "0.2"), /not a version/);
});
