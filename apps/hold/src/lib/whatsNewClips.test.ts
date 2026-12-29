import { expect, test } from "vitest";
import config from "../../vite.config";
import { clipOf } from "./whatsNewClips";

test("a clip that is not in this Hold has no address", () => {
  expect(clipOf("0.0.1", "absent")).toEqual({});
});

// (the CSP lets a media come from the application, never from a data: address)
test("a video is never written in the page as a data: address, however small", () => {
  const inline = (config as { build?: { assetsInlineLimit?: unknown } }).build?.assetsInlineLimit as (file: string) => boolean | undefined;
  expect(inline("/whats-new/0.13.0/bastion.webm")).toBe(false);
  // (the others as Vite does by itself)
  expect(inline("/whats-new/0.13.0/bastion.webp")).toBeUndefined();
});
