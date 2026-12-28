// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CutCard, OpCard, OpsView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { CopiesWindow } = await import("./CopiesWindow");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const running: OpCard = {
  id: 1,
  title: "1 248 fichiers → E:\\Sauvegarde",
  state: "running",
  percent: 62,
  status: "62 %",
  detail: "184 Mo/s · encore 0:41",
  errors: [],
  close: false,
  end: null,
  actions: [],
};
const waiting: OpCard[] = [
  {
    id: 2,
    title: "Déplacer 3 éléments → D:\\Archives",
    state: "waiting",
    percent: 0,
    status: "en attente",
    detail: "après la copie en cours",
    errors: [],
    close: false,
    end: null,
    actions: [],
  },
  {
    id: 3,
    title: "3 dossiers → Z:\\Partage famille",
    state: "waiting",
    percent: 0,
    status: "en attente",
    detail: "réseau, une copie à la fois",
    errors: [],
    close: false,
    end: null,
    actions: [],
  },
];

/** The ops of the snapshot, open, with `more` over them. */
function ops(more: Partial<OpsView> = {}): OpsView {
  return {
    window: "open",
    header: "Copies · 1 sur 3",
    cards: [running],
    waiting,
    waitingButton: "File d'attente (2)",
    cut: [],
    cutNote: null,
    indicator: null,
    question: null,
    canUndo: false,
    canRedo: false,
    ...more,
  };
}

