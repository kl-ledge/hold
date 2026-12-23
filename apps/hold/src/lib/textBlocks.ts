/**
 * A long text drawn without freezing the window: 2 MB in one `<pre>` take seconds to lay out,
 * so the text is cut into blocks the WebView lays out as they come near the screen
 * (`content-visibility`, `.hold-view-text`).
 */

/** A block of a text, drawn by itself. */
export interface TextBlock {
  /** Its characters, the end of its last line included. */
  text: string;
  /** About how many lines it takes on screen: the room it keeps until it is laid out. */
  lines: number;
}

/** A block goes on to the end of the line this many characters fall in… */
const BLOCK = 8192;
/** …unless that line is longer than this: it is cut there. */
const LONGEST = 2 * BLOCK;
/** The characters of a line on screen, to guess the room a block takes. */
const LINE = 120;

/**
 * Cuts a text into blocks at the ends of lines; a line longer than a block (a minified script)
 * is cut too, never inside a character.
 * @param text - The file's text, its ends of lines as Windows, Unix or an old Mac write them.
 * @returns The blocks, their ends of lines all `\n`; none for an empty text.
 */
export function splitText(text: string): TextBlock[] {
  const all = text.includes("\r") ? text.replace(/\r\n?/g, "\n") : text;
  const blocks: TextBlock[] = [];
  for (let at = 0; at < all.length;) {
    let end = Math.min(all.length, at + BLOCK);
    if (end < all.length) {
      const line = all.slice(end, at + LONGEST).indexOf("\n");
      if (line >= 0) end += line + 1;
      // (between the two halves of a character outside the first plane)
      else if (/[\uD800-\uDBFF]/.test(all.charAt(end - 1))) end--;
    }
    const block = all.slice(at, end);
    let lines = 0;
    for (const line of block.split("\n")) lines += Math.max(1, Math.ceil(line.length / LINE));
    if (block.endsWith("\n")) lines--;
    blocks.push({ text: block, lines });
    at = end;
  }
  return blocks;
}

/**
 * The text selected in the blocks, as the file has it: the WebView would put an end of line
 * between two blocks, even inside a line that was cut.
 * @param root - The element that holds the blocks, a text node in each.
 * @param selection - The document's selection.
 * @returns The text with Windows' ends of lines, as its clipboard has them; empty when nothing of it is selected.
 */
export function selectedText(root: HTMLElement, selection: Selection | null): string {
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return "";
  const range = selection.getRangeAt(0);
  let text = "";
  for (const block of root.children) {
    const node = block.firstChild;
    if (!node || !range.intersectsNode(node)) continue;
    const all = node.nodeValue ?? "";
    text += all.slice(node === range.startContainer ? range.startOffset : 0, node === range.endContainer ? range.endOffset : all.length);
  }
  return text.replace(/\n/g, "\r\n");
}
