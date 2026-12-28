// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { RemoteQuestion } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { RemoteQuestionDialog } = await import("./RemoteQuestionDialog");

const plain = (before: string) => ({ before, subject: "", after: "" });
const secret = (over: Partial<RemoteQuestion> = {}): RemoteQuestion => ({
  kind: "secret",
  attempt: 3,
  title: "Se connecter à vps-prod",
  warn: false,
  text: { before: "La clé id_ed25519 n'a pas suffi. Mot de passe de ", subject: "deploy@vps-prod.exemple.fr", after: " :" },
  keys: [],
  note: null,
  field: true,
  refusal: null,
  remember: { label: "Retenir le mot de passe dans le Gestionnaire d'identification de Windows", checked: false },
  busy: null,
  confirm: "Se connecter",
  cancel: "Annuler",
  cancelDefault: false,
  danger: false,
  ...over,
});
const hostNew: RemoteQuestion = {
  ...secret(),
  kind: "hostNew",
  title: "Première connexion à vps-prod",
  text: plain("Hold ne connaît pas encore ce serveur. Vérifiez que son empreinte est bien celle que donne son administrateur :"),
  keys: [
    { label: "Hôte", value: "vps-prod.exemple.fr:22 (203.0.113.10)", coral: false, muted: false },
    { label: "Clé", value: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o", coral: false, muted: false },
  ],
  note: { before: "Faire confiance l'ajoute à ", subject: "C:\\Users\\moi\\.ssh\\known_hosts", after: ", comme le fait ssh." },
  field: false,
  remember: null,
  confirm: "Faire confiance et se connecter",
};
const keyChanged = (confirming: boolean): RemoteQuestion => ({
  ...hostNew,
  kind: "keyChanged",
  title: "L'empreinte de vps-prod a changé",
  warn: true,
  text: plain("Le serveur ne présente plus la clé que vous aviez acceptée."),
  keys: [
    { label: "Connue", value: "ED25519 SHA256:k3J0", coral: false, muted: false },
    { label: "Reçue", value: "ED25519 SHA256:Qz81", coral: true, muted: false },
  ],
  note: plain("Remplacez l'empreinte seulement si l'administrateur du serveur vous a confirmé ce changement."),
  confirm: confirming ? "Remplacer" : "Remplacer l'empreinte…",
  cancel: "Ne pas se connecter",
  cancelDefault: true,
  danger: confirming,
});
const field = () => screen.getByLabelText<HTMLInputElement>(/^La clé id_ed25519 n'a pas suffi/);

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("the secret: the keyboard in its field, Entrée sends it with the attempt, and it is forgotten here", () => {
  render(<RemoteQuestionDialog id="c1" question={secret()} />);
  expect(screen.getByRole("dialog", { name: "Se connecter à vps-prod" })).toBeTruthy();
  expect(screen.getByText("deploy@vps-prod.exemple.fr").className).toBe("hold-modal-address");
  expect(document.activeElement).toBe(field());
  expect(field().type).toBe("password");
  fireEvent.click(screen.getByRole("checkbox", { name: "Retenir le mot de passe dans le Gestionnaire d'identification de Windows" }));
  fireEvent.change(field(), { target: { value: "bon" } });
  fireEvent.keyDown(field(), { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("remote_submit", { id: "c1", attempt: 3, secret: "bon", remember: true });
  expect(field().value).toBe("");
});

test("a refusal in coral; while it is tried, « Connexion à vps-prod… » and only Annuler acts", () => {
  const { rerender } = render(<RemoteQuestionDialog id="c1" question={secret({ refusal: "Mot de passe refusé par vps-prod." })} />);
  expect(screen.getByRole("alert").textContent).toBe("Mot de passe refusé par vps-prod.");
  rerender(<RemoteQuestionDialog id="c1" question={secret({ refusal: "Mot de passe refusé par vps-prod.", busy: "Connexion à vps-prod…" })} />);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("status").textContent).toBe("Connexion à vps-prod…");
  fireEvent.click(screen.getByRole("button", { name: "Se connecter" }));
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.keyDown(field(), { key: "Escape" });
  expect(invoke).toHaveBeenCalledWith("remote_cancel", { id: "c1" });
});

test("a connection of a day has no « Retenir »", () => {
  render(<RemoteQuestionDialog id="t1" question={secret({ remember: null })} />);
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("a new host: its keys in the box, the file in Geist Mono, Entrée trusts it", () => {
  render(<RemoteQuestionDialog id="c1" question={hostNew} />);
  expect(screen.getByText("ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o")).toBeTruthy();
  expect(screen.getByText("C:\\Users\\moi\\.ssh\\known_hosts").className).toBe("hold-modal-address");
  const trust = screen.getByRole("button", { name: "Faire confiance et se connecter" });
  expect(document.activeElement).toBe(trust);
  expect(trust.className).toContain("is-primary");
  fireEvent.keyDown(trust, { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("remote_trust", { id: "c1", attempt: 3 });
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenCalledWith("remote_cancel", { id: "c1" });
});

test("a key that changed: the triangle, the key received in coral, Entrée does not connect; « Remplacer » in red to confirm", () => {
  const { container, rerender } = render(<RemoteQuestionDialog id="c1" question={keyChanged(false)} />);
  expect(container.querySelector(".hold-modal-warn")).toBeTruthy();
  expect(screen.getByText("ED25519 SHA256:Qz81").className).toBe("is-coral");
  const stay = screen.getByRole("button", { name: "Ne pas se connecter" });
  expect(document.activeElement).toBe(stay);
  expect(stay.className).toContain("is-primary");
  const replace = screen.getByRole("button", { name: "Remplacer l'empreinte…" });
  expect(replace.className).toBe("hold-modal-button is-quiet is-left");
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("remote_cancel", { id: "c1" });
  fireEvent.click(replace);
  expect(invoke).toHaveBeenCalledWith("remote_trust", { id: "c1", attempt: 3 });
  rerender(<RemoteQuestionDialog id="c1" question={keyChanged(true)} />);
  expect(screen.getByRole("button", { name: "Remplacer" }).className).toBe("hold-modal-button is-danger is-left");
  // (the keyboard stays where Entrée does not replace; the change is told)
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Ne pas se connecter" }));
  expect(screen.getByRole("button", { name: "Remplacer" }).parentElement?.getAttribute("aria-live")).toBe("polite");
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("remote_cancel", { id: "c1" });
});

test("Ctrl Maj F with copies under way: « Mettre en pause et se déconnecter » leaves, the default continues", () => {
  const leave: RemoteQuestion = {
    ...keyChanged(false),
    kind: "leave",
    title: "Se déconnecter de vps-prod",
    warn: false,
    text: plain("2 copies avec vps-prod sont en cours."),
    keys: [],
    note: null,
    confirm: "Mettre en pause et se déconnecter",
    cancel: "Continuer les copies",
  };
  render(<RemoteQuestionDialog id="c1" question={leave} />);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Continuer les copies" }));
  fireEvent.click(screen.getByRole("button", { name: "Mettre en pause et se déconnecter" }));
  expect(invoke).toHaveBeenCalledWith("remote_leave", { id: "c1", attempt: 3 });
});

test("a certificate without a name read: « Noms illisibles » in the normal font and the secondary ink, never coral (owner)", () => {
  const certificate: RemoteQuestion = {
    ...hostNew,
    kind: "certificate",
    title: "Le certificat de aws-compat n'est pas valide",
    warn: true,
    text: plain("Windows ne fait pas confiance au certificat de ce serveur."),
    keys: [
      { label: "Nom", value: "Noms illisibles", coral: false, muted: true },
      { label: "Clé", value: "SHA256:k3J0", coral: false, muted: false },
    ],
  };
  render(<RemoteQuestionDialog id="c1" question={certificate} />);
  const value = screen.getByText("Noms illisibles");
  expect(value.className).toBe("is-muted");
  expect(screen.getByText("SHA256:k3J0").className).toBe("");
});
