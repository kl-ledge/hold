// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { WhatsNewNotes } from "../lib/snapshot";

const clipOf = vi.fn();
vi.mock("../lib/whatsNewClips", () => ({ clipOf: (...args: unknown[]) => clipOf(...args) as unknown }));
const { WhatsNew } = await import("./WhatsNew");

const LATEST: WhatsNewNotes = {
  version: "0.13.0",
  features: [
    { id: "comparer", seconds: 13, title: "Comparer avec un serveur", text: "Rien n’est écrit sur le serveur." },
    { id: "bastion", seconds: 20, title: "Un serveur derrière un bastion SSH", text: "« Passer par » choisit un bastion." },
  ],
};
const BEFORE: WhatsNewNotes = {
  version: "0.12.0",
  features: [{ id: "raccourcis", seconds: 11, title: "La barre de raccourcis", text: "Vos programmes à un clic." }],
};

const media = HTMLMediaElement.prototype;
/** The videos that play: jsdom plays nothing. */
const running = new Set<HTMLMediaElement>();
const play = vi.fn(function (this: HTMLMediaElement) {
  running.add(this);
  this.dispatchEvent(new Event("play"));
  return Promise.resolve();
});
const pause = vi.fn(function (this: HTMLMediaElement) {
  if (running.delete(this)) this.dispatchEvent(new Event("pause"));
});
const onClose = vi.fn();
const matchMedia = window.matchMedia;

