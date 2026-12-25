import { expect, test } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { SettingsValues } from "../lib/snapshot";
import { effectiveTerminal, resetList, type FactContext } from "./facts";
import { shellChoices, shellKey, terminalMissing } from "./sections";

const defaults = fixture.settings.defaults as unknown as SettingsValues;
const noBerth: FactContext = { berth: false, followsBerth: false, terminals: { wt: true, pwsh: true, distros: ["Ubuntu"] } };
const withBerth: FactContext = { ...noBerth, berth: true, followsBerth: true };

/**
 * Rétablir's list for these values over the defaults (« Comme Berth », no accent, no terminal).
 * @param section - The section.
 * @param values - The values that differ.
 * @param ctx - Berth and the terminals.
 * @returns The keys listed.
 */
const listed = (section: "general" | "commandLine", values: Partial<SettingsValues>, ctx: FactContext) =>
  resetList(section, { ...defaults, ...values }, { ...defaults, theme: "berth", accent: null }, ctx).map((i) => i.key);

test("Rétablir does not list a value shown as its default: « Comme Windows » without Berth, Corail, the terminal opened", () => {
  // the review's case (m1): no Berth, « Comme Windows » chosen over « Comme Berth »
  expect(listed("general", { theme: "system", accent: null }, noBerth)).toEqual([]);
  // Corail chosen while no accent is Corail
  expect(listed("general", { theme: "berth", accent: "coral" }, noBerth)).toEqual([]);
  // the terminal Ctrl Alt T opens anyway, chosen by name
  const terminal = { host: "wt" as const, shell: "pwsh" as const, distro: null };
  expect(listed("commandLine", { commandLine: { ...defaults.commandLine, terminal } }, noBerth)).toEqual([]);
});

test("Rétablir lists them when the window shows another value: Berth followed, or another terminal", () => {
  // with Berth, « Comme Windows » is not « Comme Berth »
  expect(listed("general", { theme: "system", accent: null }, { ...withBerth, followsBerth: false })).toEqual(["theme"]);
  // Berth followed: no accent is Berth's, Corail is not
  expect(listed("general", { theme: "berth", accent: "coral" }, withBerth)).toEqual(["accent"]);
  // without PowerShell 7, the terminal opened is Windows PowerShell
  const terminal = { host: "wt" as const, shell: "pwsh" as const, distro: null };
  const noPwsh = { ...noBerth, terminals: { wt: true, pwsh: false, distros: [] } };
  expect(listed("commandLine", { commandLine: { ...defaults.commandLine, terminal } }, noPwsh)).toEqual(["terminal"]);
});

test("WSL without a distribution and none installed: « WSL (introuvable) », as Ctrl Alt T warns", () => {
  const terminal = effectiveTerminal({ host: "wt", shell: "wsl", distro: null }, { wt: true, pwsh: true, distros: [] });
  const choices = shellChoices(terminal, { wt: true, pwsh: true, distros: [] });
  expect(choices.at(-1)).toEqual({ value: "wsl", text: "WSL", missing: true });
  // (with one installed, it shows under its name and is there)
  const named = effectiveTerminal({ host: "wt", shell: "wsl", distro: null }, { wt: true, pwsh: true, distros: ["Debian"] });
  expect(shellChoices(named, { wt: true, pwsh: true, distros: ["Debian"] }).filter((c) => c.missing)).toEqual([]);
});

test("a distribution written in another case is the one installed: chosen, there, listed once", () => {
  const installed = { wt: true, pwsh: true, distros: ["Ubuntu"] };
  const terminal = effectiveTerminal({ host: "wt", shell: "wsl", distro: "ubuntu" }, installed);
  expect(terminal.distro).toBe("Ubuntu");
  expect(terminalMissing({ host: "wt", shell: "wsl", distro: "ubuntu" }, installed)).toEqual({ host: false, shell: false });
  const wsl = shellChoices(terminal, installed).filter((c) => c.value.startsWith("wsl"));
  expect(wsl).toEqual([{ value: "wsl:Ubuntu", text: "Ubuntu (WSL)", missing: false }]);
  expect(shellKey(terminal)).toBe("wsl:Ubuntu");
});
