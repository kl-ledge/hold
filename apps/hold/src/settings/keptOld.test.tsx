// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { KeptOldGroup } from "../lib/snapshot";

const calls: [string, ...unknown[]][] = [];
vi.mock("../lib/ipc", () => ({
  keptOldDelete: (ids: string[]) => (calls.push(["delete", ids]), Promise.resolve()),
  keptOldOpenFolder: (id: string) => (calls.push(["openFolder", id]), Promise.resolve()),
}));

const { KeptOldSection } = await import("./keptOld");

const GROUPS: KeptOldGroup[] = [
  {
    connection: "c1",
    name: "vps-prod",
    connectionGone: false,
    items: [
      { id: "1", name: ".nginx.conf.hold-3f9a-ancien", replaced: "sftp://vps-prod/etc/nginx/nginx.conf", at: "27/12/2026 à 10:31" },
      { id: "2", name: ".nginx.conf.hold-2c71-ancien", replaced: "sftp://vps-prod/etc/nginx/nginx.conf", at: "27/12/2026 à 10:18" },
      { id: "3", name: ".index.html.hold-a04e-ancien", replaced: "sftp://vps-prod/var/www/index.html", at: "26/12/2026 à 18:02" },
    ],
  },
  {
    connection: "c2",
    name: "ftp-photos",
    connectionGone: false,
    items: [{ id: "4", name: ".album.json.hold-77d2-ancien", replaced: "ftps://ftp.exemple.fr/photos/2026/album.json", at: "20/12/2026 à 08:55" }],
  },
];

beforeEach(() => {
  calls.length = 0;
});
afterEach(cleanup);

test("by server, the most recent first; « Supprimer les N anciens… » only on a group of more than one", () => {
  render(<KeptOldSection groups={GROUPS} locked={false} close={() => {}} />);
  const list = screen.getByRole("list", { name: "Anciens fichiers gardés" });
  const cards = within(list).getAllByRole("listitem");
  expect(cards.map((c) => c.querySelector(".hold-f4-name")?.textContent)).toEqual([
    ".nginx.conf.hold-3f9a-ancien",
    ".nginx.conf.hold-2c71-ancien",
    ".index.html.hold-a04e-ancien",
    ".album.json.hold-77d2-ancien",
  ]);
  expect(screen.getByText("3 anciens")).toBeTruthy();
  expect(screen.getByText("1 ancien")).toBeTruthy();
  expect(screen.getAllByRole("button", { name: /^Supprimer les/ }).map((b) => b.textContent)).toEqual(["Supprimer les 3 anciens…"]);
  expect(within(cards[0]!).getByText("Remplaçait")).toBeTruthy();
  expect(within(cards[0]!).getByTitle("sftp://vps-prod/etc/nginx/nginx.conf")).toBeTruthy();
  // the first is chosen
  expect(cards[0]!.getAttribute("aria-current")).toBe("true");
});

test("« Supprimer… », « Supprimer les 3 anciens… » and « Ouvrir le dossier », which closes Paramètres", () => {
  const close = vi.fn();
  render(<KeptOldSection groups={GROUPS} locked={false} close={close} />);
  const cards = screen.getAllByRole("listitem");
  fireEvent.click(within(cards[1]!).getByRole("button", { name: "Supprimer…" }));
  fireEvent.click(screen.getByRole("button", { name: "Supprimer les 3 anciens…" }));
  expect(close).not.toHaveBeenCalled();
  fireEvent.click(within(cards[3]!).getByRole("button", { name: "Ouvrir le dossier" }));
  expect(calls).toEqual([
    ["delete", ["2"]],
    ["delete", ["1", "2", "3"]],
    ["openFolder", "4"],
  ]);
  expect(close).toHaveBeenCalledTimes(1);
});

test("↑ ↓ choose, Suppr deletes the old file chosen, Entrée opens its folder", () => {
  const close = vi.fn();
  render(<KeptOldSection groups={GROUPS} locked={false} close={close} />);
  const list = screen.getByRole("list");
  const cards = screen.getAllByRole("listitem");
  fireEvent.keyDown(cards[0]!, { key: "ArrowDown" });
  fireEvent.keyDown(cards[1]!, { key: "ArrowDown" });
  expect(cards[2]!.getAttribute("aria-current")).toBe("true");
  fireEvent.keyDown(list, { key: "ArrowUp" });
  expect(cards[1]!.getAttribute("aria-current")).toBe("true");
  fireEvent.keyDown(list, { key: "Delete" });
  fireEvent.keyDown(list, { key: "Enter" });
  expect(calls).toEqual([
    ["delete", ["2"]],
    ["openFolder", "2"],
  ]);
  expect(close).toHaveBeenCalledTimes(1);
});

test("empty: its sentence, no list", () => {
  render(<KeptOldSection groups={[]} locked={false} close={() => {}} />);
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.getByText("Aucun ancien fichier gardé.")).toBeTruthy();
  expect(screen.getByText("Les anciens fichiers que Hold garde en remplaçant sur SFTP ou FTP apparaîtront ici.")).toBeTruthy();
});
