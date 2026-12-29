// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, test } from "vitest";
import { Combo } from "./combo";

const OPTIONS = [
  { value: "Travail", text: "Travail" },
  { value: "Travail/Prod", text: "Travail / Prod" },
  { value: "Perso", text: "Perso", detail: "alice@exemple.fr", mono: true },
];
const log: string[] = [];

/** A combo whose text and choice the test holds, inside a page that leaves on an Échap nothing took. */
function Held({ selected = null, start = "", disabled = false, clear = false }: Props) {
  const [text, setText] = useState(start);
  return (
    <div onKeyDown={(e) => e.key === "Escape" && !e.defaultPrevented && log.push("page left")}>
      <Combo
        label="Dossier"
        text={text}
        options={OPTIONS}
        selected={selected}
        disabled={disabled}
        clearLabel="Retirer"
        note="Une note."
        onText={(t) => (log.push(`text ${t}`), setText(t))}
        onPick={(v) => log.push(`pick ${v}`)}
        {...(clear && { onClear: () => void log.push("clear") })}
        onLeave={() => log.push("leave")}
      />
      <button type="button">ailleurs</button>
    </div>
  );
}
type Props = { selected?: string | null; start?: string; disabled?: boolean; clear?: boolean };

const field = () => screen.getByRole<HTMLInputElement>("combobox", { name: "Dossier" });
const key = (k: string) => fireEvent.keyDown(field(), { key: k });
const active = () => {
  const id = field().getAttribute("aria-activedescendant");
  return id ? document.getElementById(id)!.textContent : null;
};

afterEach(() => {
  cleanup();
  log.length = 0;
});

test("closed at first; ↓ opens it, ↑ ↓ go round the options, Entrée takes the active one and closes", () => {
  render(<Held />);
  expect(field().getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("listbox")).toBeNull();
  key("ArrowDown");
  expect(field().getAttribute("aria-expanded")).toBe("true");
  expect(screen.getByRole("listbox", { name: "Dossier" }).id).toBe(field().getAttribute("aria-controls"));
  expect(screen.getAllByRole("option")).toHaveLength(3);
  expect(screen.getByText("Une note.")).toBeTruthy();
  expect(active()).toBeNull();
  key("ArrowUp");
  expect(active()).toBe("Persoalice@exemple.fr");
  key("ArrowDown");
  expect(active()).toBe("Travail");
  key("ArrowDown");
  expect(active()).toBe("Travail / Prod");
  expect(key("Enter")).toBe(false);
  expect(log).toEqual(["pick Travail/Prod"]);
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("opening makes the current choice active and selected; typing opens it, and Entrée without a choice keeps the text", () => {
  render(<Held selected="Perso" />);
  fireEvent.click(field());
  expect(active()).toContain("Perso");
  expect(screen.getAllByRole("option").map((o) => o.getAttribute("aria-selected"))).toEqual(["false", "false", "true"]);
  cleanup();
  render(<Held />);
  fireEvent.change(field(), { target: { value: "Neuf" } });
  expect(field().getAttribute("aria-expanded")).toBe("true");
  expect(active()).toBeNull();
  key("Enter");
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(log).toEqual(["text Neuf"]);
});

test("Échap closes the list without leaving the page; closed, it is the page's", () => {
  render(<Held />);
  key("ArrowDown");
  key("Escape");
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(log).toEqual([]);
  key("Escape");
  expect(log).toEqual(["page left"]);
});

test("Tab leaves without picking; blur and a click outside close it", () => {
  render(<Held selected="Perso" />);
  key("ArrowDown");
  expect(key("Tab")).toBe(true);
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(log).toEqual([]);
  key("ArrowDown");
  fireEvent.blur(field(), { relatedTarget: screen.getByRole("button", { name: "ailleurs" }) });
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(log).toEqual(["leave"]);
  key("ArrowDown");
  fireEvent.mouseDown(document.body);
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("a click on an option keeps the field's focus, so it is picked before the field is left", () => {
  render(<Held />);
  field().focus();
  fireEvent.click(field());
  const option = screen.getByRole("option", { name: "Travail / Prod" });
  expect(fireEvent.mouseDown(option)).toBe(false);
  fireEvent.click(option);
  expect(log).toEqual(["pick Travail/Prod"]);
  expect(document.activeElement).toBe(field());
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("the cross, only when there is something to clear, keeps the keyboard in the field; greyed, nothing opens", () => {
  render(<Held clear start="Perso" />);
  const cross = screen.getByRole("button", { name: "Retirer" });
  expect(fireEvent.mouseDown(cross)).toBe(false);
  fireEvent.click(cross);
  expect(log).toEqual(["clear"]);
  expect(document.activeElement).toBe(field());
  cleanup();
  render(<Held disabled />);
  expect(screen.queryByRole("button", { name: "Retirer" })).toBeNull();
  fireEvent.click(field());
  key("ArrowDown");
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("`onEscape` takes Échap and `onEnter` an Entrée that picks nothing, the list closed too; `whole` selects the text", () => {
  const props = {
    label: "Bastion",
    options: OPTIONS,
    selected: null,
    disabled: false,
    onText: () => {},
    onPick: (v: string) => log.push(`pick ${v}`),
  };
  render(
    <div onKeyDown={(e) => !e.defaultPrevented && log.push(`page ${e.key}`)}>
      <Combo {...props} text="neuf" whole icon={<svg data-testid="icon" />} onEscape={() => log.push("back")} onEnter={() => log.push("enter")} />
    </div>,
  );
  const box = screen.getByRole<HTMLInputElement>("combobox");
  expect(screen.getByTestId("icon")).toBeTruthy();
  fireEvent.keyDown(box, { key: "Escape" });
  fireEvent.keyDown(box, { key: "Enter" });
  fireEvent.keyDown(box, { key: "ArrowDown" });
  expect([box.selectionStart, box.selectionEnd]).toEqual([0, 4]);
  fireEvent.keyDown(box, { key: "Enter" });
  expect(screen.queryByRole("listbox")).toBeNull();
  fireEvent.keyDown(box, { key: "ArrowDown" });
  fireEvent.keyDown(box, { key: "Escape" });
  expect(screen.queryByRole("listbox")).toBeNull();
  fireEvent.keyDown(box, { key: "ArrowDown" });
  fireEvent.keyDown(box, { key: "ArrowDown" });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(log.filter((l) => !l.startsWith("page Arrow"))).toEqual(["back", "enter", "enter", "back", "pick Travail"]);
});
