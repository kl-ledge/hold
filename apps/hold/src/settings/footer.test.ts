import { expect, test } from "vitest";
import type { LastChange, SettingChange } from "../lib/snapshot";
import { changeText } from "./footer";
import { historyText } from "./sections";

const ctx = { berth: true, followsBerth: true, terminals: { wt: true, pwsh: false, distros: [] } };
const said = (change: SettingChange, undone = false) => changeText({ change, seq: 1, undoable: !undone, undone } as LastChange, ctx, 3);

test("the bottom line's texts validated on 2026-12-24", () => {
  expect(said({ key: "accent", value: null })).toBe("Accent : celui de Berth.");
  expect(said({ key: "accent", value: "sage" })).toBe("Accent : Sauge.");
  // Berth installed but not followed: no accent is left to it, the default is coral
  expect(changeText({ change: { key: "accent", value: null }, seq: 1, undoable: false, undone: true }, { ...ctx, followsBerth: false }, 0)).toBe(
    "Annulé : Accent revient à Corail.",
  );
  expect(said({ key: "editor", value: "C:\\Program Files\\Notepad++\\notepad++.exe" })).toBe("Éditeur : notepad++.exe.");
  expect(said({ key: "showHidden", value: true })).toBe("Fichiers cachés et système : affichés.");
  expect(said({ key: "theme", value: "dark" }, true)).toBe("Annulé : Thème revient à Sombre.");
  expect(said({ key: "reset", value: "panes" })).toBe("Rubrique Volets et onglets rétablie : 3 réglages.");
  expect(said({ key: "reset", value: "panes" }, true)).toBe("Annulé : la rubrique Volets et onglets revient comme avant.");
  expect(said({ key: "commandHistory", value: [] })).toBe("Historique des commandes effacé.");
});

test("the history's note", () => {
  expect(historyText(50)).toBe("50 dernières commandes");
  expect(historyText(12)).toBe("12 dernières commandes");
  expect(historyText(1)).toBe("La dernière commande");
  expect(historyText(0)).toBe("Aucune commande");
});
