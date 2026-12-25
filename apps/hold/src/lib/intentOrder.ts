/**
 * The order of the page's intents. Two requests close together may reach Rust in the other order:
 * WebView2 asks leave (`OPTIONS`) before the first request to a command, and again some seconds
 * later, but not before the next one to another command. So one intent is sent at a time, the next
 * once Rust has answered: at once, since its command only queues it.
 */

import { invoke } from "@tauri-apps/api/core";

/** How long an intent waits for the answer to the one before it, in milliseconds: an answer lost must not stop the keyboard. */
export const PATIENCE = 2000;

const waiting: (() => void)[] = [];
let sending = false;

function next(): void {
  const send = waiting.shift();
  sending = send !== undefined;
  send?.();
}

/**
 * Sends an intent after those sent before it.
 * @param command - The command, one that only queues an intent (a plain `fn` in Rust).
 * @param args - Its arguments, none when absent.
 * @returns The command's pending result: once it is there, the intent is in Hold's queue.
 */
export function intent<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    waiting.push(() => {
      let over = false;
      const done = () => {
        clearTimeout(timer);
        if (!over) next();
        over = true;
      };
      const timer = setTimeout(done, PATIENCE);
      const call = args === undefined ? invoke<T>(command) : invoke<T>(command, args);
      call.then(resolve, reject);
      call.then(done, done);
    });
    if (!sending) next();
  });
}
