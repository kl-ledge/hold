// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { version } from "../../package.json";
import type { SettingsView, ThemeView, UpdateView, WhatsNewNotes } from "../lib/snapshot";

const calls: string[] = [];
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ close: () => (calls.push("close"), Promise.resolve()) }) }));
vi.mock("../lib/ipc", () => ({
  filesFocus: () => (calls.push("filesFocus"), Promise.resolve()),
  intents: {
    checkForUpdate: () => (calls.push("check"), Promise.resolve()),
    installUpdate: () => (calls.push("install"), Promise.resolve()),
    whatsNewClose: () => (calls.push("whatsNewClose"), Promise.resolve()),
    settingsWent: () => Promise.resolve(),
    connectionTestClear: () => Promise.resolve(),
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

const LATEST: WhatsNewNotes = {
  version: "0.13.0",
  features: [
    { id: "bastion", seconds: 20, title: "Un serveur derrière un bastion SSH", text: "« Passer par » choisit un bastion." },
    { id: "comparer", seconds: 13, title: "Comparer avec un serveur", text: "Rien n’est écrit sur le serveur." },
  ],
};

/** Opens À propos with notes, or without. */
function openNews(latest: WhatsNewNotes | null, over: Partial<SettingsView> = {}) {
  const at = (more: Partial<SettingsView> = {}) => <SettingsWindow settings={{ ...settings, ...over, ...more }} theme={theme} latest={latest} />;
  const view = render(at());
  fireEvent.click(screen.getByRole("button", { name: "À propos" }));
  return (more: Partial<SettingsView>) => view.rerender(at(more));
}

/** « Revoir », clicked as a person does: it has the focus. */
function reopen() {
  const button = screen.getByRole("button", { name: "Revoir" });
  button.focus();
  fireEvent.click(button);
}

const newsRow = () => document.querySelector('[data-row="news"]');
const newsPage = () => screen.queryByRole("dialog", { name: /Quoi de neuf/ });

test("« Quoi de neuf » follows « Mises à jour »: « Revoir », the notes' version and their titles", () => {
  openNews(LATEST);
  expect([...document.querySelectorAll("[data-row]")].map((r) => r.getAttribute("data-row"))).toEqual(["version", "update", "news"]);
  expect(newsRow()?.querySelector(".hold-set-label")?.textContent).toBe("Quoi de neuf");
  expect(newsRow()?.querySelector(".hold-set-controls")?.textContent).toBe("RevoirHold 0.13.0");
  expect(newsRow()?.querySelector(".hold-set-hint")?.textContent).toBe("Un serveur derrière un bastion SSH · Comparer avec un serveur");
  expect(screen.getByRole("button", { name: "Revoir" }).className).toBe("hold-set-button");
  expect(newsPage()).toBeNull();
});

test("without notes, no line, and the search finds none", () => {
  openNews(null);
  expect(newsRow()).toBeNull();
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "nouveautés" } });
  expect(newsRow()).toBeNull();
  expect(document.querySelector(".hold-set-none")).not.toBeNull();
});

test("« nouveautés » finds the line, and « Revoir » works while settings.json does not read", () => {
  openNews(LATEST, { file: { state: "broken", reason: "x" } });
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "nouveautés" } });
  expect(newsRow()?.hasAttribute("data-found")).toBe(true);
  expect(newsRow()?.getAttribute("aria-disabled")).toBeNull();
  reopen();
  expect(newsPage()).not.toBeNull();
});

test("« Revoir » opens the page again, without its box, and the window behind is out of reach", () => {
  openNews(LATEST);
  reopen();
  const dialog = newsPage();
  expect(dialog?.textContent).toContain("Quoi de neuf dans Hold 0.13.0");
  expect(dialog?.textContent).not.toContain("Ne plus afficher");
  expect(document.activeElement).toBe(dialog);
  expect(document.querySelector(".hold-set-body")?.hasAttribute("inert")).toBe(true);
  expect(dialog?.closest("[inert]")).toBeNull();
});

test("Échap closes the page, not Paramètres, and gives the keyboard back to « Revoir »", () => {
  openNews(LATEST);
  reopen();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(newsPage()).toBeNull();
  expect(document.querySelector(".hold-set-body")?.hasAttribute("inert")).toBe(false);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Revoir" }));
  expect(calls).toEqual([]);
  // (held down, it stops there; pressed again, it closes Paramètres)
  fireEvent.keyDown(document.activeElement!, { key: "Escape", repeat: true });
  expect(calls).toEqual([]);
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(calls).toEqual(["close"]);
});

test("with the keyboard gone from the page (a click on the title bar), Échap still closes the page only", () => {
  openNews(LATEST);
  reopen();
  (document.activeElement as HTMLElement).blur();
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(newsPage()).toBeNull();
  expect(calls).toEqual([]);
});

test("the window's keys do nothing under the page: Ctrl Tab, Ctrl F", () => {
  openNews(LATEST);
  reopen();
  fireEvent.keyDown(document.activeElement!, { key: "Tab", ctrlKey: true });
  fireEvent.keyDown(document.body, { key: "Tab", ctrlKey: true });
  fireEvent.keyDown(document.body, { key: "f", ctrlKey: true });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("À propos");
  expect(document.activeElement).not.toBe(screen.getByRole("searchbox"));
  expect(newsPage()).not.toBeNull();
});

test("closing the page by its cross or its last button tells Hold nothing", () => {
  openNews(LATEST);
  reopen();
  fireEvent.click(screen.getByRole("button", { name: "Fermer (Échap)" }));
  expect(newsPage()).toBeNull();
  reopen();
  fireEvent.click(screen.getByRole("button", { name: "Passer" }));
  expect(newsPage()).toBeNull();
  expect(calls).toEqual([]);
});

test("the files window asking for Connexions closes the page, which does not come back", () => {
  const rerender = openNews(LATEST);
  reopen();
  rerender({ go: { seq: 3, to: { kind: "new" } } });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Nouvelle connexion");
  expect(newsPage()).toBeNull();
  expect(document.querySelector(".hold-set-body")?.hasAttribute("inert")).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "À propos" }));
  expect(newsPage()).toBeNull();
});
