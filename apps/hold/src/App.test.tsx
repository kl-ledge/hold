// @vitest-environment jsdom
import { render } from "@testing-library/react";
import { expect, test } from "vitest";
import { App } from "./App";

test("the window's root renders", () => {
  const { container } = render(<App />);
  expect(container.firstChild).not.toBeNull();
});
