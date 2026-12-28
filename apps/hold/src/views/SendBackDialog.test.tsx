// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { QuestionView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { SendBackDialog, cutMiddle } = await import("./SendBackDialog");

type SendBack = Extract<QuestionView, { kind: "sendBack" }>;
const changed: SendBack = {
  kind: "sendBack",
  op: 7,
  why: "changed",
  title: "Renvoyer nginx.conf → vps-prod",
  text: "nginx.conf a changé sur vps-prod depuis que vous l'avez ouvert.",
  note: null,
  replace: "Remplacer quand même",
  freeName: "nginx (2).conf",
};
const cannotKnow: SendBack = {
  ...changed,
  op: 8,
  why: "cannotKnow",
  text: "Hold ne peut pas savoir si nginx.conf a changé sur vps-prod.",
  note: "Le fichier fait plus de 16 Mo et vps-prod n'en donne pas d'empreinte : Hold le demande à chaque renvoi.",
  replace: "Remplacer",
};

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("it changed: the sentence, the name « Garder les deux » sends under, « Annuler » with the keyboard; Entrée sends nothing", () => {
  render(<SendBackDialog question={changed} />);
  expect(screen.getByRole("dialog", { name: "Renvoyer nginx.conf → vps-prod" })).toBeTruthy();
  expect(screen.getByText("nginx.conf a changé sur vps-prod depuis que vous l'avez ouvert.")).toBeTruthy();
  const line = screen.getByText("nginx (2).conf");
  expect(line.className).toBe("hold-modal-address");
  expect(line.parentElement?.textContent).toBe("Garder les deux envoie votre version sous le nom nginx (2).conf.");
  const cancel = screen.getByRole("button", { name: "Annuler" });
  expect(document.activeElement).toBe(cancel);
  expect(cancel.className).toBe("hold-modal-button is-primary");
  expect(screen.getByRole("button", { name: "Remplacer quand même" }).className).toBe("hold-modal-button is-quiet is-left");
  fireEvent.keyDown(cancel, { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("answer_send_back", { op: 7, choice: null });
  // (answered once)
  fireEvent.click(screen.getByRole("button", { name: "Garder les deux" }));
  expect(invoke).toHaveBeenCalledTimes(1);
});

test("Hold cannot know: the note, « Remplacer »; Échap cancels; a key held down answers nothing", () => {
  render(<SendBackDialog question={cannotKnow} />);
  expect(screen.getByText(cannotKnow.note!)).toBeTruthy();
  const dialog = screen.getByRole("dialog");
  fireEvent.keyDown(dialog, { key: "Enter", repeat: true });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.keyDown(dialog, { key: "Escape" });
  expect(invoke).toHaveBeenCalledWith("answer_send_back", { op: 8, choice: null });
});

test("« Garder les deux » sends under the free name; « Remplacer » from the keyboard replaces, a click too early does not", () => {
  const { unmount } = render(<SendBackDialog question={changed} />);
  fireEvent.click(screen.getByRole("button", { name: "Garder les deux" }));
  expect(invoke).toHaveBeenCalledWith("answer_send_back", { op: 7, choice: "keepBoth" });
  unmount();
  invoke.mockClear();
  render(<SendBackDialog question={cannotKnow} />);
  const replace = screen.getByRole("button", { name: "Remplacer" });
  fireEvent.click(replace, { detail: 1 });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(replace, { detail: 0 });
  expect(invoke).toHaveBeenCalledWith("answer_send_back", { op: 8, choice: "replace" });
});

test("a long name is cut in its middle, whole in the tip", () => {
  const name = "configuration-du-serveur-de-production-principal.conf";
  render(
    <SendBackDialog
      question={{ ...changed, title: `Renvoyer ${name} → vps-prod`, freeName: "configuration-du-serveur-de-production-principal (2).conf" }}
    />,
  );
  const title = screen.getByTitle(`Renvoyer ${name} → vps-prod`);
  expect(title.textContent).toBe(`Renvoyer ${cutMiddle(name)} → vps-prod`);
  expect(title.textContent).toContain("…");
  expect(cutMiddle(name)).toHaveLength(32);
  expect(cutMiddle(name).endsWith("ipal.conf")).toBe(true);
  expect(cutMiddle("nginx.conf")).toBe("nginx.conf");
});
