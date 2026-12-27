// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth tools/release/latest-json.test.mjs at 34129a2, adapted for Hold.

import { strict as assert } from "node:assert";
import { test } from "node:test";
import { assetUrl, pickInstaller, updateManifest } from "./latest-json.mjs";

test("the manifest has the fields tauri-plugin-updater reads, for windows-x86_64", () => {
  const manifest = updateManifest({
    version: "0.3.0",
    notes: "### Features\n\n- self-update (#46)\n",
    pubDate: new Date("2026-12-08T18:00:00Z"),
    signature: "c2lnbmF0dXJl\n",
    url: "https://example.test/Hold_0.3.0_x64-setup.exe",
  });
  assert.deepEqual(manifest, {
    version: "0.3.0",
    notes: "### Features\n\n- self-update (#46)",
    pub_date: "2026-12-08T18:00:00.000Z",
    platforms: {
      "windows-x86_64": {
        signature: "c2lnbmF0dXJl",
        url: "https://example.test/Hold_0.3.0_x64-setup.exe",
      },
    },
  });
});

test("an empty signature or a bad version is refused", () => {
  const base = { version: "0.3.0", notes: "- n", pubDate: new Date(0), signature: "x", url: "https://e.test/a.exe" };
  assert.throws(() => updateManifest({ ...base, signature: " \n" }), /signature/);
  assert.throws(() => updateManifest({ ...base, version: "v0.3.0" }), /version/);
  assert.throws(() => updateManifest({ ...base, url: "http://e.test/a.exe" }), /https/);
  assert.throws(() => updateManifest({ ...base, notes: " " }), /notes/);
});

test("the installer of this version and its signature are picked, older ones ignored", () => {
  const files = ["Hold_0.2.0_x64-setup.exe", "Hold_0.2.0_x64-setup.exe.sig", "Hold_0.3.0_x64-setup.exe", "Hold_0.3.0_x64-setup.exe.sig"];
  assert.deepEqual(pickInstaller(files, "0.3.0"), {
    exe: "Hold_0.3.0_x64-setup.exe",
    sig: "Hold_0.3.0_x64-setup.exe.sig",
  });
});

test("a missing installer or signature is an error", () => {
  assert.throws(() => pickInstaller(["Hold_0.2.0_x64-setup.exe"], "0.3.0"), /no installer/);
  assert.throws(() => pickInstaller(["Hold_0.3.0_x64-setup.exe"], "0.3.0"), /no signature/);
});

test("the asset URL joins the release download base and the file name", () => {
  assert.equal(
    assetUrl("https://github.com/kl-ledge/hold-app/releases/download/v0.3.0/", "Hold_0.3.0_x64-setup.exe"),
    "https://github.com/kl-ledge/hold-app/releases/download/v0.3.0/Hold_0.3.0_x64-setup.exe",
  );
});

test("an installer name outside letters, digits, dot, underscore and dash is refused", () => {
  for (const exe of ["My Hold_0.3.0_x64-setup.exe", "Hold_0.3.0_x64%2F-setup.exe", "Höld_0.3.0_x64-setup.exe"]) {
    assert.throws(() => pickInstaller([exe, `${exe}.sig`], "0.3.0"), /installer name/);
  }
});
