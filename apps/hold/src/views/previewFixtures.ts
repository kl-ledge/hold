import type { Content, PreviewView } from "../lib/snapshot";

/**
 * A preview as `preview_view` in Rust gives it, for the tests.
 * @param token - Its token.
 * @param content - What it shows.
 * @param more - What differs from `Cargo.toml` in `D:\Projets\berth`.
 * @returns The preview.
 */
export function previewOf(token: number, content: Content, more: Partial<PreviewView> = {}): PreviewView {
  return {
    token,
    name: "Cargo.toml",
    folder: "D:\\Projets\\berth",
    content,
    facts: [
      ["Type", "Fichier TOML"],
      ["Taille", "24,0 Ko"],
      ["Modifié", "20/12/2025 15:33"],
    ],
    icon: "t:toml:72",
    ...more,
  };
}
