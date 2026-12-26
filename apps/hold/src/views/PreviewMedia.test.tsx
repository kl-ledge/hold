// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Content, PreviewView } from "../lib/snapshot";
import { usePreview } from "../lib/usePreview";
import { formatLabel, NO_ANSWER, NOT_READ, type ContentHandle } from "./PreviewContent";
import { clock, mediaFailure } from "./PreviewMedia";
import { previewOf } from "./previewFixtures";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
const { PreviewContent } = await import("./PreviewContent");
const { PreviewPane } = await import("./PreviewPane");

/** The containers the WebView of the tests plays. */
const PLAYS = new Set(["video/mp4", "audio/mp4", "audio/mpeg"]);
let played: string[] = [];

beforeEach(() => {
  played = [];
  vi.spyOn(HTMLMediaElement.prototype, "canPlayType").mockImplementation((mime: string) => (PLAYS.has(mime) ? "maybe" : ""));
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (this: HTMLMediaElement) {
    played.push("play");
    Object.defineProperty(this, "paused", { value: false, configurable: true });
    this.dispatchEvent(new Event("play"));
    return Promise.resolve();
  });
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(function (this: HTMLMediaElement) {
    played.push("pause");
    Object.defineProperty(this, "paused", { value: true, configurable: true });
    this.dispatchEvent(new Event("pause"));
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const MP4: Content = { kind: "media", mime: "video/mp4", video: true };
const MKV: Content = { kind: "media", mime: "video/x-matroska", video: true };
const M4A: Content = { kind: "media", mime: "audio/mp4", video: false };
const VIDEO_FACTS: PreviewView["facts"] = [
  ["Durée", "1:42:15"],
  ["Dimensions", "3840 × 2160"],
  ["Vidéo", "HEVC (H.265)"],
  ["Son", "E-AC-3, 5.1"],
  ["Taille", "3,8 Go"],
];
const video = (token: number, content: Content, name = "assemblee-2026.mp4") => previewOf(token, content, { name, facts: VIDEO_FACTS });

const handle = createRef<ContentHandle>();
function Harness({ preview, paused = false }: { preview: PreviewView; paused?: boolean }) {
  return <PreviewContent shown={usePreview(preview)} ref={handle} paused={paused} />;
}
const media = () => document.querySelector<HTMLMediaElement>("video, audio");
/** The element has read its first bytes: its length is known. */
function ready(el: HTMLMediaElement, duration = 727) {
  Object.defineProperty(el, "duration", { value: duration, configurable: true });
  fireEvent.loadedMetadata(el);
}

test("clock: minutes and seconds, hours when there are, 0:00 before the length is known", () => {
  expect([clock(0), clock(84), clock(727), clock(6135), clock(Number.NaN)]).toEqual(["0:00", "1:24", "12:07", "1:42:15", "0:00"]);
});

test("a video: by pieces from hold-view, paused on its first image, nothing starts by itself", () => {
  render(<Harness preview={video(7, MP4)} />);
  const el = media()!;
  expect(el.tagName).toBe("VIDEO");
  expect(el.getAttribute("src")).toBe("http://hold-view.localhost/7/media");
  expect(el.getAttribute("preload")).toBe("metadata");
  expect(el.hasAttribute("autoplay")).toBe(false);
  expect(played).toEqual([]);
  expect(screen.getByRole("button", { name: "Lecture" })).toBeTruthy();
  ready(el);
  expect(document.querySelector(".l8-time")!.textContent).toBe("0:00 / 12:07");
  expect(handle.current!.hasMedia()).toBe(true);
});

test("the player's actions: Espace plays and pauses, ← → by 5 s within the file, M cuts the sound", () => {
  render(<Harness preview={video(7, MP4)} />);
  const el = media()!;
  ready(el, 20);
  act(() => handle.current!.run("mediaPlay"));
  expect(played).toEqual(["play"]);
  expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  act(() => handle.current!.run("mediaPlay"));
  expect(played).toEqual(["play", "pause"]);
  act(() => handle.current!.run("mediaForward"));
  expect(el.currentTime).toBe(5);
  act(() => handle.current!.run("mediaForward"));
  act(() => handle.current!.run("mediaForward"));
  act(() => handle.current!.run("mediaForward"));
  expect(el.currentTime).toBe(20);
  act(() => handle.current!.run("mediaBack"));
  expect(el.currentTime).toBe(15);
  act(() => handle.current!.run("mediaMute"));
  expect(el.muted).toBe(true);
  fireEvent.volumeChange(el);
  expect(screen.getByRole("button", { name: "Muet" }).getAttribute("aria-pressed")).toBe("true");
});

test("another file stops the one the cursor left; the viewer over the quick view pauses it", () => {
  const { rerender } = render(<Harness preview={video(7, MP4)} />);
  const first = media()!;
  act(() => handle.current!.run("mediaPlay"));
  rerender(<Harness preview={video(8, MP4)} />);
  expect(first.isConnected).toBe(false);
  expect(media()!.getAttribute("src")).toBe("http://hold-view.localhost/8/media");
  act(() => handle.current!.run("mediaPlay"));
  played = [];
  rerender(<Harness preview={video(8, MP4)} paused />);
  expect(played).toEqual(["pause"]);
});

test("a sound: its cover from hold-view, the note when it has none", () => {
  render(<Harness preview={video(9, M4A, "discours.m4a")} />);
  expect(media()!.tagName).toBe("AUDIO");
  const cover = screen.getByRole("img", { name: "La pochette" });
  expect(cover.getAttribute("src")).toBe("http://hold-view.localhost/9/image");
  fireEvent.error(cover);
  expect(screen.getByRole("img", { name: "Pas de pochette" })).toBeTruthy();
});

test("a format the WebView does not read: its card, nothing asked of hold-view, the keys stay the list's", () => {
  render(<Harness preview={video(10, MKV, "concert-noel.mkv")} />);
  expect(media()).toBeNull();
  expect(document.querySelector(".l8-screen.is-none")!.textContent).toBe("MKV · HEVC");
  expect(screen.getByText(NOT_READ)).toBeTruthy();
  expect(handle.current!.hasMedia()).toBe(false);
});

test("the file that does not come (no byte, a 404): « Lecture impossible », and no player", () => {
  render(<Harness preview={video(11, MP4)} />);
  fireEvent.error(media()!);
  expect(screen.getByRole("alert").textContent).toBe(NO_ANSWER);
  expect(media()).toBeNull();
  expect(screen.queryByText(NOT_READ)).toBeNull();
  expect(handle.current!.hasMedia()).toBe(false);
});

test("bytes came, then the share fell or hold-view refused a piece (a network error): « Lecture impossible », not « ne lit pas ce format »", () => {
  render(<Harness preview={video(15, MP4)} />);
  const el = media()!;
  fireEvent.progress(el);
  Object.defineProperty(el, "error", { value: { code: 2 } });
  fireEvent.error(el);
  expect(screen.getByRole("alert").textContent).toBe(NO_ANSWER);
  expect(screen.queryByText(NOT_READ)).toBeNull();
  // the rule, every code
  expect([1, 2, 3, 4, undefined].map((code) => [mediaFailure(code, false), mediaFailure(code, true)])).toEqual([
    ["silent", "silent"],
    ["silent", "silent"],
    ["notRead", "notRead"],
    ["silent", "notRead"],
    ["silent", "notRead"],
  ]);
});

test("bytes came and the WebView could not read them (HEVC in an MKV it said it might read): the card of a format not read", () => {
  const mkv: Content = { kind: "media", mime: "video/mp4", video: true };
  const { rerender } = render(<Harness preview={video(13, mkv, "concert-noel.mkv")} />);
  fireEvent.progress(media()!);
  fireEvent.error(media()!);
  expect(media()).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(document.querySelector(".l8-screen.is-none")!.textContent).toBe("MKV · HEVC");
  expect(screen.getByText(NOT_READ)).toBeTruthy();
  // the next file is tried again
  rerender(<Harness preview={video(14, MP4)} />);
  expect(media()!.getAttribute("src")).toBe("http://hold-view.localhost/14/media");
});

test("the label of a format not read: the extension and the codec's first word", () => {
  expect(formatLabel("concert-noel.mkv", VIDEO_FACTS)).toBe("MKV · HEVC");
  expect(formatLabel("vieux.wma", [["Son", "WMA, stéréo"]])).toBe("WMA · WMA");
  expect(formatLabel("film.avi", [])).toBe("AVI");
  expect(formatLabel("sans", [])).toBeNull();
});

test("the quick view: the sentence of a format not read comes under the facts, as in the mockup", () => {
  render(<PreviewPane preview={video(12, MKV, "concert-noel.mkv")} />);
  const facts = document.querySelector(".hold-facts")!;
  const note = screen.getByText(NOT_READ);
  expect(facts.compareDocumentPosition(note) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(document.querySelectorAll(".hold-view-note")).toHaveLength(1);
});
