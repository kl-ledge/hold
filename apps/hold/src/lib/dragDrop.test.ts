// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import type { DropHint } from "./ipc";

const { carryOut, dropController, findTarget, placeOf, splitLabel } = await import("./dragDrop");
type Deps = Parameters<typeof dropController>[0];
type Keys = { ctrl: boolean; shift: boolean; alt: boolean; right: boolean };

afterEach(() => {
  invoke.mockReset();
  document.body.replaceChildren();
});

const none: Keys = { ctrl: false, shift: false, alt: false, right: false };
const will = (label = "Copier dans Projets", effect: "copy" | "move" | "link" = "copy") => ({ kind: "will" as const, effect, label });
const edge = document.createElement("div");
const flush = () => new Promise((r) => setTimeout(r, 0));

/** A controller whose every point is tab 1's folder `D:\Projets`, its keys and words given by the test. */
function rig(over: Partial<Deps> = {}) {
  let keys = none;
  const shows: unknown[] = [];
  const base = {
    find: vi.fn(async (): Promise<{ tab: number; into: string | null; edge: Element } | null> => ({ tab: 1, into: "D:\\Projets", edge })),
    keys: vi.fn(async () => keys),
    hint: vi.fn(async (): Promise<DropHint> => will()),
    drop: vi.fn(async () => undefined),
    show: vi.fn((s: unknown) => shows.push(s)),
    menu: vi.fn(),
  };
  // (an override is a `vi.fn` too)
  const deps = { ...base, ...over } as typeof base;
  return { control: dropController(deps), deps, shows, hold: (k: Partial<Keys>) => (keys = { ...none, ...k }) };
}

test("the picture's verb is in bold, the rest after it; the place is what follows « dans »", () => {
  expect(splitLabel("Copier dans Projets")).toEqual(["Copier", "dans Projets"]);
  expect(splitLabel("Créer des raccourcis dans Mes dans X")).toEqual(["Créer des raccourcis", "dans Mes dans X"]);
  expect(splitLabel("Ailleurs")).toEqual(["Ailleurs", ""]);
  expect(placeOf("Déplacer dans Association")).toBe("Association");
});

test("a drag that comes in asks for the keys and the words, then draws them with the edge", async () => {
  const { control, deps } = rig();
  control.enter(["C:\\a.txt", "C:\\b.txt"], 10, 20);
  await flush();
  expect(deps.hint).toHaveBeenCalledWith(1, "D:\\Projets", ["C:\\a.txt", "C:\\b.txt"], { ctrl: false, shift: false, alt: false });
  expect(deps.show).toHaveBeenLastCalledWith({ x: 10, y: 20, count: 2, hint: will(), edge });
});

test("the same place with the same keys asks nothing more; other keys ask again", async () => {
  const { control, deps, hold } = rig();
  control.enter(["C:\\a.txt"], 0, 0);
  await flush();
  control.over(1, 1);
  await flush();
  expect(deps.hint).toHaveBeenCalledTimes(1);
  hold({ ctrl: true });
  control.over(2, 2);
  await flush();
  expect(deps.hint).toHaveBeenCalledTimes(2);
  expect(deps.hint).toHaveBeenLastCalledWith(1, "D:\\Projets", ["C:\\a.txt"], { ctrl: true, shift: false, alt: false });
});

test("one question at a time: the places reached meanwhile give way to the last one", async () => {
  let answer: (() => void) | null = null;
  const find = vi.fn(async (x: number) => {
    if (x === 0) await new Promise<void>((r) => (answer = r));
    return { tab: 1, into: `D:\\${x}`, edge };
  });
  const { control, deps } = rig({ find });
  control.enter(["C:\\a.txt"], 0, 0);
  control.over(1, 0);
  control.over(2, 0);
  control.over(3, 0);
  await flush();
  expect(find).toHaveBeenCalledTimes(1);
  answer!();
  await flush();
  await flush();
  expect(find.mock.calls.map(([x]) => x)).toEqual([0, 3]);
  expect(deps.hint).toHaveBeenLastCalledWith(1, "D:\\3", ["C:\\a.txt"], expect.anything());
});

test("a refused drop draws no edge, and letting it go does nothing", async () => {
  const refused = { kind: "refused" as const, refusal: "intoItself" as const, text: "Un dossier ne va pas dans lui-même" };
  const { control, deps } = rig({ hint: vi.fn(async () => refused) });
  control.enter(["D:\\Projets"], 5, 5);
  await flush();
  expect(deps.show).toHaveBeenLastCalledWith({ x: 5, y: 5, count: 1, hint: refused, edge: null });
  await control.drop(5, 5);
  expect(deps.drop).not.toHaveBeenCalled();
  expect(deps.show).toHaveBeenLastCalledWith(null);
});

