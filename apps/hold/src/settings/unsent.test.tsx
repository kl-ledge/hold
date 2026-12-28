// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { QuestionView, UnsentView } from "../lib/snapshot";

const calls: unknown[][] = [];
const record =
  (name: string) =>
  (...args: unknown[]) => (calls.push([name, ...args]), Promise.resolve());
vi.mock("../lib/ipc", () => ({
  unsentSend: record("send"),
  unsentOpen: record("open"),
  unsentOpenFolder: record("openFolder"),
  unsentAbandon: record("abandon"),
  answerUnsentAbandon: record("answer"),
}));

const { UnsentSection, modifiedText, serverOf, UNSENT_FOOT } = await import("./unsent");

afterEach(() => {
  cleanup();
  calls.length = 0;
});

const L = "%LOCALAPPDATA%\\Hold\\Édition\\";
const edition = (more: Partial<Extract<UnsentView, { kind: "edition" }>> = {}): UnsentView => ({
  kind: "edition",
  id: "u1",
  file: "nginx.conf",
  modified: "26/12/2026 09:41",
  to: "sftp://vps-prod/etc/nginx/nginx.conf",
  copy: `${L}e7f2\\nginx.conf`,
  maybeSent: false,
  sending: false,
  connectionGone: false,
  copyMissing: false,
  text: "",
  ...more,
});
const orphan: UnsentView = {
  kind: "orphan",
  id: "u3",
  folder: `${L}5b0d`,
  files: ["rapport-trimestriel-2026-T4.xlsx · modifié le 24/12/2026 à 17:03", "notes.txt · modifié le 24/12/2026 à 16:40"],
  more: null,
  text: "",
};

/** The card of `name`. */
const card = (name: string) => screen.getByText(name).closest<HTMLElement>(".hold-f4-card")!;
/** Its buttons, left to right, `!` before a greyed one. */
const buttons = (name: string) =>
  within(card(name))
    .getAllByRole("button")
    .map((b) => `${(b as HTMLButtonElement).disabled ? "!" : ""}${b.textContent}`);

test("the line next to the name and the server of « Renvoi à … » (rubriques-f4, non-renvoyes-etats 1)", () => {
  expect(modifiedText("10:12")).toBe("modifié à 10:12");
  expect(modifiedText("26/12/2026 09:41")).toBe("modifié le 26/12/2026 à 09:41");
  expect(serverOf("sftp://vps-prod/etc/nginx/nginx.conf")).toBe("vps-prod");
  expect(serverOf("sftp://deploy@vps-staging.exemple.fr/srv/app/deploy.yml")).toBe("vps-staging.exemple.fr");
  expect(serverOf("/srv/app/deploy.yml")).toBe("/srv/app/deploy.yml");
  expect(UNSENT_FOOT).toBe(
    "↑ ↓ choisit · Entrée renvoie, ou ouvre la copie si la connexion a disparu, ou le dossier si la copie manque · Suppr abandonne, ou supprime le dossier",
  );
});

