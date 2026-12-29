// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { DialogView } from "./snapshot";

const invoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
// (the real order, which `testSetup.ts` takes away)
vi.unmock("./intentOrder");

import { afterIntents, PATIENCE } from "./intentOrder";
import { agentShow, dialogEdited, dialogSubmit, intents } from "./ipc";
import { OpDialog } from "../views/OpDialog";

/** The answers Rust has not given yet, in the order the requests were sent. */
let answers: { yes: (value?: unknown) => void; no: (error: unknown) => void }[] = [];
const sent = () => invoke.mock.calls.map(([command, args]) => (args as { text?: string } | undefined)?.text ?? command);
/** Lets what an answer started run. */
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
  answers = [];
  invoke.mockReset();
  invoke.mockImplementation(() => new Promise((yes, no) => answers.push({ yes, no })));
});
afterEach(async () => {
  cleanup();
  // (the order is the page's: nothing may be left for the next test)
  for (let turn = 0; turn < 10; turn++) {
    answers.splice(0).forEach((answer) => answer.yes());
    await settle();
  }
  vi.useRealTimers();
});

test("an intent leaves once Rust has the one before it", async () => {
  for (const text of ["s", "se", "seu", "seul"]) void intents.quickFilter(1, text);
  expect(sent()).toEqual(["s"]);
  answers[0]!.yes();
  await settle();
  expect(sent()).toEqual(["s", "se"]);
  answers[1]!.yes();
  await settle();
  answers[2]!.yes();
  await settle();
  expect(sent()).toEqual(["s", "se", "seu", "seul"]);
});

test("the order holds from one command to another, and an answer goes to its own call", async () => {
  const down = intents.act("down", 20, 1);
  const edited = dialogEdited(4);
  void dialogSubmit("nom", "ask", false, 4);
  expect(sent()).toEqual(["act"]);
  answers[0]!.yes("a");
  await expect(down).resolves.toBe("a");
  await settle();
  expect(sent()).toEqual(["act", "dialog_edited"]);
  answers[1]!.yes("b");
  await expect(edited).resolves.toBe("b");
  await settle();
  expect(sent()).toEqual(["act", "dialog_edited", "nom"]);
});

test("an intent refused is said to its caller, and the next one leaves", async () => {
  const refused = expect(intents.quickFilter(1, "s")).rejects.toBe("no");
  void intents.quickFilter(1, "se");
  answers[0]!.no("no");
  await refused;
  await settle();
  expect(sent()).toEqual(["s", "se"]);
});

test("an answer that never comes holds the next intent for a time only, and a late one sends nothing twice", async () => {
  for (const text of ["s", "se", "seu"]) void intents.quickFilter(1, text);
  await vi.advanceTimersByTimeAsync(PATIENCE - 1);
  expect(sent()).toEqual(["s"]);
  await vi.advanceTimersByTimeAsync(1);
  expect(sent()).toEqual(["s", "se"]);
  answers[0]!.yes();
  await settle();
  expect(sent()).toEqual(["s", "se"]);
  answers[1]!.yes();
  await settle();
  expect(sent()).toEqual(["s", "se", "seu"]);
});

test("each intent has the page and its number, in headers that JSON keeps; what reads has none", async () => {
  const headers = () => (JSON.parse(JSON.stringify(invoke.mock.lastCall![2])) as { headers: Record<string, string> }).headers["Hold-Intent"]!;
  void intents.endMarkRun();
  const [page, first] = headers().split(" ");
  expect(page).toMatch(/^[0-9a-f-]{36}$/);
  answers.shift()!.yes();
  await settle();
  void intents.quickFilter(1, "s");
  expect(headers()).toBe(`${page} ${Number(first) + 1}`);
  void intents.complete("type Ca");
  expect(invoke.mock.lastCall).toEqual(["complete", { text: "type Ca" }]);
});

test("what ends the page waits for every intent sent, or for a time only", async () => {
  const closed = vi.fn();
  afterIntents(closed);
  expect(closed).toHaveBeenCalledTimes(1);
  void intents.quickFilter(1, "s");
  void intents.quickFilter(1, "se");
  afterIntents(closed);
  answers[0]!.yes();
  await settle();
  expect(closed).toHaveBeenCalledTimes(1);
  answers[1]!.yes();
  await settle();
  expect(closed).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(PATIENCE);
  expect(closed).toHaveBeenCalledTimes(2);

  for (const text of ["s", "se", "seu"]) void intents.quickFilter(1, text);
  afterIntents(closed);
  await vi.advanceTimersByTimeAsync(PATIENCE - 1);
  expect(closed).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(1);
  expect(closed).toHaveBeenCalledTimes(3);
});

test("what reads, or waits for the disk, neither waits for the intents nor holds them", async () => {
  void intents.quickFilter(1, "s");
  void agentShow(2);
  void intents.complete("type Ca");
  expect(sent()).toEqual(["s", "agent_show", "type Ca"]);
  answers[0]!.yes();
  await settle();
  void intents.quickFilter(1, "se");
  expect(sent()).toEqual(["s", "agent_show", "type Ca", "se"]);
});

test("the operation window's own waits hold behind an intent unanswered: the format, its name, then Entrée", async () => {
  const dialog: DialogView = {
    kind: "compress",
    title: "Compresser",
    text: "Compresser « photos » dans :",
    field: { value: "E:\\photos.zip", select: [0, 9] },
    secret: false,
    account: null,
    busy: null,
    onConflict: null,
    formats: [
      { format: "zip", label: "zip" },
      { format: "sevenZ", label: "7z" },
    ],
    format: "zip",
    refusal: null,
    button: "Compresser",
    cancel: "Annuler",
    danger: false,
    note: null,
    names: [],
    flat: null,
    id: 7,
    shown: 7,
  };
  render(<OpDialog dialog={dialog} keymap={[]} />);
  void intents.act("down", 20, 1);
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "sevenZ" } });
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter", code: "Enter" });
  for (let turn = 0; turn < 4; turn++) {
    expect(answers).toHaveLength(1);
    answers.pop()!.yes(invoke.mock.lastCall![0] === "dialog_format" ? "E:\\photos.7z" : undefined);
    await settle();
  }
  expect(invoke.mock.calls.map(([command]) => command)).toEqual(["act", "dialog_format", "dialog_format", "dialog_submit"]);
  expect(invoke.mock.lastCall![1]).toMatchObject({ text: "E:\\photos.7z", shown: 7 });
});
