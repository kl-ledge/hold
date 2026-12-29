/**
 * The order of the page's intents. Two requests close together may reach Rust in the other order:
 * WebView2 asks leave (`OPTIONS`) before the first request to a command, and again some seconds
 * later, but not before the next one to another command. So one intent is sent at a time, the next
 * once Rust has answered: at once, since its command only queues it.
 *
 * Each has a number, which Rust reads (`src-tauri/src/once.rs`): when an answer is lost, Tauri's script
 * sends the request again, and Rust must not act twice.
 */

import { invoke } from "@tauri-apps/api/core";

/** How long an intent waits for the answer to the one before it, in milliseconds: an answer lost must not stop the keyboard. */
export const PATIENCE = 2000;

/** This page, among those its window loads. */
const PAGE = crypto.randomUUID();
let sent = 0;

const waiting: (() => void)[] = [];
let sending = false;
const idle: (() => void)[] = [];

function next(): void {
  const send = waiting.shift();
  sending = send !== undefined;
  if (send) send();
  else idle.splice(0).forEach((then) => then());
}

/**
 * Waits for the intents sent to be in Hold's queue, a time only: for what ends the page.
 * @param then - Called once, now when no intent is under way, after `PATIENCE` at the latest.
 */
export function afterIntents(then: () => void): void {
  if (!sending) return then();
  let over = false;
  const once = () => {
    clearTimeout(timer);
    if (!over) then();
    over = true;
  };
  const timer = setTimeout(once, PATIENCE);
  idle.push(once);
}

/**
 * Sends an intent after those sent before it.
 * @param command - The command, one that only queues an intent (a plain `fn` in Rust), but for `connection_folder_remove` (`ipc.ts` says why).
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
      // (a plain object: Tauri's script writes the headers in JSON when it sends again)
      const call = invoke<T>(command, args, { headers: { "Hold-Intent": `${PAGE} ${++sent}` } });
      call.then(resolve, reject);
      call.then(done, done);
    });
    if (!sending) next();
  });
}
