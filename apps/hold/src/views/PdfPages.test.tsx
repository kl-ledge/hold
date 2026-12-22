// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { PdfPages } from "./PdfPages";

const pages = (count: number) => Array<[number, number]>(count).fill([800, 1100]);
const asked = () => [...document.querySelectorAll<HTMLImageElement>(".hold-page img")].map((i) => i.getAttribute("src"));
const url = (token: number, page: number, width: number) => `http://hold-view.localhost/${token}/page/${page}?width=${width}`;

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test("only the pages near the view are asked, in device pixels; the others keep their place", () => {
  vi.stubGlobal("devicePixelRatio", 1.5);
  const view = { top: 0, height: 600, width: 440 };
  const { container, rerender } = render(<PdfPages token={7} pages={pages(100)} view={view} />);
  expect(asked()).toEqual([url(7, 0, 600), url(7, 1, 600)]);
  // 100 pages of 550 px, 12 px between them, 20 px around
  expect(container.querySelector<HTMLElement>(".hold-pages")!.style.height).toBe(`${100 * 550 + 99 * 12 + 40}px`);
  rerender(<PdfPages token={7} pages={pages(100)} view={{ ...view, top: 50 * 562 }} />);
  expect(asked()).not.toContain(url(7, 0, 600));
  expect(asked()).toContain(url(7, 50, 600));
  expect(asked().length).toBeLessThanOrEqual(4);
  expect(screen.getByRole("img", { name: "Page 51 sur 100" })).toBeTruthy();
});

test("a page refused is asked again while it is on screen, and when it comes back", () => {
  const view = { top: 0, height: 600, width: 440 };
  const { rerender } = render(<PdfPages token={7} pages={pages(30)} view={view} />);
  const first = () => document.querySelector(".hold-page img")!;
  const one = first();
  fireEvent.error(one);
  expect(document.querySelector(".hold-page.is-loaded")).toBeNull();
  act(() => vi.advanceTimersByTime(500));
  expect(first()).not.toBe(one);
  expect(first().getAttribute("src")).toBe(url(7, 0, 400));
  expect(document.querySelector(".hold-page")!.textContent).toBe("");
  for (let i = 0; i < 20; i++) {
    fireEvent.error(first());
    act(() => vi.advanceTimersByTime(60_000));
  }
  const last = first();
  fireEvent.error(last);
  act(() => vi.advanceTimersByTime(600_000));
  // (given up: Windows cannot draw it)
  expect(first()).toBe(last);
  const sheet = document.querySelector(".hold-page")!;
  expect(sheet.textContent).toBe("Impossible d'afficher cette page.");
  expect(sheet.getAttribute("aria-label")).toBe("Page 1 sur 30 : Impossible d'afficher cette page.");
  rerender(<PdfPages token={7} pages={pages(30)} view={{ ...view, top: 10_000 }} />);
  rerender(<PdfPages token={7} pages={pages(30)} view={view} />);
  expect(first()).not.toBe(last);
});

test("a page drawn stays while a sharper one comes, asked once the zoom stands still", () => {
  const view = { top: 0, height: 600, width: 440 };
  const { rerender } = render(<PdfPages token={7} pages={pages(1)} view={view} />);
  const one = document.querySelector(".hold-page img")!;
  fireEvent.load(one);
  rerender(<PdfPages token={7} pages={pages(1)} view={view} zoom={1} />);
  expect(document.querySelector<HTMLElement>(".hold-page")!.style.width).toBe("800px");
  expect(asked()).toEqual([url(7, 0, 400)]);
  act(() => vi.advanceTimersByTime(150));
  expect(asked()).toEqual([url(7, 0, 400), url(7, 0, 800)]);
  expect(document.contains(one)).toBe(true);
  fireEvent.load(document.querySelectorAll(".hold-page img")[1]!);
  expect(asked()).toEqual([url(7, 0, 800)]);
});
