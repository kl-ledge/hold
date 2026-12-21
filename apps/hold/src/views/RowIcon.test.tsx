// @vitest-environment jsdom
import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { RowIcon } from "./RowIcon";

afterEach(cleanup);

test("the stand-in stays until the picture has loaded, in a box of the same size", () => {
  const { container } = render(<RowIcon kind="file" size={16} src="http://hold-icon.localhost/t%3Amd%3A16?scale=1" />);
  const box = container.querySelector(".hold-pic") as HTMLElement;
  expect(box.style.width).toBe("16px");
  expect(box.style.height).toBe("16px");
  const img = box.querySelector("img") as HTMLImageElement;
  expect(img.getAttribute("alt")).toBe("");
  // loading: the stand-in shows, the picture does not yet
  expect(box.querySelector("svg")).not.toBeNull();
  expect(box.classList.contains("is-loaded")).toBe(false);
  fireEvent.load(img);
  expect(box.classList.contains("is-loaded")).toBe(true);
  expect(box.querySelector("svg")).toBeNull();
  expect(box.style.width).toBe("16px");
});

test("a picture that does not come leaves the stand-in", () => {
  const { container } = render(<RowIcon kind="dir" size={16} src="http://hold-icon.localhost/x" />);
  const box = container.querySelector(".hold-pic") as HTMLElement;
  fireEvent.error(box.querySelector("img") as HTMLImageElement);
  expect(box.querySelector("img")).toBeNull();
  expect(box.querySelector("svg")).not.toBeNull();
});

test("without a key, only the stand-in", () => {
  const { container } = render(<RowIcon kind="up" size={16} />);
  expect(container.querySelector("img")).toBeNull();
  expect(container.querySelector("svg")).not.toBeNull();
});

test("a tile's picture fits the tile's art box", () => {
  const { container } = render(<RowIcon kind="file" size={56} box={{ width: 96, height: 80 }} src="http://hold-icon.localhost/y" />);
  const box = container.querySelector(".hold-pic") as HTMLElement;
  expect([box.style.width, box.style.height]).toEqual(["96px", "80px"]);
});
