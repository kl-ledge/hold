// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { QuestionView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { ReplaceConfirmDialog, KEEP_BOTH_SAFE } = await import("./ReplaceConfirmDialog");

type ReplaceConfirm = Extract<QuestionView, { kind: "replaceConfirm" }>;
// maquette remplacer-sans-condition, ftp-2-remplacer-un
const one: ReplaceConfirm = {
  kind: "replaceConfirm",
  op: 3,
  title: "Remplacer sur ovh-perso",
  text: "Sur ovh-perso, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé.",
  files: ["index.php · 18,6 Ko · du 22/12/2026 à 18:40"],
  more: null,
  replace: "Remplacer",
  keepBoth: true,
  ask: null,
};
// ftp-3-remplacer-plusieurs
const three: ReplaceConfirm = {
  ...one,
  op: 4,
  title: "Remplacer 3 fichiers sur ovh-perso",
  files: ["index.php", "robots.txt", "sitemap.xml"],
  replace: "Remplacer les 3",
};
// ftp-4-renvoi-f4
const sendBack: ReplaceConfirm = {
  ...one,
  op: 5,
  keepBoth: false,
  ask: "Ne plus demander pour index.php jusqu'à la fin de cette édition",
};

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const names = () => screen.getAllByRole("button").map((b) => b.textContent);

test("one file: the triangle, the title, the sentence, the file in the box, the line of « Garder les deux »; « Annuler » has the keyboard", () => {
  render(<ReplaceConfirmDialog question={one} />);
  const dialog = screen.getByRole("alertdialog", { name: "Remplacer sur ovh-perso" });
  expect(dialog.className).toBe("hold-modal is-replace");
  expect(dialog.querySelector(".hold-modal-title .hold-modal-warn")).toBeTruthy();
  expect(screen.getByText(one.text)).toBeTruthy();
  const files = screen.getByRole("list", { name: "Fichiers remplacés" });
  expect(files.className).toBe("hold-modal-keys");
  expect([...files.children].map((f) => f.textContent)).toEqual(["index.php · 18,6 Ko · du 22/12/2026 à 18:40"]);
  expect(screen.getByText(KEEP_BOTH_SAFE)).toBeTruthy();
  expect(KEEP_BOTH_SAFE).toBe("« Garder les deux » est sans risque : le nouveau prend un autre nom.");
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(names()).toEqual(["Remplacer", "Garder les deux", "Annuler"]);
  const cancel = screen.getByRole("button", { name: "Annuler" });
  expect(document.activeElement).toBe(cancel);
  expect(cancel.className).toBe("hold-modal-button is-primary");
  expect(screen.getByRole("button", { name: "Remplacer" }).className).toBe("hold-modal-button is-quiet is-left");
});

test("several files: « Remplacer 3 fichiers sur ovh-perso », the names, « et 7 autres », « Remplacer les 3 »", () => {
  render(<ReplaceConfirmDialog question={{ ...three, more: "et 7 autres" }} />);
  expect(screen.getByRole("alertdialog", { name: "Remplacer 3 fichiers sur ovh-perso" })).toBeTruthy();
  const files = [...screen.getByRole("list", { name: "Fichiers remplacés" }).children];
  expect(files.map((f) => f.textContent)).toEqual(["index.php", "robots.txt", "sitemap.xml", "et 7 autres"]);
  expect(files.at(-1)!.className).toBe("hold-modal-file is-more");
  expect(names()).toEqual(["Remplacer les 3", "Garder les deux", "Annuler"]);
});

test("the three answers: « Annuler » and Échap send null, « Garder les deux » keepBoth, « Remplacer » replace; once each window", () => {
  const first = render(<ReplaceConfirmDialog question={one} />);
  fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });
  expect(invoke).toHaveBeenCalledWith("answer_replace_confirm", { op: 3, choice: null, dontAsk: false });
  // (answered once)
  fireEvent.click(screen.getByRole("button", { name: "Garder les deux" }));
  expect(invoke).toHaveBeenCalledTimes(1);
  first.unmount();

  invoke.mockClear();
  const second = render(<ReplaceConfirmDialog question={three} />);
  fireEvent.click(screen.getByRole("button", { name: "Garder les deux" }));
  expect(invoke).toHaveBeenCalledWith("answer_replace_confirm", { op: 4, choice: "keepBoth", dontAsk: false });
  second.unmount();

  invoke.mockClear();
  render(<ReplaceConfirmDialog question={one} />);
  const replace = screen.getByRole("button", { name: "Remplacer" });
  // (a click in the first 500 ms replaces nothing; from the keyboard it does)
  fireEvent.click(replace, { detail: 1 });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(replace, { detail: 0 });
  expect(invoke).toHaveBeenCalledWith("answer_replace_confirm", { op: 3, choice: "replace", dontAsk: false });
});

test("Entrée held down since the copy's window answers nothing; « Annuler » clicked does", () => {
  render(<ReplaceConfirmDialog question={one} />);
  fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Enter", repeat: true });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenCalledWith("answer_replace_confirm", { op: 3, choice: null, dontAsk: false });
});

test("a send back F4: the box, unticked, no « Garder les deux »; ticked, « Remplacer » carries it, « Annuler » never", () => {
  const first = render(<ReplaceConfirmDialog question={sendBack} />);
  expect(screen.queryByText(KEEP_BOTH_SAFE)).toBeNull();
  expect(names()).toEqual(["Remplacer", "Annuler"]);
  const box = screen.getByRole("checkbox", { name: sendBack.ask! }) as HTMLInputElement;
  expect(box.checked).toBe(false);
  fireEvent.click(box);
  expect(box.checked).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenCalledWith("answer_replace_confirm", { op: 5, choice: null, dontAsk: false });
  first.unmount();

  invoke.mockClear();
  render(<ReplaceConfirmDialog question={sendBack} />);
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(screen.getByRole("button", { name: "Remplacer" }), { detail: 0 });
  expect(invoke).toHaveBeenCalledWith("answer_replace_confirm", { op: 5, choice: "replace", dontAsk: true });
});

test("two files of one name (index.php here and in blog/) are two lines", () => {
  render(<ReplaceConfirmDialog question={{ ...three, files: ["index.php", "index.php", "robots.txt"] }} />);
  const files = [...screen.getByRole("list", { name: "Fichiers remplacés" }).children];
  expect(files.map((f) => f.textContent)).toEqual(["index.php", "index.php", "robots.txt"]);
});
