// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Content, PreviewView } from "../lib/snapshot";
import { usePreview } from "../lib/usePreview";
import type { ContentHandle } from "./PreviewContent";
import { previewOf } from "./previewFixtures";

/** The texts `preview_text` answers, by token; `null` for a token that is no longer Rust's. */
const texts: Record<number, string | null> = {};
const invoke = vi.fn(async (_command: string, args: { token: number }) => texts[args.token] ?? null);
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args: { token: number }) => invoke(command, args) }));
const { PreviewContent } = await import("./PreviewContent");

const handle = createRef<ContentHandle>();
/** The content as the quick view and the viewer draw it. */
function Harness({ preview, zoomable = false }: { preview: PreviewView; zoomable?: boolean }) {
  const shown = usePreview(preview);
  return (
    <>
      <h1>{shown.drawn?.preview.name}</h1>
      <PreviewContent shown={shown} zoomable={zoomable} ref={handle} />
    </>
  );
}
const TEXT: Content = { kind: "text", note: null };
const PNG: Content = { kind: "image", width: 800, height: 400 };
/** Lets the promises answer, and `ms` pass. */
const pass = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));
const box = () => document.querySelector<HTMLElement>(".hold-view-box")!;
const images = () => [...document.querySelectorAll<HTMLImageElement>(".hold-view-image")];
const visible = () => images().filter((i) => !i.classList.contains("is-coming"));
const name = () => document.querySelector("h1")!.textContent;
/** A picture that arrives, of its size in pixels. */
function arrive(img: HTMLImageElement, width = 800, height = 400) {
  Object.defineProperty(img, "naturalWidth", { value: width, configurable: true });
  Object.defineProperty(img, "naturalHeight", { value: height, configurable: true });
  fireEvent.load(img);
}

