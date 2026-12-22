// @vitest-environment jsdom
import { expect, test } from "vitest";
import { selectedText, splitText } from "./textBlocks";

test("a text is cut into blocks at the ends of lines, and nothing of it is lost", () => {
  const text = Array.from({ length: 20_000 }, (_, i) => `ligne ${i}`).join("\n");
  const blocks = splitText(text);
  expect(blocks.length).toBeGreaterThan(10);
  expect(blocks.map((b) => b.text).join("")).toBe(text);
  for (const block of blocks.slice(0, -1)) expect(block.text.endsWith("\n")).toBe(true);
  expect(Math.max(...blocks.map((b) => b.text.length))).toBeLessThanOrEqual(16_384);
});

test("a line without end is cut too, never in the middle of a character", () => {
  const text = "é😀".repeat(30_000);
  const blocks = splitText(text);
  expect(blocks.length).toBeGreaterThan(4);
  expect(blocks.map((b) => b.text).join("")).toBe(text);
  for (const block of blocks) expect(/^[\uDC00-\uDFFF]|[\uD800-\uDBFF]$/.test(block.text)).toBe(false);
});

test("the ends of lines of Windows and of old Macs are ends of lines; an empty text has no block", () => {
  expect(splitText("a\r\nb\rc\nd").map((b) => b.text)).toEqual(["a\nb\nc\nd"]);
  expect(splitText("")).toEqual([]);
});

test("what is selected over several blocks is given as the file has it, with Windows' ends of lines", () => {
  const root = document.createElement("div");
  root.innerHTML = "<div>un long </div><div>mot\nligne 2\n</div><div>ligne 3</div>";
  document.body.append(root, "autour");
  const nodes = [...root.children].map((d) => d.firstChild!);
  const selection = document.getSelection()!;
  // the first two blocks are one line, cut: no end of line between them
  selection.setBaseAndExtent(nodes[0]!, 3, nodes[2]!, 5);
  expect(selectedText(root, selection)).toBe("long mot\r\nligne 2\r\nligne");
  selection.setBaseAndExtent(nodes[1]!, 1, nodes[1]!, 3);
  expect(selectedText(root, selection)).toBe("ot");
  selection.selectAllChildren(document.body);
  expect(selectedText(root, selection)).toBe("un long mot\r\nligne 2\r\nligne 3");
  selection.removeAllRanges();
  expect(selectedText(root, selection)).toBe("");
  root.remove();
});
