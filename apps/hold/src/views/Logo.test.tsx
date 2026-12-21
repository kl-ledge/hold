// @vitest-environment jsdom
import { cleanup, render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { Logo } from "./Logo";

afterEach(cleanup);

test("uses dedicated pixel grids at 16, 20, 24 and 64 px", () => {
  const cases = [
    [16, "0 0 16 16", "16"],
    [20, "0 0 20 20", "20"],
    [24, "0 0 24 24", "24"],
    [52, "0 0 64 64", "64"],
  ] as const;

  for (const [size, viewBox, grid] of cases) {
    const { container, unmount } = render(<Logo size={size} className="hold-titlebar-icon" />);
    const svg = container.querySelector("svg");
    expect(svg?.getAttribute("aria-hidden")).toBe("true");
    expect(svg?.getAttribute("width")).toBe(String(size));
    expect(svg?.getAttribute("height")).toBe(String(size));
    expect(svg?.getAttribute("viewBox")).toBe(viewBox);
    expect(svg?.getAttribute("data-hold-logo")).toBe(grid);
    expect(svg?.classList.contains("hold-titlebar-icon")).toBe(true);
    unmount();
  }
});
