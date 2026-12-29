// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ConnectionView, ConnectionsView, DriveView, RemoteKind } from "../lib/snapshot";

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
  drive("W:\\", "work (\\\\srvfichier1) (W:)", "net"),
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
  expect(splitDriveName("work (\\\\srvfichier1) (W:)")).toEqual({ label: "work (\\\\srvfichier1)", letter: "(W:)" });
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
  expect(items()[3]!.querySelector(".hold-drive-label")?.textContent).toBe("work (\\\\srvfichier1)");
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

const conn = (id: string, name: string, kind: ConnectionView["kind"], address: string, group: string | null = null): ConnectionView => ({
  id,
  name,
  kind,
  group,
  address,
  letter: null,
  inDrives: false,
  ftps: false,
  via: null,
});
const connections = (list: ConnectionView[], open: string[] = []): ConnectionsView => ({
  list,
  groups: [],
  sessions: open.map((id) => ({
    id,
    name: id,
    state: { kind: "open" },
    title: null,
    target: null,
    line: null,
    note: null,
    button: null,
    question: null,
    keep: null,
    oldSettings: false,
  })),
  trial: null,
  bastions: [],
  bastionsFolded: false,
  bastionTrial: null,
});
const four = [
  conn("c1", "vps-prod", "sftp", "deploy@vps-prod.exemple.fr"),
  conn("c2", "aws-perso", "s3", "photos-famille · eu-west-3"),
  conn("c3", "ovh-perso", "ftp", "moiperso@ftp.cluster021.web.exemple.fr"),
  conn("c4", "photos (nas)", "smb", "\\\\nas\\photos · NAS\\jdupont"),
];
const withConnections = (path = "D:\\Projets", offered: RemoteKind[] = ["sftp", "s3", "ftp", "smb"], open: string[] = ["c1"]) => {
  const onClose = vi.fn();
  render(
    <DrivesMenu
      drives={drives}
      current="D:"
      tab={7}
      path={path}
      connections={connections(four, open)}
      offered={offered}
      pane="Volet gauche"
      left={40}
      onClose={onClose}
    />,
  );
  return { el: screen.getByRole("menu", { name: "Lecteurs et connexions, Volet gauche" }), onClose };
};

test("CONNEXIONS: a row per connection offered, with its digit, name, kind, « connectée » and address", () => {
  const { el } = withConnections();
  expect(el.className).toContain("has-connections");
  expect(el.textContent).toContain("CONNEXIONS");
  const rows = [...el.querySelectorAll(".hold-connection")];
  expect(rows.map((r) => r.querySelector(".hold-drive-key")?.textContent)).toEqual(["1", "2", "3", "4"]);
  const vps = rows[0]!;
  expect(vps.querySelector(".hold-drive-label")?.textContent).toBe("vps-prod");
  expect(vps.querySelector(".hold-connection-kind")?.textContent).toBe("SFTP");
  expect(vps.querySelector(".hold-connection-live")?.textContent).toBe("connectée");
  expect(vps.querySelector(".hold-connection-address")?.textContent).toBe("deploy@vps-prod.exemple.fr");
  expect(vps.getAttribute("title")).toBe("vps-prod · deploy@vps-prod.exemple.fr");
  expect(rows[1]!.querySelector(".hold-connection-live")).toBeNull();
  expect(rows[1]!.querySelector(".hold-connection-kind")?.textContent).toBe("S3");
  expect(rows[3]!.querySelector(".hold-connection-address")?.textContent).toBe("\\\\nas\\photos · NAS\\jdupont");
});