test("the scene non-renvoyees: two editions and a folder without a journal, the first chosen, their buttons", () => {
  render(
    <UnsentSection
      locked={false}
      items={[
        edition({ maybeSent: true }),
        edition({ id: "u2", file: "deploy.yml", modified: "10:12", to: "sftp://vps-staging/srv/app/deploy.yml", copy: `${L}91ac\\deploy.yml` }),
        orphan,
      ]}
    />,
  );
  expect(screen.getByRole("list", { name: "Modifications non renvoyées" })).toBeTruthy();
  expect(card("nginx.conf").getAttribute("aria-current")).toBe("true");
  expect(card("deploy.yml").getAttribute("aria-current")).toBeNull();
  expect(within(card("nginx.conf")).getByText("modifié le 26/12/2026 à 09:41")).toBeTruthy();
  expect(within(card("deploy.yml")).getByText("modifié à 10:12")).toBeTruthy();
  expect(within(card("nginx.conf")).getByText("Le renvoi a peut-être eu lieu : Hold compare avec le serveur avant de renvoyer.")).toBeTruthy();
  expect(within(card("deploy.yml")).queryByText(/Le renvoi a peut-être/)).toBeNull();
  expect(buttons("nginx.conf")).toEqual(["Abandonner…", "Ouvrir la copie", "Renvoyer…"]);
  expect(buttons("Copie d’édition sans journal")).toEqual(["Supprimer le dossier…", "Ouvrir le dossier"]);
  const folder = card("Copie d’édition sans journal");
  expect(within(folder).getByText("Hold ne sait pas vers quel serveur la renvoyer")).toBeTruthy();
  expect(within(folder).getByText("Fichiers")).toBeTruthy();
  expect(within(folder).getByText("notes.txt · modifié le 24/12/2026 à 16:40")).toBeTruthy();
  expect(folder.querySelector(".hold-f4-icon")?.hasAttribute("data-warn")).toBe(true);
  expect(card("nginx.conf").querySelector(".hold-f4-icon")?.hasAttribute("data-warn")).toBe(false);

  fireEvent.click(within(card("deploy.yml")).getByRole("button", { name: "Renvoyer…" }));
  fireEvent.click(within(card("nginx.conf")).getByRole("button", { name: "Ouvrir la copie" }));
  fireEvent.click(within(card("nginx.conf")).getByRole("button", { name: "Abandonner…" }));
  fireEvent.click(within(folder).getByRole("button", { name: "Ouvrir le dossier" }));
  fireEvent.click(within(folder).getByRole("button", { name: "Supprimer le dossier…" }));
  expect(calls).toEqual([
    ["send", "u2"],
    ["open", "u1"],
    ["abandon", "u1"],
    ["open", "u3"],
    ["abandon", "u3"],
  ]);
});

test("↑ ↓ choose, Entrée sends or opens the folder, Suppr abandons or deletes the folder", () => {
  render(<UnsentSection locked={false} items={[edition(), orphan]} />);
  const first = card("nginx.conf");
  act(() => first.focus());
  fireEvent.keyDown(first, { key: "Enter" });
  fireEvent.keyDown(first, { key: "ArrowDown" });
  const folder = card("Copie d’édition sans journal");
  expect(folder.getAttribute("aria-current")).toBe("true");
  expect(document.activeElement).toBe(folder);
  fireEvent.keyDown(folder, { key: "ArrowDown" });
  expect(folder.getAttribute("aria-current")).toBe("true");
  fireEvent.keyDown(folder, { key: "Enter" });
  fireEvent.keyDown(folder, { key: "Delete" });
  fireEvent.keyDown(folder, { key: "ArrowUp" });
  expect(card("nginx.conf").getAttribute("aria-current")).toBe("true");
  fireEvent.keyDown(card("nginx.conf"), { key: "Delete" });
  expect(calls).toEqual([
    ["send", "u1"],
    ["open", "u3"],
    ["abandon", "u3"],
    ["abandon", "u1"],
  ]);
});

test("non-renvoyes-etats 1: while it goes back, « Renvoi à vps-prod… », Abandonner and Renvoyer greyed, Entrée and Suppr do nothing", () => {
  render(<UnsentSection locked={false} items={[edition({ sending: true, maybeSent: true })]} />);
  expect(buttons("nginx.conf")).toEqual(["!Abandonner…", "Ouvrir la copie", "!Renvoyer…"]);
  const say = within(card("nginx.conf")).getByText("Renvoi à vps-prod…");
  expect(say.hasAttribute("data-busy")).toBe(true);
  expect(within(card("nginx.conf")).queryByText(/Le renvoi a peut-être/)).toBeNull();
  fireEvent.keyDown(card("nginx.conf"), { key: "Enter" });
  fireEvent.keyDown(card("nginx.conf"), { key: "Delete" });
  fireEvent.click(within(card("nginx.conf")).getByRole("button", { name: "Ouvrir la copie" }));
  expect(calls).toEqual([["open", "u1"]]);
});