test("off every target: the pile alone, and a drop there does nothing", async () => {
  const { control, deps } = rig({ find: vi.fn(async () => null) });
  control.enter(["C:\\a.txt"], 5, 5);
  await flush();
  expect(deps.hint).not.toHaveBeenCalled();
  expect(deps.show).toHaveBeenLastCalledWith({ x: 5, y: 5, count: 1, hint: null, edge: null });
  await control.drop(5, 5);
  expect(deps.drop).not.toHaveBeenCalled();
});

test("a drag without paths (text from a browser) asks nothing, draws nothing and drops nothing (decisions 149 and 184)", async () => {
  const { control, deps } = rig();
  control.enter([], 5, 5);
  control.over(6, 6);
  await control.drop(6, 6);
  expect(deps.find).not.toHaveBeenCalled();
  expect(deps.hint).not.toHaveBeenCalled();
  expect(deps.drop).not.toHaveBeenCalled();
  expect(deps.show.mock.calls.every(([s]) => s === null)).toBe(true);
});

test("the drop sends the entries with the last keys read, the button's own left out", async () => {
  const { control, deps, hold } = rig();
  hold({ shift: true });
  control.enter(["C:\\a.txt"], 0, 0);
  await control.drop(0, 0);
  expect(deps.drop).toHaveBeenCalledWith(1, "D:\\Projets", ["C:\\a.txt"], { ctrl: false, shift: true, alt: false });
  expect(deps.show).toHaveBeenLastCalledWith(null);
  expect(deps.menu).not.toHaveBeenCalled();
});

test("with the right button the drop opens the menu, the left button's effect in bold; a choice sends its keys, « Annuler » nothing", async () => {
  const { control, deps, hold } = rig({ hint: vi.fn(async () => will("Déplacer dans Association", "move")) });
  hold({ right: true });
  control.enter(["C:\\a.txt", "C:\\b.txt", "C:\\c.txt"], 40, 50);
  await control.drop(40, 50);
  expect(deps.drop).not.toHaveBeenCalled();
  const menu = deps.menu.mock.calls[0]![0] as {
    x: number;
    y: number;
    count: number;
    place: string;
    effect: string;
    choose: (e: string | null) => void;
  };
  expect(menu).toMatchObject({ x: 40, y: 50, count: 3, place: "Association", effect: "move" });
  menu.choose(null);
  expect(deps.drop).not.toHaveBeenCalled();
  menu.choose("link");
  expect(deps.drop).toHaveBeenCalledWith(1, "D:\\Projets", ["C:\\a.txt", "C:\\b.txt", "C:\\c.txt"], { ctrl: false, shift: false, alt: true });
  menu.choose("copy");
  expect(deps.drop).toHaveBeenLastCalledWith(1, "D:\\Projets", expect.anything(), { ctrl: true, shift: false, alt: false });
});

test("a question that fails forgets the target and its words: the drop there does nothing", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const hint = vi.fn(async (): Promise<DropHint> => will());
  const { control, deps } = rig({ hint });
  control.enter(["C:\\a.txt"], 0, 0);
  await flush();
  hint.mockRejectedValueOnce(new Error("gone"));
  const find = deps.find as ReturnType<typeof vi.fn>;
  find.mockResolvedValueOnce({ tab: 2, into: "E:\\", edge });
  control.over(9, 9);
  await flush();
  await flush();
  expect(deps.show).toHaveBeenLastCalledWith({ x: 9, y: 9, count: 1, hint: null, edge: null });
  find.mockResolvedValueOnce(null);
  await control.drop(9, 9);
  expect(deps.drop).not.toHaveBeenCalled();
});

test("a drag that left carries nothing more: a late move draws nothing", async () => {
  const { control, deps } = rig();
  control.enter(["C:\\a.txt"], 0, 0);
  await flush();
  control.leave();
  const shown = deps.show.mock.calls.length;
  control.over(3, 3);
  await control.drop(3, 3);
  await flush();
  expect(deps.find).toHaveBeenCalledTimes(1);
  expect(deps.show.mock.calls.slice(shown).every(([s]) => s === null)).toBe(true);
  expect(deps.drop).not.toHaveBeenCalled();
});

test("at the drop the button is up already: the keys read while hovering count, the menu opens (decisions 158 and 166)", async () => {
  const { control, deps, hold } = rig();
  hold({ right: true, ctrl: true });
  control.enter(["C:\\a.txt"], 0, 0);
  control.over(5, 5);
  await flush();
  const read = deps.keys.mock.calls.length;
  hold({});
  await control.drop(8, 8);
  expect(deps.keys).toHaveBeenCalledTimes(read);
  expect(deps.drop).not.toHaveBeenCalled();
  expect(deps.menu).toHaveBeenCalledTimes(1);
  expect(deps.hint).toHaveBeenLastCalledWith(1, "D:\\Projets", ["C:\\a.txt"], { ctrl: true, shift: false, alt: false });
});

