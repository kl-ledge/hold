// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { MaskDialog } = await import("./MaskDialog");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("« Marquer »: its text, and *.* in the field, all selected", () => {
  render(<MaskDialog tab={4} mark onClose={() => {}} />);
  const dialog = screen.getByRole("dialog", { name: "Marquer" });
  expect(dialog.getAttribute("aria-modal")).toBe("true");
  expect(dialog.textContent).toContain("Fichiers dont le nom correspond à :");
  const field = screen.getByRole("textbox") as HTMLInputElement;
  expect(field.value).toBe("*.*");
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, 3]);
  expect(screen.getByRole("button", { name: "Annuler" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Marquer" })).toBeTruthy();
});

test("Entrée marks with the masks typed and closes", () => {
  const onClose = vi.fn();
  render(<MaskDialog tab={4} mark onClose={onClose} />);
  const field = screen.getByRole("textbox");
  fireEvent.change(field, { target: { value: "*.rs;*.toml" } });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("mark_mask", { tab: 4, mask: "*.rs;*.toml", mark: true });
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("« Démarquer » unmarks, with its own title and button", () => {
  const onClose = vi.fn();
  render(<MaskDialog tab={4} mark={false} onClose={onClose} />);
  expect(screen.getByRole("dialog", { name: "Démarquer" })).toBeTruthy();
  screen.getByRole("button", { name: "Démarquer" }).click();
  expect(invoke).toHaveBeenCalledWith("mark_mask", { tab: 4, mask: "*.*", mark: false });
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("Échap and « Annuler » close without marking", () => {
  const onClose = vi.fn();
  render(<MaskDialog tab={4} mark onClose={onClose} />);
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
  screen.getByRole("button", { name: "Annuler" }).click();
  expect(onClose).toHaveBeenCalledTimes(2);
  expect(invoke).not.toHaveBeenCalled();
});