test("non-renvoyes-etats 2: its connection deleted, the coral line, no « Renvoyer… », Entrée opens the copy", () => {
  render(
    <UnsentSection locked={false} items={[edition({ connectionGone: true, to: "/srv/app/.github/workflows/deploy.yml", file: "deploy.yml" })]} />,
  );
  const c = card("deploy.yml");
  expect(within(c).getByText("/srv/app/.github/workflows/deploy.yml")).toBeTruthy();
  const line = within(c).getByText("Sa connexion a été supprimée : Hold ne sait plus vers quel serveur le renvoyer.");
  expect(line.hasAttribute("data-warn")).toBe(true);
  expect(c.querySelector(".hold-f4-icon")?.hasAttribute("data-warn")).toBe(true);
  expect(buttons("deploy.yml")).toEqual(["Abandonner…", "Ouvrir le dossier", "Ouvrir la copie"]);
  fireEvent.keyDown(c, { key: "Enter" });
  fireEvent.click(within(c).getByRole("button", { name: "Ouvrir le dossier" }));
  fireEvent.keyDown(c, { key: "Delete" });
  expect(calls).toEqual([
    ["open", "u1"],
    ["openFolder", "u1"],
    ["abandon", "u1"],
  ]);
});

test("non-renvoyes-etats 3: the copy missing, « · absente », the coral line, Entrée opens the folder", () => {
  render(<UnsentSection locked={false} items={[edition({ copyMissing: true, file: "site.conf", copy: `${L}3c7e\\site.conf` })]} />);
  const c = card("site.conf");
  expect(within(c).getByText(`${L}3c7e\\site.conf · absente`)).toBeTruthy();
  expect(within(c).getByText("La copie n’est plus dans son dossier : il n’y a rien à renvoyer.").hasAttribute("data-warn")).toBe(true);
  expect(buttons("site.conf")).toEqual(["Supprimer le dossier…", "Ouvrir le dossier"]);
  fireEvent.keyDown(c, { key: "Enter" });
  fireEvent.keyDown(c, { key: "Delete" });
  expect(calls).toEqual([
    ["openFolder", "u1"],
    ["abandon", "u1"],
  ]);
});

test("the scene non-renvoyees-vide, and a section greyed while settings.json does not read", () => {
  const { rerender } = render(<UnsentSection locked={false} items={[]} />);
  expect(screen.getByText("Aucune modification non renvoyée.")).toBeTruthy();
  expect(screen.getByText("Un fichier modifié par F4 que Hold n’a pas pu renvoyer apparaîtra ici.")).toBeTruthy();
  expect(screen.queryByRole("list")).toBeNull();
  rerender(<UnsentSection locked items={[edition()]} />);
  expect(buttons("nginx.conf")).toEqual(["!Abandonner…", "!Ouvrir la copie", "!Renvoyer…"]);
  fireEvent.keyDown(card("nginx.conf"), { key: "Enter" });
  expect(calls).toEqual([]);
});

test("« Abandonner… »'s question over the section: the address in Geist Mono, « Annuler » has the keyboard, answered once", () => {
  const question: QuestionView = {
    kind: "unsentAbandon",
    id: "u1",
    title: "Abandonner les modifications de nginx.conf ?",
    text: "La copie modifiée va à la corbeille ; sftp://vps-prod/etc/nginx/nginx.conf ne change pas.",
    mono: "sftp://vps-prod/etc/nginx/nginx.conf",
    confirm: "Abandonner",
  };
  const { rerender } = render(<UnsentSection locked={false} items={[edition()]} question={question} />);
  const dialog = screen.getByRole("alertdialog", { name: "Abandonner les modifications de nginx.conf ?" });
  expect(within(dialog).getByText("sftp://vps-prod/etc/nginx/nginx.conf").className).toBe("hold-modal-address");
  expect(document.activeElement?.textContent).toBe("Annuler");
  expect(within(dialog).getByRole("button", { name: "Abandonner" }).className).toContain("is-danger");
  fireEvent.keyDown(dialog, { key: "Escape" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Abandonner" }));
  expect(calls).toEqual([["answer", "u1", false]]);
  // a folder: « Supprimer », and no address
  rerender(
    <UnsentSection
      locked={false}
      items={[orphan]}
      question={{ ...question, id: "u3", title: "Supprimer ce dossier d'édition ?", text: "Il va à la corbeille.", mono: null, confirm: "Supprimer" }}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Supprimer" }));
  expect(calls).toEqual([
    ["answer", "u1", false],
    ["answer", "u3", true],
  ]);
  // another question is not this section's
  rerender(<UnsentSection locked={false} items={[orphan]} question={{ kind: "room", op: 1, text: "Pas assez de place." }} />);
  expect(screen.queryByRole("alertdialog")).toBeNull();
});
