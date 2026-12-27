// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { PathLine } = await import("./PathLine");

const tab = fixture.panes[0]!.tab as TabView;
const editing: TabView = { ...tab, editing: true };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("the path's segments lead to their folders, the last in full ink", () => {
  const { container } = render(<PathLine tab={tab} act={() => {}} />);
  expect(container.querySelector(".hold-crumbs")?.textContent).toBe("D:\\Projets\\berth\\*.*");
  fireEvent.click(screen.getByRole("button", { name: "Projets" }));
  expect(invoke).toHaveBeenCalledWith("navigate", { tab: 2, path: "D:\\Projets" });
  expect(screen.getByRole("button", { name: "berth" }).className).toContain("is-last");
  expect(screen.getByRole("button", { name: "Projets" }).title).toBe("Aller à D:\\Projets");
});

test("too long a path gives way at its beginning: the first folders before the next, the last one apart", () => {
  const names = ["D:", "a", "_temp", "gauche", "archive.zip"];
  const crumbs = names.map((name, n) => ({ name, path: n === 0 ? "D:\\" : names.slice(0, n + 1).join("\\") }));
  const { container } = render(<PathLine tab={{ ...tab, crumbs }} act={() => {}} />);
  expect(container.querySelector(".hold-crumbs")?.textContent).toBe("D:\\a\\_temp\\gauche\\archive.zip\\*.*");
  const between = container.querySelector(".hold-crumbs-between") as HTMLElement;
  expect(between.textContent).toBe("a\\_temp\\gauche\\");
  const shrink = [...between.querySelectorAll("button")].map((b) => Number(b.style.flexShrink));
  expect(shrink).toEqual([10000, 100, 1]);
});

test("the keyboard on a folder that went off at the left brings it into view", () => {
  const crumbs = ["D:", "un", "deux", "trois"].map((name) => ({ name, path: name }));
  render(<PathLine tab={{ ...tab, crumbs }} act={() => {}} />);
  const folder = screen.getByRole("button", { name: "un" });
  folder.scrollIntoView = vi.fn();
  folder.focus();
  expect(folder.scrollIntoView).toHaveBeenCalledOnce();
});

test("a share's name gives way to « … », a drive's never", () => {
  const chip = (name: string) => {
    const { container, unmount } = render(<PathLine tab={{ ...tab, crumbs: [{ name, path: name }] }} act={() => {}} />);
    const width = (container.querySelector(".is-root") as HTMLElement).style.minWidth;
    unmount();
    return width;
  };
  expect(chip("D:")).toBe("calc(2ch + 11px)");
  expect(chip("\\\\serveur\\partage")).toBe("calc(6ch + 11px)");
});

