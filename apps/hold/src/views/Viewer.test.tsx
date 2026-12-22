// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ViewerView } from "../lib/snapshot";
import type { ViewerHandle } from "./Viewer";
import { previewOf } from "./previewFixtures";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const { Viewer } = await import("./Viewer");

const view = (more: Partial<ViewerView> = {}): ViewerView => ({
  preview: previewOf(3, { kind: "info", line: null }, { name: "rapport.bin" }),
  position: "9 / 32",
  canPrevious: true,
  canNext: false,
  openLabel: "Ouvrir",
  ...more,
});
/** A window narrower than 900 px, or not. */
const narrow = (is: boolean) =>
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query === "(width < 900px)" && is,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(null);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test("the header: name, folder, place, Précédent, Suivant, Ouvrir, Fermer; the details at the right", () => {
  render(<Viewer viewer={view()} />);
  const dialog = screen.getByRole("dialog", { name: "Aperçu de rapport.bin" });
  expect(dialog.getAttribute("aria-modal")).toBe("true");
  const head = dialog.querySelector(".hold-viewer-head")!;
  expect(head.textContent).toBe("rapport.binD:\\Projets\\berth9 / 32Ouvrir");
  expect(screen.getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual([
    "Fichier précédent",
    "Fichier suivant",
    "Ouvrir",
    "Fermer l'aperçu",
  ]);
  const details = screen.getByRole("complementary", { name: "Informations" });
  expect(details.querySelector("dl")!.textContent).toBe("TypeFichier TOMLTaille24,0 KoModifié20/12/2025 15:33");
});

test("its buttons and the veil", () => {
  render(<Viewer viewer={view()} />);
  fireEvent.click(screen.getByRole("button", { name: "Fichier précédent" }));
  expect(invoke.mock.calls).toEqual([["viewer_step", { delta: -1 }]]);
  invoke.mockClear();
  const next = screen.getByRole("button", { name: "Fichier suivant" });
  expect(next.getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(next);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Ouvrir" }));
  fireEvent.click(screen.getByRole("button", { name: "Fermer l'aperçu" }));
  expect(invoke.mock.calls.map(([c]) => c)).toEqual(["viewer_open", "viewer_close"]);
  invoke.mockClear();
  const veil = document.querySelector(".hold-viewer-veil")!;
  const card = screen.getByRole("dialog");
  /** A press on one element and a release on another: the click goes to what holds both. */
  const press = (from: Element, to: Element) => {
    fireEvent.mouseDown(from);
    fireEvent.mouseUp(to);
    fireEvent.click(from === to ? from : veil);
  };
  press(card, card);
  press(card, veil);
  press(veil, card);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.mouseDown(veil);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.mouseUp(veil);
  fireEvent.click(veil);
  expect(invoke.mock.calls.map(([c]) => c)).toEqual(["viewer_close"]);
});

test("the second press of a double click that closes reaches no pane; another one does", () => {
  vi.useFakeTimers();
  const pane = document.createElement("div");
  const reached = vi.fn();
  for (const type of ["mousedown", "click", "dblclick"]) pane.addEventListener(type, (e) => reached(e.type));
  document.body.append(pane);
  try {
    const { unmount } = render(<Viewer viewer={view()} />);
    const veil = document.querySelector(".hold-viewer-veil")!;
    const at = { clientX: 10, clientY: 10, detail: 1 };
    fireEvent.mouseDown(veil, at);
    fireEvent.mouseUp(veil, at);
    fireEvent.click(veil, at);
    unmount();
    vi.advanceTimersByTime(150);
    for (const fire of [fireEvent.mouseDown, fireEvent.click, fireEvent.dblClick]) fire(pane, { ...at, clientX: 11 });
    expect(reached).not.toHaveBeenCalled();
    fireEvent.mouseDown(pane, { ...at, clientX: 200 });
    expect(reached).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(500);
    fireEvent.mouseDown(pane, at);
    expect(reached).toHaveBeenCalledTimes(2);
  } finally {
    pane.remove();
    vi.useRealTimers();
  }
});

test("an alert (F4, Ouvrir) is read under the header", () => {
  const alert = { before: "Impossible d'ouvrir ", subject: "D:\\x\\a.bin", after: " : accès refusé." };
  const { rerender } = render(<Viewer viewer={view()} alert={alert} />);
  const line = screen.getByRole("alert");
  expect(line.textContent).toBe("Impossible d'ouvrir D:\\x\\a.bin : accès refusé.");
  expect(line.previousElementSibling!.className).toBe("hold-viewer-head");
  rerender(<Viewer viewer={view()} alert={null} />);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("on a folder: no place, no neighbour", () => {
  render(<Viewer viewer={view({ position: null, canPrevious: false })} />);
  expect(document.querySelector(".hold-viewer-head")!.textContent).toBe("rapport.binD:\\Projets\\berthOuvrir");
});

test("under 900 px the column goes, and the details have the facts", () => {
  narrow(true);
  render(<Viewer viewer={view()} />);
  expect(screen.queryByRole("complementary")).toBeNull();
  expect(document.querySelector(".hold-details dl")!.textContent).toContain("24,0 Ko");
  cleanup();
  narrow(false);
  render(<Viewer viewer={view()} />);
  expect(screen.getByRole("complementary")).toBeTruthy();
  expect(document.querySelector(".hold-details dl")).toBeNull();
});

test("it takes the focus, keeps Tab among its buttons, and gives the focus back", () => {
  const before = document.createElement("button");
  document.body.append(before);
  before.focus();
  const ref = createRef<ViewerHandle>();
  const { unmount } = render(<Viewer ref={ref} viewer={view()} />);
  const buttons = screen.getAllByRole("button").filter((b) => b !== before);
  expect(document.activeElement).toBe(screen.getByRole("dialog"));
  act(() => ref.current!.tab(false));
  expect(document.activeElement).toBe(buttons[0]);
  act(() => ref.current!.tab(true));
  expect(document.activeElement).toBe(buttons.at(-1));
  act(() => ref.current!.tab(false));
  expect(document.activeElement).toBe(buttons[0]);
  unmount();
  expect(document.activeElement).toBe(before);
  before.remove();
});

test("a window over it (Quitter ?) has the focus; the viewer takes it back after", () => {
  const { rerender } = render(<Viewer viewer={view()} />);
  rerender(<Viewer covered viewer={view()} />);
  act(() => (document.activeElement as HTMLElement).blur());
  rerender(<Viewer covered viewer={view({ position: "10 / 32" })} />);
  expect(document.activeElement).toBe(document.body);
  rerender(<Viewer viewer={view()} />);
  expect(document.activeElement).toBe(screen.getByRole("dialog"));
});
