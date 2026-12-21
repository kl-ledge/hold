/**
 * Sends an intent without waiting; a failure is logged, and the next snapshot shows what Rust
 * made of it.
 * @param name - The intent, for the log.
 * @param call - Its pending result.
 */
export function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}
