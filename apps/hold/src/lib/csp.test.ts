import { describe, expect, it } from "vitest";
import conf from "../../src-tauri/tauri.conf.json";

// The clips of « Quoi de neuf » are served by the application itself: without `'self'` in
// `media-src` they would play under Vite and be refused on the installed Hold.
describe("the content security policy", () => {
  const { csp, devCsp } = conf.app.security;

  it.each([
    ["csp", csp, "ipc: http://ipc.localhost"],
    ["devCsp", devCsp, "ipc: http://ipc.localhost ws://localhost:1421"],
  ])("%s lets the videos of the app and of hold-view play, and nothing more", (_, policy, connect) => {
    expect(policy["media-src"].split(" ")).toEqual(["'self'", "http://hold-view.localhost", "hold-view:"]);
    expect(policy["connect-src"]).toBe(connect);
  });
});
