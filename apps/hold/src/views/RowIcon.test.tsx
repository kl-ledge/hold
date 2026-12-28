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

test("a root is drawn as a drive", () => {
  const { container } = render(<RowIcon kind="root" size={16} />);
  expect(container.querySelector("svg")!.getAttribute("class")).toBe("hold-drive-icon");
});

test("a tile's picture fits the tile's art box", () => {
  const { container } = render(<RowIcon kind="file" size={56} box={{ width: 96, height: 80 }} src="http://hold-icon.localhost/y" />);
  const box = container.querySelector(".hold-pic") as HTMLElement;
  expect([box.style.width, box.style.height]).toEqual(["96px", "80px"]);
});

test("a picture that did not come is asked again by the next listing", () => {
  const src = "http://hold-icon.localhost/m%3Aab%3A96?scale=1";
  const { container, rerender } = render(<RowIcon kind="file" size={56} generation={3} src={src} />);
  fireEvent.error(container.querySelector("img") as HTMLImageElement);
  expect(container.querySelector("img")).toBeNull();
  rerender(<RowIcon kind="file" size={56} generation={3} src={src} />);
  expect(container.querySelector("img")).toBeNull();
  rerender(<RowIcon kind="file" size={56} generation={4} src={src} />);
  expect(container.querySelector("img")).not.toBeNull();
});

test("a picture painted in device pixels is laid out at its size in CSS pixels", () => {
  const src = "http://hold-icon.localhost/t%3A.folder%3A72?scale=2";
  const { container } = render(<RowIcon kind="dir" size={72} box={{ width: 96, height: 80 }} scale={2} src={src} />);
  expect(container.querySelector("img")?.getAttribute("srcset")).toBe(`${src} 2x`);
});

test("an S3 prefix is a dashed folder; a folder, or a file flagged so, keeps its own", () => {
  const drawn = render(<RowIcon kind="dir" size={16} prefix src="http://hold-icon.localhost/d%3A16?scale=1" />).container;
  // (no shell picture over it)
  expect(drawn.querySelector("img")).toBeNull();
  const prefix = drawn.querySelector("svg");
  expect(prefix?.getAttribute("class")).toBe("hold-icon-prefix");
  expect(prefix?.getAttribute("stroke-dasharray")).toBe("3 2");
  cleanup();
  expect(
    render(<RowIcon kind="dir" size={16} />)
      .container.querySelector("svg")
      ?.getAttribute("class"),
  ).toBe("hold-icon-folder");
  cleanup();
  expect(
    render(<RowIcon kind="file" size={16} prefix />)
      .container.querySelector("svg")
      ?.getAttribute("class"),
  ).toBe("hold-icon-file");
});
