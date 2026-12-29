// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { DialogView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { AccountDialog } = await import("./AccountDialog");

type Asked = Parameters<typeof AccountDialog>[0]["dialog"];
const dialog = (over: Partial<DialogView> = {}, user = ""): Asked => ({
  kind: "account",
  title: "Se connecter à nas",
  text: "Le serveur refuse l'accès avec votre compte Windows. Indiquez un compte autorisé sur \\\\nas :",
  field: null,
  secret: false,
  busy: null,
  onConflict: null,
  formats: [],
  format: null,
  refusal: null,
  button: "Se connecter",
  cancel: "Annuler",
  danger: false,
  note: "Hold les passe à Windows.",
  names: [],
  flat: null,
  id: 4,
  shown: 4,
  ...over,
  account: { user, remember: true, conflict: null },
});
const user = () => screen.getByLabelText<HTMLInputElement>("Utilisateur");
const password = () => screen.getByLabelText<HTMLInputElement>("Mot de passe");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("Entrée sends the account, and the password is forgotten here", () => {
  render(<AccountDialog dialog={dialog()} />);
  expect(document.activeElement).toBe(user());
  expect(password().type).toBe("password");
  fireEvent.change(user(), { target: { value: "DEV\\moi" } });
  fireEvent.change(password(), { target: { value: "bon" } });
  fireEvent.keyDown(password(), { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("account_submit", { shown: 4, user: "DEV\\moi", password: "bon", remember: true });
  expect(password().value).toBe("");
});

test("a known user leaves the keyboard on the password; the box can be unchecked", () => {
  render(<AccountDialog dialog={dialog({}, "moi")} />);
  expect(document.activeElement).toBe(password());
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(screen.getByRole("button", { name: "Se connecter" }));
  expect(invoke).toHaveBeenCalledWith("account_submit", { shown: 4, user: "moi", password: "", remember: false });
});

test("while Windows connects nothing is sent but « Annuler »", () => {
  render(<AccountDialog dialog={dialog({ busy: "Connexion à nas…" }, "moi")} />);
  expect(screen.getByRole("status").textContent).toBe("Connexion à nas…");
  fireEvent.click(screen.getByRole("button", { name: "Se connecter" }));
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.keyDown(password(), { key: "Escape" });
  expect(invoke).toHaveBeenCalledWith("dialog_cancel", { shown: 4 });
});

test("a refusal is shown and the password asked again, the user kept", () => {
  const { rerender } = render(<AccountDialog dialog={dialog()} />);
  fireEvent.change(user(), { target: { value: "moi" } });
  rerender(<AccountDialog dialog={dialog({ refusal: "Identifiants refusés par nas." }, "moi")} />);
  expect(screen.getByRole("alert").textContent).toBe("Identifiants refusés par nas.");
  expect(user().value).toBe("moi");
  expect(document.activeElement).toBe(password());
});

test("Hold's own access on the server: its button closes it and tries again with the password typed", () => {
  const asked = dialog({ text: "Hold est déjà connecté à nas avec DEV\\autre.", button: "Fermer cet accès et réessayer" }, "DEV\\moi");
  render(<AccountDialog dialog={{ ...asked, account: { ...asked.account, conflict: { kind: "hold", user: "DEV\\autre" } } }} />);
  expect(screen.getByText("Hold est déjà connecté à nas avec DEV\\autre.")).toBeTruthy();
  expect(user().readOnly).toBe(true);
  fireEvent.change(password(), { target: { value: "bon" } });
  fireEvent.click(screen.getByRole("button", { name: "Fermer cet accès et réessayer" }));
  expect(invoke).toHaveBeenCalledWith("account_conflict_accept", { shown: 4, password: "bon" });
  expect(password().value).toBe("");
});

test("another program's access: Entrée reads with the account already connected", () => {
  const asked = dialog({ button: "Ouvrir avec le compte déjà connecté" }, "DEV\\moi");
  render(<AccountDialog dialog={{ ...asked, account: { ...asked.account, conflict: { kind: "other", drive: "Z:" } } }} />);
  fireEvent.keyDown(password(), { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("account_conflict_accept", { shown: 4, password: "" });
});