test("the header, a card: title, percent, bar, detail in Geist Mono, Pause and Annuler", () => {
  render(<CopiesWindow ops={ops()} />);
  const win = screen.getByRole("dialog", { name: "Copies en cours" });
  expect(win.getAttribute("aria-modal")).toBe("false");
  expect(win.textContent).toContain("Copies · 1 sur 3");
  const card = within(win).getByRole("group", { name: "1 248 fichiers → E:\\Sauvegarde" });
  expect(card.textContent).toContain("62 %");
  expect(card.querySelector(".hold-copy-detail")?.textContent).toBe("184 Mo/s · encore 0:41");
  const bar = within(card).getByRole("progressbar");
  expect(bar.getAttribute("aria-valuenow")).toBe("62");
  expect((bar.firstElementChild as HTMLElement).style.width).toBe("62%");
  expect(
    within(card)
      .getAllByRole("button")
      .map((b) => b.textContent),
  ).toEqual(["Pause", "Annuler"]);
  fireEvent.click(within(card).getByRole("button", { name: "Pause" }));
  expect(invoke).toHaveBeenLastCalledWith("op_pause", { id: 1 });
  fireEvent.click(within(card).getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenLastCalledWith("op_cancel", { id: 1 });
});

test("the window does not take the keyboard by itself", () => {
  render(<CopiesWindow ops={ops()} />);
  expect(document.activeElement).toBe(document.body);
});

test("paused, « Reprendre »", () => {
  render(<CopiesWindow ops={ops({ cards: [{ ...running, state: "paused", detail: "en pause" }] })} />);
  fireEvent.click(screen.getByRole("button", { name: "Reprendre" }));
  expect(invoke).toHaveBeenLastCalledWith("op_resume", { id: 1 });
});

test("« File d'attente (2) » unfolds the waiting cards, each with « Annuler »", () => {
  render(<CopiesWindow ops={ops()} />);
  expect(screen.queryByRole("group", { name: "3 dossiers → Z:\\Partage famille" })).toBeNull();
  const unfold = screen.getByRole("button", { name: "File d'attente (2)" });
  expect(unfold.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(unfold);
  expect(unfold.getAttribute("aria-expanded")).toBe("true");
  const card = screen.getByRole("group", { name: "3 dossiers → Z:\\Partage famille" });
  expect(card.textContent).toContain("en attente");
  expect(card.querySelector(".hold-copy-detail")?.textContent).toBe("réseau, une copie à la fois");
  expect(card.querySelector(".hold-copy-bar")?.className).toContain("is-waiting");
  fireEvent.click(within(card).getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenLastCalledWith("op_cancel", { id: 3 });
});

test("a card in error: « erreurs » in coral, « Détails » unfolds the list, « Fermer » takes it away", () => {
  const failed: OpCard = {
    ...running,
    state: "errors",
    status: "erreurs",
    detail: "3 éléments non copiés",
    close: true,
    end: null,
    actions: [],
    errors: [
      { name: "a.txt", message: "Accès refusé.", check: null },
      { name: "b.txt", message: "Le fichier est utilisé par un autre processus.", check: null },
    ],
  };
  render(<CopiesWindow ops={ops({ cards: [failed], waiting: [], waitingButton: null })} />);
  const card = screen.getByRole("group", { name: failed.title });
  expect(card.querySelector(".hold-copy-status")?.className).toContain("is-error");
  expect(within(card).queryByRole("list")).toBeNull();
  fireEvent.click(within(card).getByRole("button", { name: "Détails" }));
  const list = within(card).getByRole("list");
  expect(list.textContent).toContain("a.txt");
  expect(list.textContent).toContain("Le fichier est utilisé par un autre processus.");
  fireEvent.click(within(card).getByRole("button", { name: "Fermer" }));
  expect(invoke).toHaveBeenLastCalledWith("op_dismiss", { id: 1 });
});

test("a card done has no button", () => {
  render(
    <CopiesWindow
      ops={ops({
        cards: [{ ...running, state: "done", percent: 100, status: "fini", detail: "Copié : 1 248 fichiers → E:\\Sauvegarde" }],
        waiting: [],
        waitingButton: null,
      })}
    />,
  );
  const card = screen.getByRole("group", { name: running.title });
  expect(within(card).queryAllByRole("button")).toEqual([]);
  expect(card.textContent).toContain("fini");
});

test("a copy with a server: its end line under the detail, its buttons left of « Fermer », in Rust's order", () => {
  render(
    <CopiesWindow
      ops={ops({
        cards: [
          {
            ...running,
            state: "done",
            percent: 100,
            status: "vérifié",
            detail: "Déplacé : 3 éléments → sftp://vps-prod/var/www",
            close: true,
            end: "Copie faite. Les 3 sources et les 2 anciens remplacés sont gardés sur vps-prod. · 1 fichier repris depuis le début",
            actions: [
              { kind: "sources", label: "Supprimer les sources sur vps-prod…" },
              { kind: "olds", label: "Supprimer les 2 anciens…" },
            ],
          },
        ],
        waiting: [],
        waitingButton: null,
      })}
    />,
  );
  const card = screen.getByRole("group", { name: running.title });
  expect(card.querySelector(".hold-copy-end")?.textContent).toBe(
    "Copie faite. Les 3 sources et les 2 anciens remplacés sont gardés sur vps-prod. · 1 fichier repris depuis le début",
  );
  expect(card.querySelector(".hold-copy-detail")?.nextElementSibling?.className).toBe("hold-copy-end");
  expect(
    within(card)
      .getAllByRole("button")
      .map((b) => b.textContent),
  ).toEqual(["Supprimer les sources sur vps-prod…", "Supprimer les 2 anciens…", "Fermer"]);
  fireEvent.click(within(card).getByRole("button", { name: "Supprimer les 2 anciens…" }));
  expect(invoke).toHaveBeenCalledWith("op_delete_kept", { op: running.id, kind: "olds" });
});

test("Réduire tucks it into the title bar; Échap too, and gives the keyboard back", () => {
  render(<CopiesWindow ops={ops()} />);
  const tuck = screen.getByRole("button", { name: "Réduire dans la barre de titre" });
  expect(tuck.title).toBe("Réduire dans la barre de titre");
  fireEvent.click(tuck);
  expect(invoke).toHaveBeenLastCalledWith("ops_window", { window: "minimized" });
  const pause = screen.getByRole("button", { name: "Pause" });
  pause.focus();
  fireEvent.keyDown(pause, { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenCalledTimes(2);
  expect(document.activeElement).not.toBe(pause);
});

test("closed or tucked away, nothing shows", () => {
  const { container, rerender } = render(<CopiesWindow ops={ops({ window: "minimized" })} />);
  expect(container.innerHTML).toBe("");
  rerender(<CopiesWindow ops={ops({ window: "closed", cards: [], waiting: [], waitingButton: null })} />);
  expect(container.innerHTML).toBe("");
});

test("a test that found nothing wrong stays, with « Fermer » alone", () => {
  const tested: OpCard = {
    ...running,
    title: "Tester photos.zip",
    state: "done",
    percent: 100,
    status: "fini",
    detail: "Archive en bon état : 1 204 fichiers",
    close: true,
    end: null,
    actions: [],
  };
  render(<CopiesWindow ops={ops({ cards: [tested], waiting: [], waitingButton: null })} />);
  const card = screen.getByRole("group", { name: "Tester photos.zip" });
  expect(
    within(card)
      .getAllByRole("button")
      .map((b) => b.textContent),
  ).toEqual(["Fermer"]);
  fireEvent.click(within(card).getByRole("button", { name: "Fermer" }));
  expect(invoke).toHaveBeenLastCalledWith("op_dismiss", { id: 1 });
});

test("a test that found damaged files names them under « Détails »", () => {
  const tested: OpCard = {
    ...running,
    title: "Tester photos.zip",
    state: "errors",
    percent: 100,
    status: "erreurs",
    detail: "2 fichiers abîmés",
    close: true,
    end: null,
    actions: [],
    errors: [
      { name: "photos\\a.jpg", message: "Ce fichier est abîmé dans l'archive.", check: null },
      { name: "photos\\b.jpg", message: "Ce fichier est abîmé dans l'archive.", check: null },
    ],
  };
  render(<CopiesWindow ops={ops({ cards: [tested], waiting: [], waitingButton: null })} />);
  const card = screen.getByRole("group", { name: "Tester photos.zip" });
  expect(card.textContent).toContain("2 fichiers abîmés");
  const buttons = within(card).getAllByRole("button");
  expect(buttons.map((b) => b.textContent)).toEqual(["Détails", "Fermer"]);
  fireEvent.click(buttons[0]!);
  const lines = within(card).getAllByRole("listitem");
  expect(lines.map((l) => l.querySelector(".hold-copy-error-name")?.textContent)).toEqual(["photos\\a.jpg", "photos\\b.jpg"]);
});

test("a failure without a name is a whole sentence: the message alone (recette 5.14)", () => {
  const refused: OpCard = {
    ...running,
    title: "Supprimer photos",
    state: "errors",
    percent: 100,
    status: "erreurs",
    detail: "Rien n'est supprimé",
    close: true,
    end: null,
    actions: [],
    errors: [{ name: "", message: "Une partie de photos/ ne peut pas être lue : rien n'est supprimé.", check: null }],
  };
  render(<CopiesWindow ops={ops({ cards: [refused], waiting: [], waitingButton: null })} />);
  const card = screen.getByRole("group", { name: "Supprimer photos" });
  fireEvent.click(within(card).getByRole("button", { name: "Détails" }));
  const [line] = within(card).getAllByRole("listitem");
  expect(line!.textContent).toBe("Une partie de photos/ ne peut pas être lue : rien n'est supprimé.");
  expect(line!.querySelector(".hold-copy-error-name")).toBeNull();
});

// ---- Lot 8: the copies Hold stopped in the middle of ----

const NOTE = "Hold s’est arrêté pendant ces copies. Rien n’est perdu : ce qui est copié reste, et rien ne repart sans vous.";
const photos: CutCard = {
  id: 7,
  title: "1 248 fichiers → E:\\Sauvegarde\\Photos",
  status: "coupée",
  percent: 65,
  detail: "812 sur 1 248 fichiers · coupée le 25/12 à 10:58",
  missing: null,
  resumeOff: null,
  refused: null,
};
const archives: CutCard = {
  id: 8,
  title: "Déplacer 3 éléments → F:\\Archives",
  status: "coupée",
  percent: 33,
  detail: "1 sur 3 éléments · coupée le 25/12 à 10:58",
  missing: "F: n’est pas branché : branchez-le pour reprendre.",
  resumeOff: "F: n’est pas branché",
  refused: null,
};
const cutOnly = (cut: CutCard[]) =>
  ops({ header: `Copies coupées · ${cut.length}`, cards: [], waiting: [], waitingButton: null, cut, cutNote: NOTE });

test("the copies cut short: the note, « coupée » in coral, the grey bar, Reprendre and Abandonner, nothing more (decision 26)", () => {
  render(<CopiesWindow ops={cutOnly([photos, archives])} />);
  const win = screen.getByRole("dialog", { name: "Copies coupées" });
  expect(win.textContent).toContain("Copies coupées · 2");
  expect(win.querySelector(".l8-cut-say")?.textContent).toBe(NOTE);
  const card = within(win).getByRole("group", { name: photos.title });
  const status = card.querySelector(".hold-copy-status");
  expect(status?.textContent).toBe("coupée");
  expect(status?.classList.contains("is-error")).toBe(true);
  const bar = within(card).getByRole("progressbar");
  expect(bar.classList.contains("is-waiting")).toBe(true);
  expect(bar.getAttribute("aria-valuenow")).toBe("65");
  expect(card.querySelector(".hold-copy-detail")?.textContent).toBe(photos.detail);
  expect(card.querySelector(".is-missing")).toBeNull();
  expect(
    within(card)
      .getAllByRole("button")
      .map((b) => b.textContent),
  ).toEqual(["Reprendre", "Abandonner"]);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(within(card).getByRole("button", { name: "Reprendre" }));
  expect(invoke).toHaveBeenLastCalledWith("cut_resume", { id: 7 });
  fireEvent.click(within(card).getByRole("button", { name: "Abandonner" }));
  expect(invoke).toHaveBeenLastCalledWith("cut_discard", { id: 7 });
});

test("a missing disk: its coral line, « Reprendre » greyed with Rust's tip and doing nothing, « Abandonner » still works", () => {
  render(<CopiesWindow ops={cutOnly([archives])} />);
  const card = screen.getByRole("group", { name: archives.title });
  expect(card.querySelector(".l8-cut-say.is-missing")?.textContent).toBe("F: n’est pas branché : branchez-le pour reprendre.");
  const resume = within(card).getByRole("button", { name: "Reprendre" });
  expect(resume.getAttribute("aria-disabled")).toBe("true");
  expect(resume.getAttribute("title")).toBe("F: n’est pas branché");
  fireEvent.click(resume);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(within(card).getByRole("button", { name: "Abandonner" }));
  expect(invoke).toHaveBeenLastCalledWith("cut_discard", { id: 8 });
});

test("a card back from a refused « Reprendre » says why, in coral, under its detail (decisions 138 and 140)", () => {
  const why = "E:\\Sauvegarde\\Photos est introuvable : rien n’a été repris, la copie reste coupée.";
  render(<CopiesWindow ops={cutOnly([{ ...photos, refused: why }, archives])} />);
  const card = screen.getByRole("group", { name: photos.title });
  const say = card.querySelector(".l8-cut-say.is-missing");
  expect(say?.textContent).toBe(why);
  expect(say?.previousElementSibling?.classList.contains("hold-copy-detail")).toBe(true);
  expect(within(card).getByRole("button", { name: "Reprendre" }).getAttribute("aria-disabled")).toBeNull();
  const other = screen.getByRole("group", { name: archives.title });
  expect(other.querySelectorAll(".l8-cut-say.is-missing")).toHaveLength(1);
});

test("once one resumed: its ordinary card first (Pause, Annuler), the cut one under it, and the window named for what runs", () => {
  const resumed: OpCard = { ...running, id: 1, title: photos.title, percent: 68, status: "68 %" };
  render(
    <CopiesWindow ops={ops({ header: "Copies coupées · 1", cards: [resumed], waiting: [], waitingButton: null, cut: [archives], cutNote: NOTE })} />,
  );
  const win = screen.getByRole("dialog", { name: "Copies en cours" });
  const groups = within(win).getAllByRole("group");
  expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual([photos.title, archives.title]);
  expect(
    within(groups[0]!)
      .getAllByRole("button")
      .map((b) => b.textContent),
  ).toEqual(["Pause", "Annuler"]);
});

test("without a copy cut short, neither the note nor a cut card", () => {
  render(<CopiesWindow ops={ops()} />);
  const win = screen.getByRole("dialog", { name: "Copies en cours" });
  expect(win.querySelector(".l8-cut-say")).toBeNull();
  expect(within(win).queryAllByText("Abandonner")).toEqual([]);
});
