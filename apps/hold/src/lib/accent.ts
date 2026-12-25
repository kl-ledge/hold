import { useLayoutEffect } from "react";
import type { AccentName, AccentWorn } from "./snapshot";

/** Hold's accents, Berth's five, each with its light and dark tint (spec lot 6, « Compléments pour la PR 5 »). */
export const ACCENT_TINTS: Record<AccentName, { name: string; light: string; dark: string }> = {
  coral: { name: "Corail", light: "#d6543d", dark: "#f27a63" },
  amber: { name: "Ambre", light: "#b36109", dark: "#f0a43a" },
  sage: { name: "Sauge", light: "#4f7d4a", dark: "#8cc084" },
  blue: { name: "Bleu", light: "#2f63c8", dark: "#7aa2f7" },
  lavender: { name: "Lavande", light: "#7350c4", dark: "#b49cf2" },
};

/**
 * The two tints an accent puts on the page, or `null` for the tokens' own coral.
 * @param accent - What the snapshot says both windows wear.
 * @returns The light and dark tints.
 */
export function accentTints(accent: AccentWorn | undefined): { light: string; dark: string } | null {
  if (!accent || accent.kind === "berthWindowsUnread") return null;
  if (accent.kind === "berth") return { light: accent.light, dark: accent.dark };
  if (accent.name === "coral") return null;
  return ACCENT_TINTS[accent.name];
}

/**
 * Puts the accent on the page's root: `data-accent` and the two tints, which `accent.css` gives to the tokens of the
 * theme in front; coral needs nothing.
 * @param accent - What the snapshot says both windows wear, `undefined` before the first snapshot.
 */
export function useRootAccent(accent: AccentWorn | undefined): void {
  const tints = accentTints(accent);
  const light = tints?.light;
  const dark = tints?.dark;
  useLayoutEffect(() => {
    const root = document.documentElement;
    if (!light || !dark) {
      delete root.dataset.accent;
      root.style.removeProperty("--hold-accent-light");
      root.style.removeProperty("--hold-accent-dark");
      return;
    }
    root.dataset.accent = "worn";
    root.style.setProperty("--hold-accent-light", light);
    root.style.setProperty("--hold-accent-dark", dark);
  }, [light, dark]);
}
