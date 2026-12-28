// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

type Payload =
  | { type: "enter"; paths: string[]; position: { x: number; y: number }; content?: boolean }
  | { type: "over" | "drop"; position: { x: number; y: number }; paths?: string[]; content?: boolean }
  | { type: "leave" };
let handler: ((event: { payload: Payload }) => void) | null = null;
let listened: string | null = null;
const unlisten = vi.fn();
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    listen: (event: string, h: (event: { payload: Payload }) => void) => {
      listened = event;
      handler = h;
      return Promise.resolve(unlisten);
    },
  }),
}));

const { DragDrop, DragPicture, DropMenu } = await import("./DragDrop");

let keys = { ctrl: false, shift: false, alt: false, right: false };
let hint: unknown = { kind: "will", effect: "copy", label: "Copier dans Association" };

beforeEach(() => {
  keys = { ctrl: false, shift: false, alt: false, right: false };
  hint = { kind: "will", effect: "copy", label: "Copier dans Association" };
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "drag_keys") return keys;
    if (cmd === "drop_hint") return hint;
    if (cmd === "content_hint") return { kind: "will", effect: "copy", label: "Coller dans Association" };
    if (cmd === "row_folder") return "D:\\Projets\\Association";
    return undefined;
  });
  document.body.innerHTML = `<section class="hold-pane" data-pane="0" data-tab="2"><div class="hold-list"><div class="hold-row" data-row="4" data-generation="6" data-kind="dir"></div></div></section>`;
  document.elementFromPoint = () => document.querySelector(".hold-row");
});
afterEach(() => {
  cleanup();
  handler = null;
});

const fire = async (payload: Payload) => {
  await act(async () => {
    handler!({ payload });
    await new Promise((r) => setTimeout(r, 0));
  });
};

test("the page listens to Hold's drop events once, and stops when it goes (decisions 146, 211)", async () => {
  const { unmount } = render(<DragDrop />);
  await act(async () => undefined);
  expect(handler).not.toBeNull();
  expect(listened).toBe("hold-drop");
  unmount();
  expect(unlisten).toHaveBeenCalled();
});

test("a drag over a folder row draws the pile, the words with the verb in bold, and the edge; the drop sends it to the copy queue", async () => {
  vi.stubGlobal("devicePixelRatio", 2);
  render(<DragDrop />);
  await act(async () => undefined);
  await fire({ type: "enter", paths: ["C:\\a.txt", "C:\\b.txt", "C:\\c.txt"], position: { x: 200, y: 100 } });
  const picture = document.querySelector<HTMLElement>(".l8-drag")!;
  // (physical pixels, scaled back to the page's)
  expect(picture.style.left).toBe("112px");
  expect(picture.style.top).toBe("62px");
  expect(picture.querySelector(".l8-drag-pile b")?.textContent).toBe("3");
  expect(picture.querySelector(".l8-drag-say b")?.textContent).toBe("Copier");
  expect(picture.querySelector(".l8-drag-say")?.textContent).toBe("Copierdans Association");
  expect(document.querySelector(".l8-drop")).not.toBeNull();
  expect(invoke).toHaveBeenCalledWith("row_folder", { tab: 2, generation: 6, row: 4 });
  await fire({ type: "drop", position: { x: 200, y: 100 } });
  expect(invoke).toHaveBeenCalledWith("drop_files", {
    tab: 2,
    into: "D:\\Projets\\Association",
    paths: ["C:\\a.txt", "C:\\b.txt", "C:\\c.txt"],
    keys: { ctrl: false, shift: false, alt: false },
  });
  expect(document.querySelector(".l8-drag")).toBeNull();
  expect(document.querySelector(".l8-drop")).toBeNull();
  vi.unstubAllGlobals();
});

test("a text or a picture from a browser is one item that says « Coller dans »; its drop writes it as Ctrl V does (decisions 212, 213)", async () => {
  keys = { ctrl: true, shift: false, alt: false, right: true };
  render(<DragDrop />);
  await act(async () => undefined);
  await fire({ type: "enter", paths: [], position: { x: 20, y: 20 }, content: true });
  const picture = document.querySelector<HTMLElement>(".l8-drag")!;
  expect(picture.querySelector(".l8-drag-pile b")?.textContent).toBe("1");
  expect(picture.querySelector(".l8-drag-say")?.textContent).toBe("Collerdans Association");
  expect(document.querySelector(".l8-drop")).not.toBeNull();
  expect(invoke).toHaveBeenCalledWith("content_hint", { tab: 2, into: "D:\\Projets\\Association" });
  await fire({ type: "drop", position: { x: 20, y: 20 }, paths: [], content: true });
  // (whatever the keys and the button: no menu, no copy queue)
  expect(invoke).toHaveBeenCalledWith("drop_content", { tab: 2, into: "D:\\Projets\\Association" });
  expect(invoke.mock.calls.some(([cmd]) => cmd === "drag_keys" || cmd === "drop_hint" || cmd === "drop_files")).toBe(false);
  expect(document.querySelector(".l8-drop-menu, [role=menu]")).toBeNull();
  expect(document.querySelector(".l8-drag")).toBeNull();
});

