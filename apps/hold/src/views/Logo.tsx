/**
 * Hold's mark: a workshop filing tray with an open U-notch and two staggered tabs above it
 * (the active tab solid, the second at 55% opacity). Uses dedicated pixel grids at 16, 20 and
 * 24 px so edges stay crisp at title-bar and toolbar sizes, and `currentColor` so the surface
 * picks the coral accent or a single monochrome ink. Decorative: the name sits beside it.
 * @param props - `size` in pixels (default 16); optional `className`.
 * @returns The SVG mark.
 */
export function Logo({ size = 16, className }: { size?: number; className?: string }) {
  if (size <= 16) {
    return (
      <svg aria-hidden="true" width={size} height={size} viewBox="0 0 16 16" className={className} data-hold-logo="16">
        <rect x="2.5" y="2" width="5" height="2.2" rx="1" fill="currentColor" />
        <rect x="8.5" y="2.4" width="5" height="1.8" rx="0.9" fill="currentColor" opacity="0.55" />
        <path
          d="M1 7A1.8 1.8 0 0 1 2.8 5.2H4.6A0.9 0.9 0 0 1 5.5 6.1V6.3A2.5 2.5 0 0 0 10.5 6.3V6.1A0.9 0.9 0 0 1 11.4 5.2H13.2A1.8 1.8 0 0 1 15 7V12.2A1.8 1.8 0 0 1 13.2 14H2.8A1.8 1.8 0 0 1 1 12.2Z"
          fill="currentColor"
        />
      </svg>
    );
  }
  if (size <= 20) {
    return (
      <svg aria-hidden="true" width={size} height={size} viewBox="0 0 20 20" className={className} data-hold-logo="20">
        <rect x="3.5" y="2.5" width="6" height="2.8" rx="1.2" fill="currentColor" />
        <rect x="10.5" y="3" width="6" height="2.3" rx="1.1" fill="currentColor" opacity="0.55" />
        <path
          d="M2 8.8A2 2 0 0 1 4 6.8H5.8A1 1 0 0 1 6.8 7.8V8.1A3.2 3.2 0 0 0 13.2 8.1V7.8A1 1 0 0 1 14.2 6.8H16A2 2 0 0 1 18 8.8V15A2 2 0 0 1 16 17H4A2 2 0 0 1 2 15Z"
          fill="currentColor"
        />
      </svg>
    );
  }
  if (size <= 24) {
    return (
      <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" className={className} data-hold-logo="24">
        <rect x="4" y="3" width="7.5" height="3.2" rx="1.4" fill="currentColor" />
        <rect x="12.5" y="3.6" width="7.5" height="2.6" rx="1.2" fill="currentColor" opacity="0.55" />
        <path
          d="M2 10.2A2.2 2.2 0 0 1 4.2 8H6.8A1.2 1.2 0 0 1 8 9.2V9.5A4 4 0 0 0 16 9.5V9.2A1.2 1.2 0 0 1 17.2 8H19.8A2.2 2.2 0 0 1 22 10.2V18.3A2.2 2.2 0 0 1 19.8 20.5H4.2A2.2 2.2 0 0 1 2 18.3Z"
          fill="currentColor"
        />
      </svg>
    );
  }
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 64 64" className={className} data-hold-logo="64">
      <rect x="11" y="10" width="20" height="8.5" rx="3.5" fill="currentColor" />
      <rect x="34" y="12" width="19" height="6.5" rx="3" fill="currentColor" opacity="0.55" />
      <path
        d="M6 27.5A5.5 5.5 0 0 1 11.5 22H19A3 3 0 0 1 22 25V26.5A8 8 0 0 0 30 34.5H34A8 8 0 0 0 42 26.5V25A3 3 0 0 1 45 22H52.5A5.5 5.5 0 0 1 58 27.5V48.5A5.5 5.5 0 0 1 52.5 54H11.5A5.5 5.5 0 0 1 6 48.5Z"
        fill="currentColor"
      />
    </svg>
  );
}
