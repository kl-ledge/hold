// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Segmented } from "./controls";

// jsdom lays nothing out: each choice's width in a row and its place's width are given here, and the place's
// observer is called by hand, as the window is resized
let rowWidths: Record<string, number> = {};
let room = 0;
let reads: (() => void)[] = [];
const resize = () => reads.forEach((read) => read());

beforeEach(() => {
  reads = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(read: () => void) {
        reads.push(read);
      }
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockImplementation(function (this: HTMLElement) {
    // (in a column a choice is as narrow as its longest option: what it measures then says nothing of a row)
    if (this.hasAttribute("data-column")) return 200;
    return rowWidths[this.getAttribute("aria-label") ?? ""] ?? 0;
  });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => room);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** Two choices in their own places: « À l'ouverture » (482 px in a row) and « Thème » (367 px). */
function view() {
  return render(
    <>
      <div>
        <Segmented
          label="À l’ouverture"
          options={[
            ["restore", "Rouvrir les onglets de la dernière fois"],
            ["home", "Un onglet sur le dossier personnel"],
          ]}
          value="restore"
          onPick={() => {}}
        />
      </div>
      <div>
        <Segmented
          label="Thème"
          options={[
            ["berth", "Comme Berth"],
            ["windows", "Comme Windows"],
            ["light", "Clair"],
            ["dark", "Sombre"],
          ]}
          value="berth"
          onPick={() => {}}
        />
      </div>
    </>,
  );
}

const column = (container: HTMLElement, label: string) => container.querySelector(`[aria-label="${label}"]`)?.hasAttribute("data-column");

test("0.8.1 (review-qa C6): only a choice wider than its place goes in a column, and back in a row with the room", () => {
  rowWidths = { "À l’ouverture": 482, Thème: 367 };
  room = 600;
  const { container } = view();
  expect(column(container, "À l’ouverture")).toBe(false);
  expect(column(container, "Thème")).toBe(false);
  // under 720 px: 440 px of room, « À l'ouverture » alone in a column
  room = 440;
  act(() => resize());
  expect(column(container, "À l’ouverture")).toBe(true);
  expect(column(container, "Thème")).toBe(false);
  // a resize that leaves the room under its width in a row keeps it in a column (not its 200 px in a column)
  room = 420;
  act(() => resize());
  expect(column(container, "À l’ouverture")).toBe(true);
  // Taille de l'interface at 200 %: Thème does not fit either
  room = 300;
  act(() => resize());
  expect(column(container, "Thème")).toBe(true);
  // the room back: both in a row again
  room = 600;
  act(() => resize());
  expect(column(container, "À l’ouverture")).toBe(false);
  expect(column(container, "Thème")).toBe(false);
});