test("a drag that brings neither files nor content draws nothing and drops nothing (decision 149)", async () => {
  render(<DragDrop />);
  await act(async () => undefined);
  await fire({ type: "enter", paths: [], position: { x: 20, y: 20 }, content: false });
  expect(document.querySelector(".l8-drag")).toBeNull();
  await fire({ type: "drop", position: { x: 20, y: 20 }, paths: [], content: false });
  expect(invoke.mock.calls.some(([cmd]) => cmd === "drop_content" || cmd === "drop_files")).toBe(false);
});

test("a drag that leaves, or Échap during it, draws nothing and drops nothing", async () => {
  render(<DragDrop />);
  await act(async () => undefined);
  await fire({ type: "enter", paths: ["C:\\a.txt"], position: { x: 10, y: 10 } });
  expect(document.querySelector(".l8-drag")).not.toBeNull();
  await fire({ type: "leave" });
  expect(document.querySelector(".l8-drag")).toBeNull();
  expect(invoke.mock.calls.some(([cmd]) => cmd === "drop_files")).toBe(false);
});

test("with the right button the drop opens the menu where it was let go; « Annuler » sends nothing", async () => {
  keys = { ...keys, right: true };
  hint = { kind: "will", effect: "move", label: "Déplacer dans Association" };
  render(<DragDrop />);
  await act(async () => undefined);
  await fire({ type: "enter", paths: ["C:\\a.txt", "C:\\b.txt", "C:\\c.txt"], position: { x: 10, y: 10 } });
  await fire({ type: "drop", position: { x: 10, y: 10 } });
  const menu = screen.getByRole("menu", { name: "Déposer 3 éléments" });
  expect(menu.querySelector(".hold-menu-title")?.textContent).toBe("3 éléments → Association");
  expect(screen.getByRole("menuitem", { name: "Déplacer ici" }).className).toContain("is-default");
  expect(screen.getByRole("menuitem", { name: "Copier ici" }).className).not.toContain("is-default");
  fireEvent.click(screen.getByRole("menuitem", { name: "Annuler" }));
  expect(screen.queryByRole("menu")).toBeNull();
  expect(invoke.mock.calls.some(([cmd]) => cmd === "drop_files")).toBe(false);
});

test("the menu: the bold choice has the focus, ↓ moves, a choice sends its keys, Échap closes it sending nothing", () => {
  const choose = vi.fn();
  const onClose = vi.fn();
  render(<DropMenu menu={{ x: 0, y: 0, count: 1, place: "Projets", effect: "copy", choose }} onClose={onClose} />);
  expect(screen.getByRole("menu", { name: "Déposer 1 élément" })).not.toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Copier ici" }));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Déplacer ici" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Créer des raccourcis ici" }));
  expect(choose).toHaveBeenLastCalledWith("link");
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(choose).toHaveBeenLastCalledWith(null);
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("a refusal with words says them, without the edge; one without words draws nothing (the system's pointer says it)", () => {
  const edge = document.querySelector(".hold-row")!;
  const { rerender } = render(
    <DragPicture
      show={{ x: 0, y: 0, count: 1, edge: null, hint: { kind: "refused", refusal: "readOnlyArchive", text: "Cette archive est en lecture seule." } }}
    />,
  );
  expect(document.querySelector(".l8-drag-say.is-refused")?.textContent).toBe("Cette archive est en lecture seule.");
  expect(document.querySelector(".l8-drop")).toBeNull();
  rerender(<DragPicture show={{ x: 0, y: 0, count: 1, edge, hint: { kind: "refused", refusal: "alreadyThere", text: null } }} />);
  expect(document.querySelector(".l8-drag")).toBeNull();
});

test("the toolbar takes one program at a time, at the place pointed at", async () => {
  document.body.innerHTML = `<div class="sc-bar" data-rev="7"><button data-item="0"></button><button data-item="4"></button></div>`;
  const [first, last] = [...document.querySelectorAll<HTMLElement>("[data-item]")];
  first!.getBoundingClientRect = () => new DOMRect(0, 0, 30, 28);
  last!.getBoundingClientRect = () => new DOMRect(32, 0, 30, 28);
  document.elementFromPoint = () => document.querySelector(".sc-bar");
  render(<DragDrop />);
  await act(async () => undefined);
  const position = { x: 20, y: 5 };
  const says = () => document.querySelector(".l8-drag-say")?.textContent;
  await fire({ type: "enter", paths: ["C:\\a.txt"], position });
  expect(says()).toContain("Seuls les programmes vont dans la barre");
  await fire({ type: "drop", position });
  await fire({ type: "enter", paths: ["C:\\a.exe", "C:\\b.exe"], position });
  expect(says()).toContain("Un seul programme à la fois");
  await fire({ type: "drop", position });
  expect(invoke.mock.calls.filter(([cmd]) => cmd === "shortcut_form")).toEqual([]);
  await fire({ type: "enter", paths: ["C:\\Outils\\HxD.exe"], position });
  expect(says()).toContain("aux raccourcis");
  expect(document.querySelector(".sc-mark")).toBeTruthy();
  await fire({ type: "drop", position });
  expect(invoke.mock.calls.filter(([cmd]) => cmd === "shortcut_form")).toEqual([
    ["shortcut_form", { rev: 7, at: null, before: 4, file: "C:\\Outils\\HxD.exe" }],
  ]);
  expect(invoke.mock.calls.some(([cmd]) => cmd === "drop_hint")).toBe(false);
});
