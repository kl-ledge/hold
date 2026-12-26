// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { version } from "../../package.json";
import type { SettingsView, ThemeView, UpdateView } from "../lib/snapshot";

const calls: string[] = [];
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));
vi.mock("../lib/ipc", () => ({
  filesFocus: () => (calls.push("filesFocus"), Promise.resolve()),
  intents: {
    checkForUpdate: () => (calls.push("check"), Promise.resolve()),
    installUpdate: () => (calls.push("install"), Promise.resolve()),
  },
}));

const { SettingsWindow } = await import("./SettingsWindow");

const settings = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
const theme = fixture.theme as unknown as ThemeView;

const page = (update: UpdateView, over: Partial<SettingsView> = {}) => (
  <SettingsWindow settings={{ ...settings, ...over }} theme={theme} update={update} />
);

/** Opens À propos with the update in a state. */
function open(update: UpdateView, over: Partial<SettingsView> = {}) {
  const view = render(page(update, over));
  fireEvent.click(screen.getByRole("button", { name: "À propos" }));
  return view;
}

beforeEach(() => {
  calls.length = 0;
});
afterEach(cleanup);

test("À propos: the version; no setting, so no « Rétablir » and an empty bottom line", () => {
  open({ state: "idle" });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("À propos");
  expect(document.querySelector('[data-row="version"]')?.textContent).toBe(`Version installéeHold ${version}`);
  expect(screen.queryByRole("button", { name: "Rétablir cette rubrique" })).toBeNull();
  expect(document.querySelector(".hold-set-foot-text")?.textContent).toBe("");
});

test.each<[UpdateView, string, string, string | null]>([
  [{ state: "idle" }, "Rechercher", "", "check"],
  [{ state: "checking" }, "Rechercher", "Recherche en cours…", null],
  [{ state: "upToDate" }, "Rechercher", "Hold est à jour.", "check"],
  [{ state: "downloading", version: "9.9.9" }, "Rechercher", "Téléchargement de Hold 9.9.9…", null],
  [{ state: "ready", version: "9.9.9" }, "Installer 9.9.9", "Hold 9.9.9 est prêt.", "install"],
  [{ state: "installing", version: "9.9.9" }, "Installer 9.9.9", "Installation de Hold 9.9.9…", null],
  [{ state: "failed" }, "Réessayer", "La mise à jour n’a pas abouti.", "check"],
])("the update %o: « %s », « %s »", async (update, button, say, call) => {
  open(update);
  const target = screen.getByRole("button", { name: button });
  expect(document.querySelector(".hold-set-update")?.textContent).toBe(say);
  expect(target.getAttribute("aria-disabled")).toBe(call === null ? "true" : null);
  await act(async () => fireEvent.click(target));
  // (the files window comes to the front after an install: the copies' question is asked there)
  expect(calls).toEqual(call === null ? [] : call === "install" ? ["install", "filesFocus"] : [call]);
});

test("the button keeps the focus from « Rechercher » to « Installer »", () => {
  const { rerender } = open({ state: "idle" });
  const button = screen.getByRole("button", { name: "Rechercher" });
  button.focus();
  for (const update of [{ state: "checking" }, { state: "downloading", version: "9.9.9" }, { state: "ready", version: "9.9.9" }] as const) {
    rerender(page(update));
    expect(document.activeElement).toBe(button);
  }
  expect(button.textContent).toBe("Installer 9.9.9");
});

test("« mise à jour » finds the line, and it works while settings.json does not read", () => {
  open({ state: "upToDate" }, { file: { state: "broken", reason: "x" } });
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "mise à jour" } });
  const row = document.querySelector('[data-row="update"]');
  expect(row?.hasAttribute("data-found")).toBe(true);
  expect(row?.getAttribute("aria-disabled")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(calls).toEqual(["check"]);
});
