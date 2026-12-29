import type { ReactNode } from "react";
import type { SectionId } from "./sections";

/** Affichage's eye; Visionneuse wears it too, as in the mockup. */
const EYE = (
  <>
    <path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z" />
    <circle cx="12" cy="12" r="3" />
  </>
);

/** Each section's outline, on a 24 px grid (mockup `docs/mockups/reglages-connexions`, its `I` table). */
const ICONS: Record<SectionId, ReactNode> = {
  general: (
    <>
      <path d="M4 7h10M18 7h2M4 17h2M10 17h10" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="8" cy="17" r="2" />
    </>
  ),
  display: EYE,
  sidebar: <path d="M3 5h18v14H3zM9 5v14" />,
  panes: <path d="M3 5h18v14H3zM12 5v14" />,
  favorites: <path d="m12 3 2.700 5.600 6.200.8-4.500 4.200 1.100 6.100L12 16.800l-5.500 2.900 1.100-6.100L3.100 9.400l6.200-.8z" />,
  copies: <path d="M8 8h12v12H8zM4 16V4h12" />,
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-4-4" />
    </>
  ),
  archives: <path d="M3 7h18v13H3zM3 7l3-4h12l3 4M10 11h4" />,
  viewer: EYE,
  connections: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M3 12h18M12 3c4 5 4 13 0 18M12 3c-4 5-4 13 0 18" />
    </>
  ),
  unsent: <path d="M12 19V6M6 11l6-6 6 6" />,
  keptOld: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </>
  ),
  keys: <path d="M3 6h18v12H3zM7 10h.01M12 10h.01M17 10h.01M8 14h8" />,
  commandLine: <path d="M3 4h18v16H3zM7 9l3 3-3 3M13 15h4" />,
  about: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v6M12 7h.01" />
    </>
  ),
};

/**
 * A section's icon in the list at left, hidden from screen readers: its name says it.
 * @param props - `id`, the section.
 * @returns The drawing.
 */
export function NavIcon({ id }: { id: SectionId }) {
  return (
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
      {ICONS[id]}
    </svg>
  );
}
