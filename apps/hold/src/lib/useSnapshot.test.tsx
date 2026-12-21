// @vitest-environment jsdom
// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src/lib/useSnapshot.test.tsx at fde6d58, adapted for Hold.
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";

type Handler = (event: { payload: unknown }) => void;
const handlers: Handler[] = [];
const invoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: Handler) => {
    expect(name).toBe("hold://snapshot");
    handlers.push(handler);
    return Promise.resolve(() => {});
  },
}));

import { useSnapshot } from "./useSnapshot";

beforeEach(() => {
  handlers.length = 0;
  invoke.mockReset();
});

test("the current snapshot is asked for after listening", async () => {
  invoke.mockResolvedValue(fixture);
  const { result } = renderHook(() => useSnapshot());
  await waitFor(() => expect(result.current).toEqual(fixture));
  expect(invoke).toHaveBeenCalledWith("get_snapshot");
});

test("an event that comes first wins over the slower reply, and a bad payload is dropped", async () => {
  let reply: (value: unknown) => void = () => {};
  invoke.mockReturnValue(new Promise((resolve) => (reply = resolve)));
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const { result } = renderHook(() => useSnapshot());
  await waitFor(() => expect(handlers).toHaveLength(1));
  const newer = { ...fixture, showHidden: true };
  act(() => handlers[0]!({ payload: newer }));
  act(() => handlers[0]!({ payload: { panes: "x" } }));
  await act(async () => reply(fixture));
  expect(result.current).toEqual(newer);
  expect(error).toHaveBeenCalledWith("invalid snapshot rejected", { panes: "x" });
  error.mockRestore();
});
