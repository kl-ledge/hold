// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { TagNames, useTagOrphans, orphansText } = await import("./tags");

const NAMES = ["Rouge", "À relire", "Jaune", "Vert", "Bleu", "Violet"];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((cmd: string) =>
    Promise.resolve(cmd === "tag_names" ? NAMES : cmd === "tag_orphans" ? 3 : cmd === "tag_forget_orphans" ? 3 : undefined),
  );
});
afterEach(cleanup);

test("the six colours with their names; a name is kept on Entrée, an empty one gives the colour's own back, Échap undoes", async () => {
  render(<TagNames />);
  await act(async () => {});
  const fields = screen.getAllByRole<HTMLInputElement>("textbox");
  expect(fields.map((f) => f.value)).toEqual(NAMES);
  expect(fields[0]!.getAttribute("aria-label")).toBe("Nom de l’étiquette rouge");
  fireEvent.change(fields[0]!, { target: { value: "  Urgent " } });
  fireEvent.keyDown(fields[0]!, { key: "Enter" });
  fireEvent.blur(fields[0]!);
  expect(invoke).toHaveBeenCalledWith("tag_rename", { color: "red", name: "Urgent" });
  invoke.mockClear();
  const orange = screen.getAllByRole<HTMLInputElement>("textbox")[1]!;
  fireEvent.change(orange, { target: { value: "" } });
  fireEvent.blur(orange);
  expect(invoke).toHaveBeenCalledWith("tag_rename", { color: "orange", name: "" });
  invoke.mockClear();
  const yellow = screen.getAllByRole<HTMLInputElement>("textbox")[2]!;
  fireEvent.change(yellow, { target: { value: "Autre" } });
  fireEvent.keyDown(yellow, { key: "Escape" });
  fireEvent.blur(yellow);
  expect(yellow.value).toBe("Jaune");
  expect(invoke).not.toHaveBeenCalledWith("tag_rename", expect.anything());
});

test("the tags on files not found are counted once Affichage shows, and « Les retirer » clears them", async () => {
  const { result, rerender } = renderHook(({ shown }) => useTagOrphans(shown), { initialProps: { shown: false } });
  await act(async () => {});
  expect(result.current.orphans).toBe(0);
  expect(invoke).not.toHaveBeenCalledWith("tag_orphans");
  rerender({ shown: true });
  await act(async () => {});
  expect(result.current.orphans).toBe(3);
  await act(async () => result.current.forget());
  expect(invoke).toHaveBeenCalledWith("tag_forget_orphans");
  expect(result.current.orphans).toBe(0);
  expect(orphansText(3)).toBe("3 étiquettes sur des fichiers introuvables");
  expect(orphansText(1200)).toBe("1\u202f200 étiquettes sur des fichiers introuvables");
});