beforeEach(() => {
  clipOf.mockImplementation((version: string, id: string) => ({ video: `/clips/${version}/${id}.webm`, poster: `/clips/${version}/${id}.webp` }));
  vi.spyOn(media, "play").mockImplementation(play);
  vi.spyOn(media, "pause").mockImplementation(pause);
  Object.defineProperty(media, "paused", {
    configurable: true,
    get(this: HTMLMediaElement) {
      return !running.has(this);
    },
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.clearAllMocks();
  running.clear();
  window.matchMedia = matchMedia;
});

type Props = Parameters<typeof WhatsNew>[0];
const show = (more: Partial<Props> = {}) => {
  const page = (now: Partial<Props>) => <WhatsNew notes={[LATEST]} installed="0.13.0" behind={false} onClose={onClose} {...more} {...now} />;
  const { rerender } = render(page({}));
  return (now: Partial<Props>) => rerender(page(now));
};
const dialog = () => screen.getByRole("dialog", { hidden: true });
const video = () => document.querySelector("video")!;
const button = (name: string) => screen.getByRole("button", { name });
/** « Lire » over the picture, while nothing plays. */
const big = () => document.querySelector<HTMLButtonElement>(".hold-news-big");
const press = (key: string, on: Element = dialog(), more: object = {}) => fireEvent.keyDown(on, { key, code: key === " " ? "Space" : key, ...more });
const heading = () => screen.getByRole("heading", { level: 3 }).textContent;
const ended = () => {
  running.delete(video());
  fireEvent.pause(video());
  fireEvent.ended(video());
};

test("one version: its number in the title, how many new things and how long; the first clip plays, muted", () => {
  show();
  expect(screen.getByRole("dialog", { name: "Quoi de neuf dans Hold 0.13.0" })).toBe(document.activeElement);
  expect(screen.getByText("2 nouveautés · 0:33")).toBeTruthy();
  expect(heading()).toBe("Comparer avec un serveur");
  expect(video().getAttribute("src")).toBe("/clips/0.13.0/comparer.webm");
  expect(video().getAttribute("poster")).toBe("/clips/0.13.0/comparer.webp");
  expect(video().muted).toBe(true);
  expect(play).toHaveBeenCalledTimes(1);
  expect(big()).toBeNull();
  expect(screen.queryByText("Hold 0.13.0")).toBeNull();
});

test("several versions: where the person comes from, and the clips under their version", () => {
  show({ notes: [LATEST, BEFORE], from: "0.11.0" });
  expect(screen.getByRole("dialog", { name: "Quoi de neuf dans Hold" })).toBeTruthy();
  expect(screen.getByText("Vous passez de la 0.11.0 à la 0.13.0 · 3 nouveautés · 0:44")).toBeTruthy();
  expect(screen.getByText("Hold 0.13.0")).toBeTruthy();
  // (one list: only its first line is the first child, which the style brings nearer the top)
  expect(screen.getByText("Hold 0.12.0").parentElement).toBe(screen.getByText("Hold 0.13.0").parentElement);
  fireEvent.click(button("3La barre de raccourcis0:11"));
  expect(video().getAttribute("src")).toBe("/clips/0.12.0/raccourcis.webm");
});

test("the version the person goes to is the installed one, the title's the notes'", () => {
  show({ notes: [LATEST, BEFORE], from: "0.11.0", installed: "0.13.1" });
  expect(screen.getByText("Vous passez de la 0.11.0 à la 0.13.1 · 3 nouveautés · 0:44")).toBeTruthy();
  cleanup();
  show({ installed: "0.13.1" });
  expect(screen.getByRole("dialog", { name: "Quoi de neuf dans Hold 0.13.0" })).toBeTruthy();
});

test("a single new thing: no list, and « Fermer »", () => {
  show({ notes: [BEFORE] });
  expect(screen.getByText("Une nouveauté · 0:11")).toBeTruthy();
  expect(document.querySelector(".hold-news-item")).toBeNull();
  expect(screen.queryByRole("button", { name: "Passer" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Terminer" })).toBeNull();
  fireEvent.click(button("Fermer"));
  expect(onClose.mock.calls).toEqual([[true]]);
});

test("the end of a clip starts the next one and ticks the one left; the end of the last does nothing", () => {
  show();
  ended();
  expect(heading()).toBe("Un serveur derrière un bastion SSH");
  expect(play).toHaveBeenCalledTimes(2);
  expect(button("✓Comparer avec un serveur0:13")).toBeTruthy();
  expect(button("2Un serveur derrière un bastion SSH0:20").getAttribute("aria-current")).toBe("true");
  ended();
  expect(heading()).toBe("Un serveur derrière un bastion SSH");
  expect(play).toHaveBeenCalledTimes(2);
  expect(onClose).not.toHaveBeenCalled();
  expect(big()?.getAttribute("aria-label")).toBe("Lire");
});

test("the buttons: « Précédente » but on the first, « Passer » and « Suivante » but on the last, « Terminer » there", () => {
  show();
  expect(screen.queryByRole("button", { name: "Précédente" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Terminer" })).toBeNull();
  expect(button("Passer")).toBeTruthy();
  fireEvent.click(button("Suivante"));
  expect(screen.queryByRole("button", { name: "Suivante" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Passer" })).toBeNull();
  expect(button("Terminer")).toBeTruthy();
  fireEvent.click(button("Précédente"));
  expect(heading()).toBe("Comparer avec un serveur");
  // (its button is gone: the keyboard stays in the page)
  expect(dialog().contains(document.activeElement)).toBe(true);
});

test.each([true, false])("every way of closing says whether the box is checked (%s)", (keep) => {
  show();
  const box = screen.getByRole<HTMLInputElement>("checkbox", { name: "Ne plus afficher pour cette version" });
  expect(box.checked).toBe(true);
  if (!keep) fireEvent.click(box);
  fireEvent.click(button("Passer"));
  fireEvent.click(button("Fermer (Échap)"));
  press("Escape");
  fireEvent.click(button("Suivante"));
  fireEvent.click(button("Terminer"));
  expect(onClose.mock.calls).toEqual([[keep], [keep], [keep], [keep]]);
});

test("the second press of a double click on « Suivante » does not close the page from « Terminer »", () => {
  show();
  fireEvent.click(button("Suivante"), { detail: 1 });
  fireEvent.click(button("Terminer"), { detail: 2 });
  expect(onClose).not.toHaveBeenCalled();
});

test("← and → change clips, Espace plays and pauses, Échap closes", () => {
  show();
  press("ArrowLeft");
  expect(heading()).toBe("Comparer avec un serveur");
  press("ArrowRight");
  expect(heading()).toBe("Un serveur derrière un bastion SSH");
  press("ArrowRight");
  expect(heading()).toBe("Un serveur derrière un bastion SSH");
  press("ArrowLeft");
  expect(heading()).toBe("Comparer avec un serveur");
  expect(press(" ")).toBe(false);
  expect(video().paused).toBe(true);
  expect(big()?.getAttribute("aria-label")).toBe("Lire");
  press(" ");
  expect(video().paused).toBe(false);
  // (a key held since before, or with a modifier, is not one of the page's; the WebView gets none either)
  press("Escape", dialog(), { repeat: true });
  expect(press("ArrowRight", dialog(), { altKey: true })).toBe(false);
  expect(press("F5")).toBe(false);
  expect(press("r", dialog(), { ctrlKey: true })).toBe(false);
  expect(heading()).toBe("Comparer avec un serveur");
  expect(onClose).not.toHaveBeenCalled();
  press("Escape");
  expect(onClose.mock.calls).toEqual([[true]]);
});

test("Espace on « Suivante » is the button's: one clip further, and it plays", () => {
  show({ notes: [LATEST, BEFORE] });
  const next = button("Suivante");
  next.focus();
  // (the browser's click comes with the key let go)
  expect(press(" ", next)).toBe(true);
  fireEvent.click(next);
  expect(heading()).toBe("Un serveur derrière un bastion SSH");
  expect(video().paused).toBe(false);
  expect(document.activeElement).toBe(next);
});

test("↑ ↓ PgUp PgDn scroll the page from itself, the header and the footer, held down too; in the body they are left to the WebView", () => {
  show();
  const body = document.querySelector<HTMLElement>(".hold-news-body")!;
  expect(press("PageDown")).toBe(false);
  const page = body.scrollTop;
  expect(press("ArrowDown", dialog(), { repeat: true })).toBe(false);
  const line = body.scrollTop - page;
  expect(line).toBeGreaterThan(0);
  expect(page).toBeGreaterThan(line);
  press("ArrowUp");
  expect(body.scrollTop).toBe(page);
  press("PageUp");
  expect(body.scrollTop).toBe(0);
  // (the header's and the footer's controls have nothing to scroll: the WebView would do nothing there)
  for (const on of [button("Fermer (Échap)"), screen.getByRole("checkbox"), button("Passer"), button("Suivante")]) {
    body.scrollTop = 0;
    expect(press("PageDown", on)).toBe(false);
    expect(body.scrollTop).toBe(page);
  }
  // (a button in the body: the WebView scrolls it)
  body.scrollTop = 0;
  for (const on of [button("Mettre en pause"), button("2Un serveur derrière un bastion SSH0:20")]) {
    expect(press("ArrowDown", on)).toBe(true);
    expect(body.scrollTop).toBe(0);
  }
  // (their own keys stay theirs)
  expect(press(" ", screen.getByRole("checkbox"))).toBe(true);
  expect(press("Enter", button("Passer"))).toBe(true);
});

test("the play button says what it does; the bar is not read out, the time says it", () => {
  show();
  expect(button("Mettre en pause").title).toBe("Mettre en pause (Espace)");
  fireEvent.click(button("Mettre en pause"));
  expect(document.querySelector<HTMLElement>(".hold-news-play")!.title).toBe("Lire (Espace)");
  expect(document.querySelector(".hold-news-play")!.getAttribute("aria-label")).toBe("Lire");
  expect(document.querySelector(".hold-news-track")!.getAttribute("aria-hidden")).toBe("true");
});

test("Tab goes round the page", () => {
  show();
  const close = button("Fermer (Échap)");
  const next = button("Suivante");
  next.focus();
  press("Tab", next);
  expect(document.activeElement).toBe(close);
  press("Tab", close, { shiftKey: true });
  expect(document.activeElement).toBe(next);
});

test("the bar and the clock: the notes' length, then the video's own; a click goes there", () => {
  show();
  expect(screen.getByText("0:00 / 0:13")).toBeTruthy();
  Object.defineProperty(video(), "duration", { configurable: true, value: 16 });
  fireEvent.durationChange(video());
  expect(screen.getByText("0:00 / 0:16")).toBeTruthy();
  const track = document.querySelector<HTMLElement>(".hold-news-track")!;
  track.getBoundingClientRect = () => ({ left: 100, width: 400 }) as DOMRect;
  fireEvent.click(track, { clientX: 200 });
  expect(video().currentTime).toBe(4);
  expect(screen.getByText("0:04 / 0:16")).toBeTruthy();
  expect(track.querySelector("i")!.style.width).toBe("25%");
});

test("without animations nothing starts by itself: the still picture and « Lire »", () => {
  window.matchMedia = ((query: string) => ({ matches: query === "(prefers-reduced-motion: reduce)" })) as typeof window.matchMedia;
  show();
  expect(play).not.toHaveBeenCalled();
  press("ArrowRight");
  expect(play).not.toHaveBeenCalled();
  const start = big()!;
  start.focus();
  fireEvent.click(start);
  expect(play).toHaveBeenCalledTimes(1);
  // (« Lire » is gone: the keyboard stays in the page)
  expect(big()).toBeNull();
  expect(document.activeElement).toBe(dialog());
});

test("a clip the WebView refuses to start shows « Lire »", async () => {
  play.mockImplementationOnce(() => Promise.reject(new Error("refused")));
  show();
  await waitFor(() => expect(big()).not.toBeNull());
});

test.each([
  ["its error", () => void fireEvent.error(video())],
  ["no clip in this Hold", null],
])("a video that cannot be read (%s): the message, the text and the way on, and no next clip by itself", (_, fail) => {
  if (!fail) clipOf.mockReturnValue({});
  show();
  fail?.();
  expect(screen.getByText("La vidéo ne se lit pas")).toBeTruthy();
  expect(screen.getByText("Le texte ci-dessous dit l’essentiel.")).toBeTruthy();
  expect(screen.getByText("0:00 / 0:00")).toBeTruthy();
  expect(document.querySelector("video")).toBeNull();
  expect((button("Lire") as HTMLButtonElement).disabled).toBe(true);
  expect(heading()).toBe("Comparer avec un serveur");
  press(" ");
  press("ArrowRight");
  expect(heading()).toBe("Un serveur derrière un bastion SSH");
});

test("behind a question: paused, inert, no key taken; then it plays on and has the focus back", () => {
  const now = show();
  expect(video().paused).toBe(false);
  now({ behind: true });
  expect(pause).toHaveBeenCalled();
  expect(video().paused).toBe(true);
  expect(dialog().hasAttribute("inert")).toBe(true);
  press("Escape");
  press("ArrowRight");
  press(" ");
  expect(onClose).not.toHaveBeenCalled();
  expect(video().paused).toBe(true);
  expect(video().getAttribute("src")).toContain("comparer");
  act(() => (document.activeElement as HTMLElement).blur());
  now({ behind: false });
  expect(dialog().hasAttribute("inert")).toBe(false);
  expect(video().paused).toBe(false);
  expect(document.activeElement).toBe(dialog());
});

test("a clip the person paused stays paused once the question is gone", () => {
  const now = show();
  press(" ");
  now({ behind: true });
  now({ behind: false });
  expect(video().paused).toBe(true);
  expect(play).toHaveBeenCalledTimes(1);
});

test("opened behind a question, it waits: nothing plays and the focus is left alone", () => {
  const now = show({ behind: true });
  expect(play).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(document.body);
  now({ behind: false });
  expect(play).toHaveBeenCalledTimes(1);
});

test("opened again by hand: no box", () => {
  show({ again: true });
  expect(screen.queryByRole("checkbox")).toBeNull();
  press("Escape");
  expect(onClose.mock.calls).toEqual([[true]]);
});