beforeEach(() => {
  vi.useFakeTimers();
  invoke.mockClear();
  for (const token of Object.keys(texts)) delete texts[Number(token)];
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("text: asked once per token, drawn as text and never as HTML, its note after it", async () => {
  texts[2] = "<b>gras</b>\nligne 2";
  const note = "Début du fichier : 2 Mo sur 480 Mo";
  const { rerender } = render(<Harness preview={previewOf(2, { kind: "text", note })} />);
  await pass();
  expect(document.querySelector(".hold-view-text")!.textContent).toBe("<b>gras</b>\nligne 2");
  expect(document.querySelector("b")).toBeNull();
  expect(box().textContent!.endsWith(note)).toBe(true);
  // another snapshot, the same token
  rerender(<Harness preview={previewOf(2, { kind: "text", note })} />);
  await pass();
  expect(invoke.mock.calls).toEqual([["preview_text", { token: 2 }]]);
  texts[3] = "autre";
  rerender(<Harness preview={previewOf(3, TEXT)} />);
  await pass();
  expect(invoke).toHaveBeenCalledTimes(2);
  expect(document.querySelector(".hold-view-text")!.textContent).toBe("autre");
});

test("an empty text file says so", async () => {
  texts[2] = "";
  render(<Harness preview={previewOf(2, TEXT)} />);
  await pass();
  expect(box().textContent).toBe("(fichier vide)");
});

test("« Lecture… », a failure and the details' sentence are the snapshot's", () => {
  const { rerender } = render(<Harness preview={previewOf(2, { kind: "reading" })} />);
  expect(box().textContent).toBe("Lecture…");
  rerender(<Harness preview={previewOf(2, { kind: "failed", message: "Impossible de lire ce fichier : Accès refusé." })} />);
  expect(box().textContent).toBe("Impossible de lire ce fichier : Accès refusé.");
  rerender(<Harness preview={previewOf(2, { kind: "info", line: "Ce fichier est en ligne seulement." })} />);
  expect(box().textContent).toBe("Ce fichier est en ligne seulement.");
  expect(box().querySelector<HTMLImageElement>(".hold-pic img")!.src).toContain("t%3Atoml%3A72");
});

test("an image: asked by its token, named as the file, shown once loaded, at its size when it fits", async () => {
  render(<Harness preview={previewOf(4, PNG, { name: "panorama.png" })} />);
  const [img] = images();
  expect(img!.src).toBe("http://hold-view.localhost/4/image");
  expect(img!.alt).toBe("panorama.png");
  expect(visible()).toEqual([]);
  arrive(img!);
  expect(visible()).toEqual([img]);
  // (jsdom lays nothing out: the view is 900 × 600)
  expect([img!.style.width, img!.style.height]).toEqual(["800px", "400px"]);
});

test("a large image is fitted in the view", () => {
  render(<Harness preview={previewOf(4, { kind: "image", width: 8600, height: 1000 })} />);
  arrive(images()[0]!, 2048, 238);
  expect(parseFloat(images()[0]!.style.width)).toBeCloseTo(860);
});

test("the previous file stays, under its name, until the next one is there", async () => {
  texts[2] = "le premier";
  const { rerender } = render(<Harness preview={previewOf(2, TEXT, { name: "a.txt" })} />);
  await pass();
  rerender(<Harness preview={previewOf(3, PNG, { name: "b.png" })} />);
  expect(name()).toBe("a.txt");
  expect(box().textContent).toBe("le premier");
  arrive(images()[0]!);
  expect(name()).toBe("b.png");
  expect(document.querySelector(".hold-view-text")).toBeNull();
  // the element that loaded is the one shown: nothing is asked twice
  const [b] = images();
  rerender(<Harness preview={previewOf(4, PNG, { name: "c.png" })} />);
  expect(visible()).toEqual([b]);
  expect(images()).toHaveLength(2);
  const c = images().find((i) => i !== b)!;
  arrive(c);
  expect(images()).toEqual([c]);
  expect(name()).toBe("c.png");
});

test("a content 300 ms late: « Lecture… » under the new name, then the content", async () => {
  texts[2] = "le premier";
  const { rerender } = render(<Harness preview={previewOf(2, TEXT, { name: "a.txt" })} />);
  await pass();
  rerender(<Harness preview={previewOf(3, PNG, { name: "b.png" })} />);
  await pass(290);
  expect(name()).toBe("a.txt");
  await pass(20);
  expect(name()).toBe("b.png");
  expect(box().textContent).toBe("Lecture…");
  arrive(images()[0]!);
  expect(box().textContent).toBe("");
  expect(visible()).toHaveLength(1);
});

test("a token refused for a moment keeps what is drawn, without « Lecture… » nor a broken image", async () => {
  texts[2] = "le premier";
  const { rerender } = render(<Harness preview={previewOf(2, TEXT, { name: "a.txt" })} />);
  await pass();
  // the text: `null`
  rerender(<Harness preview={previewOf(3, TEXT, { name: "b.txt" })} />);
  await pass();
  await pass(380);
  expect([name(), box().textContent]).toEqual(["a.txt", "le premier"]);
  // the image: 404
  rerender(<Harness preview={previewOf(4, PNG, { name: "c.png" })} />);
  fireEvent.error(images()[0]!);
  await pass(380);
  expect([name(), box().textContent]).toEqual(["a.txt", "le premier"]);
  expect(visible()).toEqual([]);
  // the next content comes
  texts[5] = "le suivant";
  rerender(<Harness preview={previewOf(5, TEXT, { name: "d.txt" })} />);
  await pass();
  expect([name(), box().textContent]).toEqual(["d.txt", "le suivant"]);
});

test("a picture the WebView cannot draw is tried again once, then the details take its place", async () => {
  render(<Harness preview={previewOf(4, PNG, { name: "casse.png" })} />);
  fireEvent.error(images()[0]!);
  await pass(500);
  expect(images()).toHaveLength(1);
  fireEvent.error(images()[0]!);
  await pass(500);
  expect(images()).toHaveLength(0);
  expect(name()).toBe("casse.png");
  expect(box().querySelector(".hold-pic")).not.toBeNull();
});

test("the zoom: +, -, 0, Ctrl wheel; it goes back to the fit with the next file, not with the same one read again", () => {
  const big: Content = { kind: "image", width: 1720, height: 860 };
  const { rerender } = render(<Harness zoomable preview={previewOf(4, big, { name: "a.png" })} />);
  const width = () => parseFloat(visible()[0]!.style.width);
  arrive(images()[0]!, 1720, 860);
  expect(width()).toBeCloseTo(860);
  act(() => handle.current!.run("zoomIn"));
  expect(width()).toBeCloseTo(1075);
  act(() => handle.current!.run("zoomOut"));
  act(() => handle.current!.run("zoomOut"));
  expect(width()).toBeCloseTo(688);
  act(() => handle.current!.run("zoomReset"));
  expect(width()).toBe(1720);
  const wheel = new WheelEvent("wheel", { deltaY: 100, ctrlKey: true, bubbles: true, cancelable: true });
  act(() => void visible()[0]!.dispatchEvent(wheel));
  expect(wheel.defaultPrevented).toBe(true);
  expect(width()).toBeCloseTo(1376);
  // (the wheel alone scrolls)
  const plain = new WheelEvent("wheel", { deltaY: 100, bubbles: true, cancelable: true });
  act(() => void visible()[0]!.dispatchEvent(plain));
  expect(plain.defaultPrevented).toBe(false);
  rerender(<Harness zoomable preview={previewOf(5, big, { name: "a.png" })} />);
  arrive(images().at(-1)!, 1720, 860);
  expect(width()).toBeCloseTo(1376);
  rerender(<Harness zoomable preview={previewOf(6, big, { name: "b.png" })} />);
  arrive(images().at(-1)!, 1720, 860);
  expect(width()).toBeCloseTo(860);
});

test("the quick view does not zoom", () => {
  render(<Harness preview={previewOf(4, PNG)} />);
  arrive(images()[0]!);
  act(() => handle.current!.run("zoomIn"));
  expect(images()[0]!.style.width).toBe("800px");
});

test("dragging moves a content larger than the view", () => {
  render(<Harness zoomable preview={previewOf(4, { kind: "image", width: 4000, height: 4000 })} />);
  arrive(images()[0]!, 4000, 4000);
  act(() => handle.current!.run("zoomReset"));
  Object.defineProperties(box(), { clientWidth: { value: 900 }, clientHeight: { value: 600 } });
  box().scrollLeft = 500;
  box().scrollTop = 500;
  fireEvent.mouseDown(images()[0]!, { button: 0, clientX: 300, clientY: 300 });
  fireEvent.mouseMove(window, { buttons: 1, clientX: 250, clientY: 330 });
  expect([box().scrollLeft, box().scrollTop]).toEqual([550, 470]);
  fireEvent.mouseUp(window);
  fireEvent.mouseMove(window, { buttons: 0, clientX: 0, clientY: 0 });
  expect([box().scrollLeft, box().scrollTop]).toEqual([550, 470]);
});

test("the content scrolls by its keys, and starts at the top with another file", async () => {
  texts[2] = "a\n".repeat(500);
  texts[3] = "b\n".repeat(500);
  texts[4] = "b\n".repeat(500);
  const { rerender } = render(<Harness preview={previewOf(2, TEXT, { name: "a.txt" })} />);
  await pass();
  Object.defineProperties(box(), { clientHeight: { value: 600 }, scrollHeight: { value: 9500 } });
  act(() => handle.current!.run("scrollPageDown"));
  expect(box().scrollTop).toBe(560);
  act(() => handle.current!.run("scrollPageDown"));
  act(() => handle.current!.run("scrollPageUp"));
  expect(box().scrollTop).toBe(560);
  act(() => handle.current!.scroll(0, 40));
  expect(box().scrollTop).toBe(600);
  act(() => handle.current!.run("scrollBottom"));
  expect(box().scrollTop).toBe(9500);
  act(() => handle.current!.run("scrollTop"));
  expect(box().scrollTop).toBe(0);
  box().scrollTop = 700;
  rerender(<Harness preview={previewOf(3, TEXT, { name: "b.txt" })} />);
  await pass();
  expect(box().scrollTop).toBe(0);
  // the same file, changed on the disk
  box().scrollTop = 700;
  rerender(<Harness preview={previewOf(4, TEXT, { name: "b.txt" })} />);
  await pass();
  expect(box().scrollTop).toBe(700);
});

test("a second asking 300 ms late shows « Lecture… »", async () => {
  texts[2] = "le premier";
  const { rerender } = render(<Harness preview={previewOf(2, TEXT, { name: "a.txt" })} />);
  await pass();
  rerender(<Harness preview={previewOf(3, PNG, { name: "b.png" })} />);
  fireEvent.error(images()[0]!);
  await pass(500);
  expect(name()).toBe("a.txt");
  await pass(290);
  expect(name()).toBe("a.txt");
  await pass(20);
  expect([name(), box().textContent]).toEqual(["b.png", "Lecture…"]);
  arrive(images()[0]!);
  expect(visible()).toHaveLength(1);
});

test("Ctrl A selects the text shown, without its note; nothing on another content", async () => {
  texts[2] = "un\ndeux";
  const { rerender } = render(<Harness preview={previewOf(2, { kind: "text", note: "Début du fichier" })} />);
  await pass();
  act(() => handle.current!.selectAll());
  expect(document.getSelection()!.toString()).toBe("un\ndeux");
  document.getSelection()!.removeAllRanges();
  rerender(<Harness preview={previewOf(3, { kind: "info", line: "Dossier parent" })} />);
  act(() => handle.current!.selectAll());
  expect(document.getSelection()!.rangeCount).toBe(0);
});

test("a selection does not stay on the next text", async () => {
  texts[2] = "un";
  texts[3] = "deux";
  const { rerender } = render(<Harness preview={previewOf(2, TEXT)} />);
  await pass();
  document.getSelection()!.selectAllChildren(document.querySelector(".hold-view-text")!);
  rerender(<Harness preview={previewOf(3, TEXT, { name: "b.txt" })} />);
  await pass();
  expect(document.getSelection()!.isCollapsed).toBe(true);
});

test("what is copied is the selected text itself", async () => {
  texts[2] = "un\ndeux";
  render(<Harness preview={previewOf(2, TEXT)} />);
  await pass();
  document.getSelection()!.selectAllChildren(box());
  const data = { setData: vi.fn() };
  const copied = fireEvent.copy(document.querySelector(".hold-view-text div")!, { clipboardData: data });
  expect(copied).toBe(false);
  expect(data.setData).toHaveBeenCalledWith("text/plain", "un\r\ndeux");
  screen.getByText("Cargo.toml");
});
