// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { ConnectionsView, Copied, PaneView, SessionState, SessionView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { Pane } = await import("./Pane");

const pane = fixture.panes[0] as PaneView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue({ generation: pane.tab.generation, start: 0, rows: [] });
});
afterEach(cleanup);

const section = (split: boolean, active: boolean, name = "Volet gauche") =>
  render(
    <Pane pane={pane} name={name} active={active} split={split} act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />,
  ).container.querySelector("section") as HTMLElement;

test("a single pane has no coral edge; in two panes the active one has it", () => {
  expect(section(false, true).classList.contains("is-active")).toBe(false);
  cleanup();
  expect(section(true, true).classList.contains("is-active")).toBe(true);
  cleanup();
  expect(section(true, false).classList.contains("is-active")).toBe(false);
});

test("each pane is named for screen readers; the inactive one says so to the styles", () => {
  const left = section(true, true);
  expect(left.getAttribute("aria-label")).toBe("Volet gauche");
  expect(left.classList.contains("is-inactive")).toBe(false);
  cleanup();
  const right = section(true, false, "Volet droit");
  expect(right.getAttribute("aria-label")).toBe("Volet droit");
  expect(right.classList.contains("is-inactive")).toBe(true);
  cleanup();
  expect(section(false, true).classList.contains("is-inactive")).toBe(false);
});

test("a click in the inactive pane makes it active; in the active one it sends nothing", () => {
  const right = section(true, false, "Volet droit");
  invoke.mockClear();
  fireEvent.mouseDown(right.querySelector(".hold-pathline") as HTMLElement);
  expect(invoke).toHaveBeenCalledWith("tab_select", { tab: pane.tab.id });
  cleanup();
  const left = section(true, true);
  invoke.mockClear();
  fireEvent.mouseDown(left.querySelector(".hold-pathline") as HTMLElement);
  expect(invoke).not.toHaveBeenCalledWith("tab_select", expect.anything());
});

test("what was just copied lights up: its row in both views, the path line for the folder", () => {
  const lit = (what: Copied["what"], view: "details" | "icons" = "details") => {
    const { container } = render(
      <Pane
        pane={{ ...pane, tab: { ...pane.tab, view } }}
        active
        flash={{ seq: 1, tab: pane.tab.id, what }}
        act={() => {}}
        onLayout={() => {}}
        steer={{ current: 0 }}
      />,
    );
    const lights = [...container.querySelectorAll(".hold-copied")];
    const rows = [...container.querySelectorAll('[role="option"]')];
    const at = lights.map((l) => (l.closest(".hold-crumbs") ? "path" : rows.indexOf(l.parentElement!)));
    cleanup();
    return at;
  };
  expect(lit({ kind: "row", row: 1 })).toEqual([1]);
  expect(lit({ kind: "row", row: 1 }, "icons")).toEqual([1]);
  expect(lit({ kind: "folder" })).toEqual(["path"]);
});

const sessionOf = (state: SessionState, more: Partial<SessionView> = {}): ConnectionsView => ({
  list: [
    {
      id: "c1",
      name: "vps-prod",
      kind: "sftp",
      group: null,
      address: "deploy@vps-prod.exemple.fr",
      letter: null,
      inDrives: false,
      ftps: false,
      via: null,
    },
  ],
  groups: [],
  sessions: [
    {
      id: "c1",
      name: "vps-prod",
      state,
      title: null,
      target: null,
      line: null,
      note: null,
      button: null,
      question: null,
      keep: null,
      oldSettings: false,
      ...more,
    },
  ],
  trial: null,
  bastions: [],
  bastionsFolded: false,
  bastionTrial: null,
});
const remote: PaneView = { ...pane, tab: { ...pane.tab, path: "<sftp c1>/var/www/site", alert: null, retry: null } };
const onRemote = (connections: ConnectionsView, p: PaneView = remote) =>
  render(
    <Pane pane={p} active act={() => {}} onLayout={() => {}} steer={{ current: 0 }} connections={connections} offeredKinds={["sftp"]} />,
  ).container.querySelector("section") as HTMLElement;

test("a lost connection: its line and « Reconnecter », the list at half, a dot on the chip", () => {
  const el = onRemote(
    sessionOf({ kind: "lost", tries: 1 }, { line: "La connexion à vps-prod est perdue. Nouvel essai dans 5 s.", button: "Reconnecter" }),
  );
  expect(el.classList.contains("is-offline")).toBe(true);
  expect(el.querySelector(".hold-alert")?.textContent).toContain("La connexion à vps-prod est perdue. Nouvel essai dans 5 s.");
  expect(el.querySelector('[aria-label="Connexion perdue"]')).not.toBeNull();
  fireEvent.click(el.querySelector(".hold-alert-button")!);
  expect(invoke).toHaveBeenCalledWith("remote_reconnect", { id: "c1" });
});

test("an open connection has no line; « Réessayer » ends a tab's alert after a connection that did not open", () => {
  const open = onRemote(sessionOf({ kind: "open" }));
  expect(open.classList.contains("is-offline")).toBe(false);
  expect(open.querySelector(".hold-alert")).toBeNull();
  cleanup();
  const failed: PaneView = {
    ...pane,
    tab: { ...pane.tab, alert: { before: "", subject: "vps-prod.exemple.fr", after: " ne répond pas (délai de 15 s dépassé)." }, retry: "Réessayer" },
  };
  const el = onRemote(sessionOf({ kind: "open" }), failed);
  fireEvent.click(el.querySelector(".hold-alert-button")!);
  expect(invoke).toHaveBeenCalledWith("alert_retry", { tab: pane.tab.id });
});

test("a slow session's note follows the count while the folder is read", async () => {
  const reading: PaneView = { ...remote, tab: { ...remote.tab, listing: "reading", summary: "Lecture… 1 200 éléments" } };
  const el = onRemote(sessionOf({ kind: "slow" }, { note: " · vps-prod répond lentement" }), reading);
  // (after « Lecture… »'s first 100 ms)
  await waitFor(() => expect(el.querySelector(".hold-summary")?.textContent).toBe("Lecture… 1 200 éléments · vps-prod répond lentement"));
});

test("« Connexion à vps-prod… » takes the list's place after 300 ms; « Annuler » gives up the session joined", async () => {
  vi.useFakeTimers();
  try {
    const joining: PaneView = {
      ...pane,
      tab: {
        ...pane.tab,
        connecting: {
          title: "Connexion à vps-prod…",
          target: "deploy@vps-prod.exemple.fr:22",
          step: "Authentification par la clé id_ed25519",
          connection: "c1",
        },
      },
    };
    const el = onRemote(sessionOf({ kind: "connecting", step: null }, { title: "Connexion à vps-prod…" }), joining);
    expect(el.querySelector(".hold-connecting")?.textContent).toBe("");
    await act(async () => {
      vi.advanceTimersByTime(300);
    });
    expect(el.querySelector(".hold-connecting")?.textContent).toContain("deploy@vps-prod.exemple.fr:22");
    expect(el.querySelector(".hold-list")).toBeNull();
    fireEvent.click(el.querySelector(".hold-connecting-cancel")!);
    expect(invoke).toHaveBeenCalledWith("remote_cancel", { id: "c1" });
  } finally {
    vi.useRealTimers();
  }
});
