// @vitest-environment jsdom
import { act, cleanup, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, expect, test, vi } from "vitest";
import type { PreviewPaneHandle } from "./PreviewPane";
import { previewOf } from "./previewFixtures";

const invoke = vi.fn(async () => "du texte");
vi.mock("@tauri-apps/api/core", () => ({ invoke: () => invoke() }));
const { PreviewPane } = await import("./PreviewPane");

afterEach(cleanup);

test("the header: the file's name and « Aperçu rapide »; the facts under the content", () => {
  render(<PreviewPane preview={previewOf(1, { kind: "info", line: null })} />);
  const pane = screen.getByRole("region", { name: "Aperçu rapide" });
  expect(pane.querySelector(".hold-preview-head")!.textContent).toBe("Cargo.tomlAperçu rapide");
  expect([...pane.querySelectorAll("dt, dd")].map((e) => e.textContent)).toEqual([
    "Type",
    "Fichier TOML",
    "Taille",
    "24,0 Ko",
    "Modifié",
    "20/12/2025 15:33",
  ]);
});

test("on `..`: « Dossier parent », no facts", () => {
  render(<PreviewPane preview={previewOf(1, { kind: "info", line: "Dossier parent" }, { name: "..", facts: [], icon: "t:.folder:72" })} />);
  const pane = screen.getByRole("region", { name: "Aperçu rapide" });
  expect(pane.textContent).toBe("..Aperçu rapideDossier parent");
  expect(pane.querySelector("dl")).toBeNull();
});

test("it takes the keyboard and gives it back, the selection with it", () => {
  const ref = createRef<PreviewPaneHandle>();
  render(<PreviewPane ref={ref} preview={previewOf(1, { kind: "info", line: null })} />);
  expect(ref.current!.hasKeyboard()).toBe(false);
  act(() => ref.current!.focus());
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "Aperçu rapide" }));
  expect(ref.current!.hasKeyboard()).toBe(true);
  document.getSelection()!.selectAllChildren(document.body);
  act(() => ref.current!.leave());
  expect(document.activeElement).toBe(document.body);
  expect(document.getSelection()!.rangeCount).toBe(0);
});

test("under the viewer it asks for nothing", async () => {
  const { rerender } = render(<PreviewPane preview={previewOf(1, { kind: "info", line: null })} />);
  rerender(<PreviewPane paused preview={previewOf(2, { kind: "text", note: null })} />);
  await act(async () => {});
  expect(invoke).not.toHaveBeenCalled();
  rerender(<PreviewPane preview={previewOf(3, { kind: "text", note: null })} />);
  await act(async () => {});
  expect(invoke).toHaveBeenCalledTimes(1);
});
