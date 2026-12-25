import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const tauri = new URL("../../apps/hold/src-tauri/", import.meta.url);
const read = (name) => readFileSync(new URL(name, tauri), "utf8");

test("the installer tries every file it replaces before it changes any", () => {
  const files = ["tauri.conf.json", "tauri.bundle.conf.json"].flatMap((name) => Object.values(JSON.parse(read(name)).bundle.resources));
  const tried = [...read("installer/hooks.nsh").matchAll(/^ +!insertmacro HOLD_WRITABLE "(.+)"$/gm)].map((m) => m[1]);
  // (hold-mcp.exe is put aside instead, and the uninstaller is no resource)
  const wanted = [...files.filter((file) => file !== "hold-mcp.exe"), "uninstall.exe"];
  assert.deepEqual(tried.sort(), wanted.sort());
});
