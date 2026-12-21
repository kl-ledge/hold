// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const { Sidebar, splitDriveName } = await import("./Sidebar");

afterEach(cleanup);

test("a drive's letter is kept apart from its label, which alone is cut", () => {
  expect(splitDriveName("work (\\\\bxlvdevfs01) (W:)")).toEqual({ label: "work (\\\\bxlvdevfs01)", letter: "(W:)" });
  expect(splitDriveName("Système (C:)")).toEqual({ label: "Système", letter: "(C:)" });
  expect(splitDriveName("Sans lettre")).toEqual({ label: "Sans lettre", letter: "" });
});

test("the drive's button shows its letter apart and its whole name as a tooltip", () => {
  const name = "work (\\\\bxlvdevfs01) (W:)";
  render(<Sidebar drives={[{ root: "W:\\", name, free: "162,3 Go libres", used: 0.58, current: false }]} />);
  const line = screen.getByTitle(name);
  expect(line.querySelector(".hold-drive-label")?.textContent).toBe("work (\\\\bxlvdevfs01)");
  expect(line.querySelector(".hold-drive-letter")?.textContent).toBe("\u00a0(W:)");
});
