// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { AlertLine } from "./AlertLine";

afterEach(cleanup);

test("another Windows error reads as any alert, its path in Geist Mono", () => {
  render(<AlertLine alert={{ before: "Impossible d'ouvrir ", subject: "D:\\Projets\\x", after: " : erreur 1392" }} />);
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toBe("Impossible d'ouvrir D:\\Projets\\x : erreur 1392");
  expect(alert.querySelector(".hold-mono")?.textContent).toBe("D:\\Projets\\x");
});
