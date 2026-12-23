// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { DriveView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { DrivesMenu, splitDriveName } = await import("./DrivesMenu");

const drive = (root: string, name: string, kind: DriveView["kind"], free: string | null = "1,0 Go libres sur 2,0 Go"): DriveView => ({
  root,
  name,
  free,
  kind,
  used: 0.5,
  current: false,
});
const drives = [
  drive("C:\\", "Système (C:)", "disk"),
  drive("D:\\", "Données (D:)", "disk", "612,0 Go libres sur 1,8 To"),
  drive("F:\\", "Lecteur USB (F:)", "usb", null),
  drive("W:\\", "work (\\\\bxlvdevfs01) (W:)", "net"),
];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const menu = (onClose = vi.fn()) => {
  render(<DrivesMenu drives={drives} current="D:" tab={7} pane="Volet gauche" left={40} onClose={onClose} />);
  return { el: screen.getByRole("menu", { name: "Lecteurs, Volet gauche" }), onClose };
};
const items = () => screen.getAllByRole("menuitem");

test("a drive's letter is kept apart from its label, which alone is cut", () => {
  expect(splitDriveName("work (\\\\bxlvdevfs01) (W:)")).toEqual({ label: "work (\\\\bxlvdevfs01)", letter: "(W:)" });
  expect(splitDriveName("Système (C:)")).toEqual({ label: "Système", letter: "(C:)" });
  expect(splitDriveName("Sans lettre")).toEqual({ label: "Sans lettre", letter: "" });
});

test("each row has its key, its name with the letter, its space; the pane's drive a check and the focus", () => {
  const { el } = menu();
  expect(el.textContent).toContain("LECTEURS");
  const d = items()[1]!;
  expect(d.querySelector(".hold-drive-key")?.textContent).toBe("D");
  expect(d.querySelector(".hold-drive-label")?.textContent).toBe("Données");
  expect(d.querySelector(".hold-drive-letter")?.textContent).toBe("\u00a0(D:)");
  expect(d.querySelector(".hold-drive-free")?.textContent).toBe("612,0 Go libres sur 1,8 To");
  expect(d.title).toBe("");
  expect(d.getAttribute("aria-current")).toBe("true");
  expect(d.querySelector('[aria-label="Lecteur du volet"]')).not.toBeNull();
  expect(items()[0]!.querySelector('[aria-label="Lecteur du volet"]')).toBeNull();
  expect(document.activeElement).toBe(d);
  expect(items()[3]!.querySelector(".hold-drive-label")?.textContent).toBe("work (\\\\bxlvdevfs01)");
  expect(el.style.left).toBe("40px");
});

test("a letter opens its drive and closes the popup", () => {
  const { el, onClose } = menu();
  fireEvent.keyDown(el, { key: "w" });
  expect(invoke).toHaveBeenCalledWith("drive_open", { tab: 7, root: "W:\\" });
  expect(onClose).toHaveBeenCalled();
});

test("a letter no drive has does nothing", () => {
  const { el, onClose } = menu();
  fireEvent.keyDown(el, { key: "q" });
  expect(invoke).not.toHaveBeenCalled();
  expect(onClose).not.toHaveBeenCalled();
});

test("↑ and ↓ move, Entrée (the button's click) opens", () => {
  const { el } = menu();
  fireEvent.keyDown(el, { key: "ArrowDown" });
  expect(document.activeElement).toBe(items()[2]);
  fireEvent.keyDown(el, { key: "ArrowUp" });
  fireEvent.keyDown(el, { key: "ArrowUp" });
  expect(document.activeElement).toBe(items()[0]);
  fireEvent.click(document.activeElement as HTMLElement);
  expect(invoke).toHaveBeenCalledWith("drive_open", { tab: 7, root: "C:\\" });
});

test("Échap and a click elsewhere close it", () => {
  const { el, onClose } = menu();
  fireEvent.keyDown(el, { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(1);
  fireEvent.mouseDown(document.body);
  expect(onClose).toHaveBeenCalledTimes(2);
  fireEvent.mouseDown(items()[0]!);
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("Linux (WSL) comes last, without a letter nor a gauge, and opens its distributions", () => {
  const wsl = drive("\\\\wsl.localhost", "Linux (WSL)", "wsl", null);
  render(<DrivesMenu drives={[...drives, wsl]} current={"\\\\wsl.localhost\\Ubuntu"} tab={7} pane="Volet gauche" left={40} onClose={vi.fn()} />);
  const row = items()[4]!;
  expect(row.querySelector(".hold-drive-label")?.textContent).toBe("Linux (WSL)");
  expect(row.querySelector(".hold-drive-key")?.textContent).toBe("");
  expect(row.querySelector(".hold-gauge")).toBeNull();
  expect(row.querySelector(".hold-drive-free")?.textContent).toBe("\\\\wsl.localhost");
  expect(row.getAttribute("aria-current")).toBe("true");
  fireEvent.click(row);
  expect(invoke).toHaveBeenCalledWith("drive_open", { tab: 7, root: "\\\\wsl.localhost" });
});
