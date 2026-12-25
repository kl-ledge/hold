import { expect, test } from "vitest";
import type { LastChange, SettingChange } from "../lib/snapshot";
import { changeText, NO_DETAIL } from "./footer";
import { historyText } from "./sections";

const ctx = { berth: true, followsBerth: true, terminals: { wt: true, pwsh: false, distros: [] } };
const said = (change: SettingChange, undone = false) =>
  changeText({ change, seq: 1, undoable: !undone, undone } as LastChange, ctx, { ...NO_DETAIL, resetCount: 3 });

test("the bottom line's texts validated on 2026-12-24", () => {
  expect(said({ key: "accent", value: null })).toBe("Accent : celui de Berth.");
  expect(said({ key: "accent", value: "sage" })).toBe("Accent : Sauge.");
  // Berth installed but not followed: no accent is left to it, the default is coral
  expect(changeText({ change: { key: "accent", value: null }, seq: 1, undoable: false, undone: true }, { ...ctx, followsBerth: false })).toBe(
    "Annulé : Accent revient à Corail.",
  );
  expect(said({ key: "editor", value: "C:\\Program Files\\Notepad++\\notepad++.exe" })).toBe("Éditeur : notepad++.exe.");
  expect(said({ key: "showHidden", value: true })).toBe("Fichiers cachés et système : affichés.");
  expect(said({ key: "agents", value: false })).toBe("Accès des agents : non.");
  expect(said({ key: "agents", value: false }, true)).toBe("Annulé : Accès des agents revient à non.");
  expect(said({ key: "theme", value: "dark" }, true)).toBe("Annulé : Thème revient à Sombre.");
  expect(said({ key: "reset", value: "panes" })).toBe("Rubrique Volets et onglets rétablie : 3 réglages.");
  expect(said({ key: "reset", value: "panes" }, true)).toBe("Annulé : la rubrique Volets et onglets revient comme avant.");
  expect(said({ key: "commandHistory", value: [] })).toBe("Historique des commandes effacé.");
});

test("Taille de l’interface: its percent, a no-break space before the sign (decision of the owner, 2026-12-24)", () => {
  expect(said({ key: "uiScale", value: 125 })).toBe("Taille de l’interface : 125\u00a0%.");
  expect(said({ key: "uiScale", value: 100 }, true)).toBe("Annulé : Taille de l’interface revient à 100\u00a0%.");
});

test("the history's note", () => {
  expect(historyText(50)).toBe("50 dernières commandes");
  expect(historyText(12)).toBe("12 dernières commandes");
  expect(historyText(1)).toBe("La dernière commande");
  expect(historyText(0)).toBe("Aucune commande");
});

test("Rétablir Général tells the accent after with the theme after: left to Berth when the theme goes back to it", async () => {
  const { resetList } = await import("./facts");
  const fixture = (await import("../../../../crates/hold-core/tests/fixtures/snapshot.json")).default as unknown as {
    settings: { values: import("../lib/snapshot").SettingsValues; defaults: import("../lib/snapshot").SettingsValues };
  };
  const { values, defaults } = fixture.settings;
  const list = resetList(
    "general",
    { ...values, theme: "dark", accent: "amber" },
    { ...defaults, theme: "berth", accent: null },
    {
      berth: true,
      followsBerth: false,
      terminals: null,
    },
  );
  expect(list.find((i) => i.key === "accent")).toMatchObject({ before: "Ambre", after: "Celui de Berth" });
});
