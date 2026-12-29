/// <reference types="vite/client" />
import { expect, test } from "vitest";
import build from "../../src-tauri/build.rs?raw";
import main from "../../src-tauri/capabilities/main.json";
import settings from "../../src-tauri/capabilities/settings.json";
import app from "../../src-tauri/src/main.rs?raw";
import ipc from "./ipc.ts?raw";

// The app's own Rust test (commands/allow_list.rs) checks the same on Windows alone: these run with the views' tests.

/**
 * The text between `open` and the next `]`.
 * @param source - A Rust file.
 * @param open - What starts the list.
 * @returns The list's body.
 */
function list(source: string, open: string): string {
  const body = source.split(open)[1]?.split("]")[0];
  expect(body, open).toBeTruthy();
  return body!;
}

test("every command registered in main.rs is in build.rs's allow-list, and the reverse", () => {
  const registered = [...list(app, "generate_handler![").matchAll(/::(\w+)\s*,/g)].map((m) => m[1]!);
  const allowed = [...list(build, ".commands(&[").matchAll(/"(\w+)"/g)].map((m) => m[1]!);
  expect(registered).toContain("rows");
  expect([...registered].sort()).toEqual([...allowed].sort());
});

test("every connection and bastion command the views call is granted to its window", () => {
  const invoked = [...ipc.matchAll(/"((?:connection|bastion)_\w+)"/g)].map((m) => m[1]!);
  expect(invoked).toContain("connection_create");
  // the drives' window's « Ouvrir dans un nouvel onglet » is the files window's; the others, Paramètres › Connexions'
  const ofMain = ["connection_open_tab"];
  const missing = invoked.filter((name) => !(ofMain.includes(name) ? main : settings).permissions.includes(`allow-${name.replaceAll("_", "-")}`));
  expect(missing).toEqual([]);
});