test("a digit, or a click, opens its connection in the pane's tab and closes the popup", () => {
  const { el, onClose } = withConnections();
  // (AZERTY: the top row's 2 is « é » without Shift; it is the key's place that counts)
  fireEvent.keyDown(el, { key: "é", code: "Digit2" });
  expect(invoke).toHaveBeenCalledWith("connection_open", { tab: 7, id: "c2" });
  expect(onClose).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByTitle("ovh-perso · moiperso@ftp.cluster021.web.exemple.fr"));
  expect(invoke).toHaveBeenCalledWith("connection_open", { tab: 7, id: "c3" });
  fireEvent.keyDown(el, { key: "9", code: "Digit9" });
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("the pane's connection has the check and the focus; no drive has the check then", () => {
  withConnections("<sftp c1>/var/www");
  const vps = screen.getByTitle("vps-prod · deploy@vps-prod.exemple.fr");
  expect(vps.querySelector('[aria-label="Connexion du volet"]')).not.toBeNull();
  expect(vps.getAttribute("aria-current")).toBe("true");
  expect(document.activeElement).toBe(vps);
  expect(document.querySelector('[aria-label="Lecteur du volet"]')).toBeNull();
});

test("only the kinds offered have a row; without one, the popup of lot 1", () => {
  withConnections("D:\\Projets", ["sftp"]);
  expect([...document.querySelectorAll(".hold-connection .hold-drive-label")].map((x) => x.textContent)).toEqual(["vps-prod"]);
  cleanup();
  render(
    <DrivesMenu drives={drives} current="D:" tab={7} connections={connections(four)} offered={[]} pane="Volet gauche" left={40} onClose={vi.fn()} />,
  );
  const el = screen.getByRole("menu", { name: "Lecteurs, Volet gauche" });
  expect(el.className).not.toContain("has-connections");
  expect(el.textContent).not.toContain("CONNEXIONS");
  fireEvent.keyDown(el, { key: "1", code: "Digit1" });
  expect(invoke).not.toHaveBeenCalled();
});

test("Suppr asks Rust's question in Hold's window; Annuler has the keyboard and changes nothing", async () => {
  invoke.mockImplementation((name: string) =>
    Promise.resolve(
      name === "connection_delete_question"
        ? "Supprimer vps-prod ? 2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe retenu est effacé."
        : undefined,
    ),
  );
  const { el, onClose } = withConnections();
  const vps = screen.getByTitle("vps-prod · deploy@vps-prod.exemple.fr");
  vps.focus();
  fireEvent.keyDown(el, { key: "Delete" });
  // (under the load of the whole suite, the question's answer can take more than the default second)
  const dialog = await screen.findByRole("alertdialog", { name: "Supprimer vps-prod ?" }, { timeout: 5000 });
  expect(invoke).toHaveBeenCalledWith("connection_delete_question", { id: "c1" });
  expect(dialog.querySelector(".hold-modal-text")?.textContent).toBe(
    "2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe retenu est effacé.",
  );
  await waitFor(() => expect(document.activeElement?.textContent).toBe("Annuler"));
  expect(screen.getByText("Supprimer").className).toContain("is-danger");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(onClose).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(vps);
  expect(invoke).not.toHaveBeenCalledWith("connection_delete", expect.anything());
});

test("« Supprimer » removes the connection; the drives' window stays open", async () => {
  invoke.mockImplementation((name: string) => Promise.resolve(name === "connection_delete_question" ? "Supprimer aws-perso ?" : undefined));
  const { el, onClose } = withConnections();
  screen.getByTitle("aws-perso · photos-famille · eu-west-3").focus();
  fireEvent.keyDown(el, { key: "Delete" });
  const dialog = await screen.findByRole("alertdialog", { name: "Supprimer aws-perso ?" });
  expect(dialog.querySelector(".hold-modal-text")).toBeNull();
  fireEvent.click(screen.getByText("Supprimer"));
  await Promise.resolve();
  expect(invoke).toHaveBeenCalledWith("connection_delete", { id: "c2", forget: false });
  expect(onClose).not.toHaveBeenCalled();
});

test("« / » looks for a connection by the start of its name, without case nor accents", () => {
  const { el } = withConnections();
  fireEvent.keyDown(el, { key: "/" });
  fireEvent.keyDown(el, { key: "O" });
  expect(el.querySelector(".hold-connection-typed")?.textContent).toBe("/O");
  expect(document.activeElement?.getAttribute("title")).toBe("ovh-perso · moiperso@ftp.cluster021.web.exemple.fr");
  expect(document.activeElement?.querySelector(".hold-connection-found")?.textContent).toBe("o");
  fireEvent.keyDown(el, { key: "x" });
  expect(el.querySelector(".hold-connection-typed.is-miss")).not.toBeNull();
  expect(el.textContent).toContain("aucune");
  expect(document.activeElement?.getAttribute("title")).toContain("ovh-perso");
  fireEvent.keyDown(el, { key: "Backspace" });
  expect(el.querySelector(".hold-connection-typed")?.textContent).toBe("/O");
  // Échap ends the search, a second one closes
  fireEvent.keyDown(el, { key: "Escape" });
  expect(el.querySelector(".hold-connection-typed")).toBeNull();
});

test("each group has its title, as written, those without a group first", () => {
  render(
    <DrivesMenu
      drives={drives}
      current="D:"
      tab={7}
      connections={connections([
        conn("c1", "vps-prod", "sftp", "a"),
        conn("c2", "srv-build", "sftp", "b", "TRAVAIL"),
        conn("c3", "x", "sftp", "c", "TRAVAIL"),
        conn("c4", "pi", "sftp", "d", "Perso"),
      ])}
      offered={["sftp"]}
      pane="Volet gauche"
      left={40}
      onClose={vi.fn()}
    />,
  );
  expect([...document.querySelectorAll(".hold-connection-group")].map((g) => g.textContent)).toEqual(["TRAVAIL", "Perso"]);
});

test("an SMB connection's question has its box, unticked; ticked, it goes with « Supprimer »", async () => {
  invoke.mockImplementation((name: string) =>
    Promise.resolve(
      name === "connection_delete_question"
        ? "Supprimer photos (nas) ? 1 onglet y est ouvert."
        : name === "connection_delete_forget"
          ? "Oublier aussi le mot de passe de nas retenu par Windows"
          : undefined,
    ),
  );
  const { el } = withConnections();
  screen.getByTitle("photos (nas) · \\\\nas\\photos · NAS\\jdupont").focus();
  fireEvent.keyDown(el, { key: "Delete" });
  await screen.findByRole("alertdialog", { name: "Supprimer photos (nas) ?" });
  const box = screen.getByRole("checkbox", { name: "Oublier aussi le mot de passe de nas retenu par Windows" });
  expect((box as HTMLInputElement).checked).toBe(false);
  fireEvent.click(box);
  fireEvent.click(screen.getByText("Supprimer"));
  await Promise.resolve();
  expect(invoke).toHaveBeenCalledWith("connection_delete", { id: "c4", forget: true });
});

/**
 * The popup with Paramètres › Connexions there (`connectionsSettings`): its two lines at the bottom.
 * @param drivesShown - The drives.
 * @returns The menu and `onClose`.
 */
const managed = (drivesShown: DriveView[] = drives) => {
  const onClose = vi.fn();
  render(
    <DrivesMenu
      drives={drivesShown}
      current="D:"
      tab={7}
      path="D:\\Projets"
      connections={connections(four, [])}
      offered={["smb", "sftp"]}
      manage
      pane="Volet gauche"
      left={40}
      onClose={onClose}
    />,
  );
  return { el: screen.getByRole("menu", { name: "Lecteurs et connexions, Volet gauche" }), onClose };
};

test("« Nouvelle connexion… » and « Gérer les connexions… » close the list, N and G open Paramètres there", () => {
  const { el, onClose } = managed();
  const acts = [...el.querySelectorAll(".hold-drives-act")].map((a) => a.textContent);
  expect(acts).toEqual(["Nouvelle connexion…", "Gérer les connexions…"]);
  expect(el.querySelector(".hold-drives-scroll .hold-drives-act")).toBeNull();
  fireEvent.keyDown(el, { key: "n" });
  expect(invoke).toHaveBeenCalledWith("settings_go_connections", { to: { kind: "new" } });
  expect(onClose).toHaveBeenCalledTimes(1);
  fireEvent.keyDown(el, { key: "g" });
  expect(invoke).toHaveBeenCalledWith("settings_go_connections", { to: { kind: "list" } });
});

test("without any connection the two lines still show (design-ux 1); without Paramètres › Connexions, none", () => {
  render(<DrivesMenu drives={drives} current="D:" tab={7} manage pane="Volet gauche" left={40} onClose={vi.fn()} />);
  const acts = () => [...document.querySelectorAll(".hold-drives-act")].map((a) => a.textContent);
  expect(acts()).toEqual(["Nouvelle connexion…", "Gérer les connexions…"]);
  cleanup();
  menu();
  expect(acts()).toEqual([]);
});

test("a drive N: wins over « Nouvelle connexion… », whose N is then not underlined (design-ux 2)", () => {
  const { el } = managed([...drives, drive("N:\\", "Réseau (N:)", "net")]);
  const lineN = [...el.querySelectorAll(".hold-drives-act")][0]!;
  expect(lineN.querySelector("u")).toBeNull();
  expect([...el.querySelectorAll(".hold-drives-act")][1]!.querySelector("u")?.textContent).toBe("G");
  fireEvent.keyDown(el, { key: "n" });
  expect(invoke).toHaveBeenCalledWith("drive_open", expect.objectContaining({ root: "N:\\" }));
  expect(invoke).not.toHaveBeenCalledWith("settings_go_connections", expect.anything());
});

test("F4 on a connection opens its form in Paramètres", () => {
  const { el } = managed();
  const row = el.querySelector<HTMLElement>(".hold-connection")!;
  row.focus();
  fireEvent.keyDown(row, { key: "F4" });
  expect(invoke).toHaveBeenCalledWith("settings_go_connections", { to: { kind: "connection", id: expect.any(String) } });
});

test("a connection of a folder inside a folder has its path as title; the digits follow the order shown", () => {
  render(
    <DrivesMenu
      drives={drives}
      current="D:"
      tab={7}
      connections={connections([conn("c1", "depot", "sftp", "a", "Travail"), conn("c2", "api", "sftp", "b", "Travail/Serveurs")])}
      offered={["sftp"]}
      pane="Volet gauche"
      left={40}
      onClose={vi.fn()}
    />,
  );
  const titles = [...document.querySelectorAll(".hold-connection-group")];
  expect(titles.map((g) => g.textContent)).toEqual(["Travail", "Travail / Serveurs"]);
  expect(titles.map((g) => g.getAttribute("title"))).toEqual(["Travail", "Travail / Serveurs"]);
  fireEvent.keyDown(screen.getByRole("menu"), { key: "2", code: "Digit2" });
  expect(invoke).toHaveBeenCalledWith("connection_open", { tab: 7, id: "c2" });
});
