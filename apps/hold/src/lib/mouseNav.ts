/** The DOM's numbers for the mouse's side buttons: XButton1 (back) and XButton2 (forward). */
const BACK_BUTTON = 3;
const FORWARD_BUTTON = 4;

/** What the side buttons need to know when they go up. */
export interface MouseNavNow {
  /** The viewer is open, or a window (Comparer, a dialog, a question) is over the panes: the buttons do nothing. */
  blocked: boolean;
  /** Back or forward in the history of pane `pane`, which becomes the active one. */
  run: (pane: number, action: "back" | "forward") => void;
}

/**
 * The mouse's side buttons (decision 143): back and forward in the history of the pane under
 * the pointer, which becomes the active one, as in Total Commander and the Explorer. The WebView
 * does nothing with them: their `mousedown`, `mouseup` and `auxclick` are stopped before any other
 * listener of the page. The button acts when it goes up in the pane it went down in.
 * @param doc - The document.
 * @param now - Read when the button goes up.
 * @returns What takes the listeners away.
 */
export function installMouseNav(doc: Document, now: () => MouseNavNow): () => void {
  const side = (e: MouseEvent) => e.button === BACK_BUTTON || e.button === FORWARD_BUTTON;
  const paneOf = (e: MouseEvent) => {
    const pane = e.target instanceof Element ? e.target.closest<HTMLElement>(".hold-pane[data-pane]") : null;
    return pane ? Number(pane.dataset.pane) : null;
  };
  let downIn: number | null = null;
  const stop = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };
  const down = (e: MouseEvent) => {
    if (!side(e)) return;
    stop(e);
    downIn = paneOf(e);
  };
  const up = (e: MouseEvent) => {
    if (!side(e)) return;
    stop(e);
    const pane = paneOf(e);
    const from = downIn;
    downIn = null;
    const { blocked, run } = now();
    if (pane === null || pane !== from || blocked) return;
    run(pane, e.button === BACK_BUTTON ? "back" : "forward");
  };
  const aux = (e: MouseEvent) => {
    if (side(e)) stop(e);
  };
  doc.addEventListener("mousedown", down, true);
  doc.addEventListener("mouseup", up, true);
  doc.addEventListener("auxclick", aux, true);
  return () => {
    doc.removeEventListener("mousedown", down, true);
    doc.removeEventListener("mouseup", up, true);
    doc.removeEventListener("auxclick", aux, true);
  };
}