test("the drive is the path's first segment, a chip that opens the drives popup", () => {
  const onDrives = vi.fn();
  const { rerender } = render(<PathLine tab={tab} act={() => {}} onDrives={onDrives} />);
  const chip = screen.getByRole("button", { name: "D:" });
  expect(chip.className).toContain("is-root");
  expect(chip.title).toBe("Lecteurs");
  expect(chip.getAttribute("aria-haspopup")).toBe("menu");
  expect(chip.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(chip);
  expect(onDrives).toHaveBeenCalledOnce();
  expect(invoke).not.toHaveBeenCalled();
  rerender(<PathLine tab={tab} act={() => {}} drivesOpen onDrives={onDrives} />);
  expect(screen.getByRole("button", { name: "D:" }).getAttribute("aria-expanded")).toBe("true");
});

test("inside an archive, its label takes the place of the free space", () => {
  const free = (view: TabView) => render(<PathLine tab={view} act={() => {}} />).container.querySelector(".hold-free")?.textContent;
  expect(free(tab)).toBe(tab.free);
  expect(free({ ...tab, free: null, archive: "archive zip, lecture seule" })).toBe("archive zip, lecture seule");
  expect(free({ ...tab, free: null, archive: null })).toBeUndefined();
});

test("a UNC path's chip is the share", () => {
  const unc: TabView = {
    ...tab,
    path: "\\\\nas\\partage\\photos",
    crumbs: [
      { name: "\\\\nas\\partage", path: "\\\\nas\\partage" },
      { name: "photos", path: "\\\\nas\\partage\\photos" },
    ],
  };
  render(<PathLine tab={unc} act={() => {}} />);
  expect(screen.getByRole("button", { name: "\\\\nas\\partage" }).className).toContain("is-root");
});

test("no tooltip or label names a key", () => {
  const { container } = render(<PathLine tab={tab} act={() => {}} />);
  const texts = [...container.querySelectorAll("[title], [aria-label]")].flatMap((e) => [
    e.getAttribute("title") ?? "",
    e.getAttribute("aria-label") ?? "",
  ]);
  expect(texts.filter((t) => /Ctrl|Alt|Maj|F[0-9]|Échap|Entrée|Retour/.test(t))).toEqual([]);
});

test("a click on the empty area right of the segments opens the Ctrl L field", () => {
  const act = vi.fn();
  const { container } = render(<PathLine tab={tab} act={act} />);
  const crumbs = container.querySelector(".hold-crumbs") as HTMLElement;
  // a segment goes to its folder, not to the field
  fireEvent.click(screen.getByRole("button", { name: "Projets" }));
  // nor does a separator between two segments
  fireEvent.click(crumbs.querySelector(".hold-crumb-sep") as HTMLElement);
  expect(act).not.toHaveBeenCalled();
  // the empty area, and the *.* that ends the path
  fireEvent.click(crumbs);
  expect(act).toHaveBeenLastCalledWith("editPath");
  act.mockClear();
  fireEvent.click(crumbs.querySelector(".hold-crumb-tail") as HTMLElement);
  expect(act).toHaveBeenCalledWith("editPath");
});

test("navigation buttons are greyed when they lead nowhere, and act", () => {
  const act = vi.fn();
  render(<PathLine tab={tab} act={act} />);
  expect((screen.getByRole("button", { name: "Précédent" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Dossier parent" }));
  expect(act).toHaveBeenCalledWith("parent");
  fireEvent.click(screen.getByRole("button", { name: "Vue icônes" }));
  expect(act).toHaveBeenCalledWith("viewIcons");
  expect(screen.getByRole("button", { name: "Vue détails" }).getAttribute("aria-pressed")).toBe("true");
});

test("Ctrl L: the path line is a field with the path, all selected", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" }) as HTMLInputElement;
  expect(field.value).toBe("D:\\Projets\\berth");
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, field.value.length]);
  expect(screen.queryByText(/Entrée|Échap/)).toBeNull();
});

test("Enter goes to the path typed", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  fireEvent.change(field, { target: { value: "%APPDATA%\\Hold" } });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("navigate", { tab: 2, path: "%APPDATA%\\Hold" });
});

test("Escape gives the path line back without going anywhere", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  fireEvent.change(field, { target: { value: "C:\\" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(invoke).toHaveBeenCalledWith("cancel_edit", { tab: 2 });
  expect(invoke).not.toHaveBeenCalledWith("navigate", expect.anything());
  invoke.mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenCalledWith("cancel_edit", { tab: 2 });
});

test("leaving the field for another place in the window gives the path line back", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  fireEvent.blur(field);
  expect(invoke).toHaveBeenCalledWith("cancel_edit", { tab: 2 });
});

test("leaving the window keeps the field", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  fireEvent.blur(field);
  expect(invoke).not.toHaveBeenCalled();
});

test("the star comes after Précédent, Suivant and Parent; full on a favourite; it opens the favourites", () => {
  const onFavorites = vi.fn();
  const { container, rerender } = render(<PathLine tab={tab} act={() => {}} onFavorites={onFavorites} />);
  const star = screen.getByRole("button", { name: "Favoris" });
  expect(star.previousElementSibling?.getAttribute("aria-label")).toBe("Navigation");
  expect(star.title).toBe("Favoris");
  expect(star.getAttribute("aria-haspopup")).toBe("menu");
  expect(star.getAttribute("aria-expanded")).toBe("false");
  expect(star.classList.contains("is-favorite")).toBe(true);
  fireEvent.click(star);
  expect(onFavorites).toHaveBeenCalledOnce();
  rerender(<PathLine tab={{ ...tab, favorite: false }} act={() => {}} favoritesOpen onFavorites={onFavorites} />);
  const open = screen.getByRole("button", { name: "Favoris" });
  expect(open.classList.contains("is-favorite")).toBe(false);
  expect(open.classList.contains("is-open")).toBe(true);
  expect(open.getAttribute("aria-expanded")).toBe("true");
  expect(container.querySelectorAll(".hold-star")).toHaveLength(1);
  expect(invoke).not.toHaveBeenCalled();
});

test("a remote folder: the kind's icon and the connection in the chip, `/` between the segments, a dot while lost", () => {
  const remote: TabView = {
    ...tab,
    path: "<sftp c1>/var/www",
    drive: "vps-prod",
    crumbs: [
      { name: "vps-prod", path: "<sftp c1>/" },
      { name: "var", path: "<sftp c1>/var" },
      { name: "www", path: "<sftp c1>/var/www" },
    ],
    free: "sftp",
  };
  const { container, rerender } = render(<PathLine tab={remote} act={() => {}} />);
  expect(container.querySelector(".hold-crumbs")?.textContent).toBe("vps-prod/var/www/*.*");
  const chip = container.querySelector(".hold-crumb.is-root")!;
  expect(chip.getAttribute("title")).toBe("Lecteurs et connexions · vps-prod");
  expect(chip.querySelector(".hold-crumb-kind")).not.toBeNull();
  expect(screen.queryByRole("img", { name: "Connexion perdue" })).toBeNull();
  expect(container.querySelector(".hold-free")?.textContent).toBe("sftp");
  rerender(<PathLine tab={remote} act={() => {}} lost />);
  expect(screen.getByRole("img", { name: "Connexion perdue" })).not.toBeNull();
});