test("a drag that leaves, or Échap, draws nothing again, and an answer that comes after is dropped", async () => {
  let answer: (() => void) | null = null;
  const hint = vi.fn(async () => {
    await new Promise<void>((r) => (answer = r));
    return will();
  });
  const { control, deps } = rig({ hint });
  control.enter(["C:\\a.txt"], 0, 0);
  await flush();
  control.leave();
  expect(deps.show).toHaveBeenLastCalledWith(null);
  answer!();
  await flush();
  expect(deps.show).toHaveBeenLastCalledWith(null);
});

test("carrying out asks Rust for the marks' paths, then starts the system's drag; no paths, no drag", async () => {
  const out = vi.fn(async () => "copy" as const);
  await carryOut(2, 9, 4, { paths: vi.fn(async () => ["D:\\x", "D:\\y"]), out })();
  expect(out).toHaveBeenCalledWith(["D:\\x", "D:\\y"]);
  out.mockClear();
  await carryOut(2, 9, 4, { paths: vi.fn(async () => []), out })();
  expect(out).not.toHaveBeenCalled();
});

test("a list read again between the press and the drag: what was pressed leaves all the same", async () => {
  let generation = 9;
  const paths = vi.fn(async (_tab: number, drawn: number) => (drawn === generation ? ["D:\\x"] : []));
  const out = vi.fn(async () => null);
  const start = carryOut(2, 9, 4, { paths, out });
  generation = 10;
  await start();
  expect(out).toHaveBeenCalledWith(["D:\\x"]);
  expect(paths).toHaveBeenCalledTimes(1);
});

test("a press whose paths Rust would not give says so only if it is dragged", async () => {
  const out = vi.fn(async () => null);
  const start = carryOut(2, 9, 4, { paths: vi.fn(async () => Promise.reject(new Error("no"))), out });
  await Promise.resolve();
  await expect(start()).rejects.toThrow("no");
  expect(out).not.toHaveBeenCalled();
});

test("carrying out goes through drag_paths then drag_out", async () => {
  invoke.mockImplementation(async (cmd: string) => (cmd === "drag_paths" ? ["D:\\x"] : null));
  await carryOut(2, 9, 4)();
  expect(invoke.mock.calls).toEqual([
    ["drag_paths", { tab: 2, generation: 9, row: 4 }],
    ["drag_out", { paths: ["D:\\x"] }],
  ]);
});

/** Two panes and a sidebar, `elementFromPoint` giving what the test names. */
function page() {
  document.body.innerHTML = `
    <nav><button class="hold-side-row" data-open="E:\\">E:</button></nav>
    <section class="hold-pane is-inactive" data-pane="0" data-tab="3">
      <div class="hold-tabbar"><button class="hold-tab" data-tab="3">A</button><button class="hold-tab" data-tab="4">B</button></div>
      <div class="hold-list"><div class="hold-row" data-row="0" data-generation="7" data-kind="up"></div><div class="hold-row" data-row="1" data-generation="7" data-kind="dir"></div><div class="hold-row" data-row="2" data-generation="7" data-kind="file"></div></div>
    </section>
    <section class="hold-pane is-active" data-pane="1" data-tab="5"><div class="hold-grid"></div></section>`;
  const at = (selector: string) => {
    document.elementFromPoint = () => document.querySelector(selector);
  };
  return at;
}

test("the target under the pointer: a tab, a sidebar row (on the active tab), a folder row, else the pane's list", async () => {
  const at = page();
  const folder = vi.fn(async (_tab: number, _gen: number, row: number) => (row === 0 ? "D:\\" : "D:\\Projets\\Association"));
  at('.hold-tab[data-tab="4"]');
  expect(await findTarget(document, 0, 0, folder)).toEqual({ tab: 4, into: null, edge: document.querySelector('.hold-tab[data-tab="4"]') });
  at(".hold-side-row");
  expect(await findTarget(document, 0, 0, folder)).toEqual({ tab: 5, into: "E:\\", edge: document.querySelector(".hold-side-row") });
  at('[data-row="1"]');
  expect(await findTarget(document, 0, 0, folder)).toEqual({
    tab: 3,
    into: "D:\\Projets\\Association",
    edge: document.querySelector('[data-row="1"]'),
  });
  expect(folder).toHaveBeenLastCalledWith(3, 7, 1);
  at('[data-row="0"]');
  expect((await findTarget(document, 0, 0, folder))?.into).toBe("D:\\");
  folder.mockClear();
  at('[data-row="2"]');
  expect(await findTarget(document, 0, 0, folder)).toEqual({ tab: 3, into: null, edge: document.querySelector(".hold-list") });
  expect(folder).not.toHaveBeenCalled();
  at(".hold-grid");
  expect(await findTarget(document, 0, 0, folder)).toEqual({ tab: 5, into: null, edge: document.querySelector(".hold-grid") });
  at("nav");
  expect(await findTarget(document, 0, 0, folder)).toBeNull();
});

test("a folder row Rust no longer knows (the list changed) aims at the pane's folder", async () => {
  const at = page();
  at('[data-row="1"]');
  expect(await findTarget(document, 0, 0, async () => null)).toEqual({ tab: 3, into: null, edge: document.querySelector(".hold-list") });
});
