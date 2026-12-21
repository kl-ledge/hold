// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src/lib/useSnapshot.ts at fde6d58, adapted for Hold.

import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { intents } from "./ipc";
import type { Snapshot } from "./snapshot";
import { isSnapshot } from "./snapshotGuards";

/** The event Rust publishes each snapshot on. */
export const SNAPSHOT_EVENT = "hold://snapshot";

/** Accepts a payload only if it is a snapshot; logs the rest so a lagging TS mirror is visible. */
function accept(payload: unknown): Snapshot | null {
  if (isSnapshot(payload)) return payload;
  console.error("invalid snapshot rejected", payload);
  return null;
}

/**
 * The latest snapshot published by Rust.
 * Subscribes to the event before asking for the current value, so no
 * update is missed; an event that arrives first wins over the slower reply.
 * @returns The snapshot, or `null` until the first one arrives.
 */
export function useSnapshot(): Snapshot | null {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  useEffect(() => {
    let live = true;
    let fresh = false;
    const unlisten = listen<unknown>(SNAPSHOT_EVENT, (event) => {
      if (!live) return;
      const next = accept(event.payload);
      if (next) {
        fresh = true;
        setSnapshot(next);
      }
    });
    void unlisten.then(() =>
      intents.getSnapshot().then(
        (initial) => {
          if (!live || fresh) return;
          const next = accept(initial);
          if (next) setSnapshot(next);
        },
        (error: unknown) => console.error("get_snapshot failed", error),
      ),
    );
    return () => {
      live = false;
      void unlisten.then((stop) => stop());
    };
  }, []);
  return snapshot;
}
