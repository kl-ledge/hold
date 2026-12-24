// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { CommandLine } from "./CommandLine";

afterEach(cleanup);

/** The line with `value`, and the history list `history` open or not. */
function line(value: string, history: string[] | null = null) {
  const onChange = vi.fn();
  const onPick = vi.fn();
  const onHistoryClose = vi.fn();
  const fieldRef = createRef<HTMLInputElement>();
  const view = render(
    <CommandLine
      prompt="D:\Projets\berth>"
      value={value}
      onChange={onChange}
      fieldRef={fieldRef}
      history={history}
      onPick={onPick}
      onHistoryClose={onHistoryClose}
    />,
  );
  return { ...view, onChange, onPick, onHistoryClose, fieldRef };
}

test("the prompt is the active pane's folder, the field is named, there is no help text", () => {
  const { container, fieldRef } = line("");
  expect(container.querySelector(".hold-cmdline-prompt")?.textContent).toBe("D:\\Projets\\berth>");
  const field = screen.getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
  expect(field).toBe(fieldRef.current);
  expect(field.placeholder).toBe("");
  expect(field.getAttribute("spellcheck")).toBe("false");
  expect(container.querySelector(".hold-cmdline")?.classList.contains("has-text")).toBe(false);
});

test("the coral edge shows when the line holds text, and typing reaches the owner", () => {
  const { container, onChange } = line("notepad");
  expect(container.querySelector(".hold-cmdline")?.classList.contains("has-text")).toBe(true);
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "notepad a" } });
  expect(onChange).toHaveBeenCalledWith("notepad a");
});

test("« COMMANDES »: the most recent first and focused, ↑ ↓ then Entrée puts it back in the line", () => {
  const { onPick, onHistoryClose } = line("", ["git status", "cd ..", "notepad a.txt"]);
  const menu = screen.getByRole("menu", { name: "Commandes" });
  expect(menu.textContent?.startsWith("COMMANDES")).toBe(true);
  const items = screen.getAllByRole("menuitem");
  expect(items.map((i) => i.textContent)).toEqual(["git status", "cd ..", "notepad a.txt"]);
  expect(document.activeElement).toBe(items[0]);
  fireEvent.keyDown(menu, { key: "ArrowDown" });
  expect(document.activeElement).toBe(items[1]);
  fireEvent.keyDown(menu, { key: "ArrowUp" });
  fireEvent.keyDown(menu, { key: "ArrowUp" });
  expect(document.activeElement).toBe(items[2]);
  fireEvent.keyDown(menu, { key: "Enter" });
  expect(onPick).toHaveBeenCalledWith("notepad a.txt");
  fireEvent.click(items[1]!);
  expect(onPick).toHaveBeenLastCalledWith("cd ..");
  fireEvent.keyDown(menu, { key: "Escape" });
  expect(onHistoryClose).toHaveBeenCalled();
});

test("a low window: the status line shows at the right of the line, out of the field's label, typed text or not", () => {
  const status = <div className="hold-cmdline-status">5 dossiers · 9 fichiers</div>;
  const props = {
    prompt: "D:\\>",
    onChange: vi.fn(),
    fieldRef: createRef<HTMLInputElement>(),
    history: null,
    onPick: vi.fn(),
    onHistoryClose: vi.fn(),
    status,
  };
  const { container, rerender } = render(<CommandLine {...props} value="" />);
  const shown = container.querySelector(".hold-cmdline .hold-cmdline-status");
  expect(shown?.textContent).toBe("5 dossiers · 9 fichiers");
  // inside the line, after the label of the prompt and the field (review-qa C5: in the label, a screen reader would
  // read it again at each change)
  expect(shown?.previousElementSibling?.tagName).toBe("LABEL");
  expect(shown?.closest("label")).toBeNull();
  const label = container.querySelector("label");
  expect(label?.querySelector("input")).toBe(props.fieldRef.current);
  expect(label?.textContent).toBe("D:\\>");
  // what is typed cuts it by its end, then sends it out of view: the layout's (hold.css), the line stays in the DOM
  rerender(<CommandLine {...props} value="dir" />);
  expect(container.querySelector(".hold-cmdline .hold-cmdline-status")?.textContent).toBe("5 dossiers · 9 fichiers");
  expect(screen.getByRole("textbox", { name: "Ligne de commande" })).toBe(props.fieldRef.current);
});

test("without a status (a window high enough), the line holds only its prompt and field", () => {
  const { container } = line("");
  expect(container.querySelector(".hold-cmdline-status")).toBeNull();
});

test("a click elsewhere closes « COMMANDES »", () => {
  const { onHistoryClose } = line("", ["x"]);
  fireEvent.mouseDown(document.body);
  expect(onHistoryClose).toHaveBeenCalled();
});
