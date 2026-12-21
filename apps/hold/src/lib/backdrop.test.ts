// @vitest-environment jsdom
import { expect, test } from "vitest";
import { bootBackdrop } from "./backdrop";

test("Mica only when Rust put it behind the window", () => {
  const root = document.createElement("html");
  bootBackdrop("?backdrop=mica", root);
  expect(root.dataset.backdrop).toBe("mica");
  bootBackdrop("", root);
  expect(root.dataset.backdrop).toBe("none");
  bootBackdrop("?backdrop=acrylic", root);
  expect(root.dataset.backdrop).toBe("none");
});
