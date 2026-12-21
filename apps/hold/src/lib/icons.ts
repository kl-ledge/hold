/**
 * The address of a row's picture: the `hold-icon` protocol (`apps/hold/src-tauri/src/icons.rs`),
 * which WebView2 reaches as `http://hold-icon.localhost/`. The key is the row's
 * (`crates/hold-core/src/icons.rs`); the scale is the display's, so that a 16 px icon is
 * painted at 24 px on a screen at 150 %.
 * @param key - `t:md:16`, `f:<hash>:16`, `m:<hash>:96x80`.
 * @param scale - `devicePixelRatio`.
 * @returns The URL.
 */
export function iconUrl(key: string, scale: number): string {
  return `http://hold-icon.localhost/${encodeURIComponent(key)}?scale=${scale}`;
}

/**
 * Whether a key is a type's, shared by all its files and painted once: such a picture comes
 * at once, while a file's own waits for the list to stop scrolling.
 * @param key - A row's key.
 * @returns `true` for `t:…`.
 */
export function isTypeKey(key: string): boolean {
  return key.startsWith("t:");
}
