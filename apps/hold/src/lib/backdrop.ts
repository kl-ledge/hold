/**
 * Marks the root when Mica is behind the window (Rust says so with `backdrop=mica` in the
 * URL), so that the title bar and the sidebar let it through. Without it every surface is opaque.
 * @param search - The window's query string.
 * @param root - The document's root element.
 */
export function bootBackdrop(search: string, root: HTMLElement): void {
  root.dataset.backdrop = new URLSearchParams(search).get("backdrop") === "mica" ? "mica" : "none";
}
