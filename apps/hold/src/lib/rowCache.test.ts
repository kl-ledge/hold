import { expect, test, vi } from "vitest";
import { PAGE, RowCache, type FetchRows } from "./rowCache";
import type { Refusal, Row, RowsPage } from "./snapshot";

const row = (name: string): Row => [name, "", "1 o", "", "file", null, 0];

/** A fetch whose answers the test hands out by hand, in any order. */
function manual() {
  const calls: { tab: number; generation: number; start: number; count: number; answer: (page: RowsPage | Refusal) => void }[] = [];
  const fetch: FetchRows = (tab, generation, start, count) =>
    new Promise((resolve) => calls.push({ tab, generation, start, count, answer: resolve }));
  /** Answers call `i` with rows named after their generation and index. */
  const serve = async (i: number) => {
    const c = calls[i]!;
    c.answer({ generation: c.generation, start: c.start, rows: Array.from({ length: c.count }, (_, n) => row(`g${c.generation}-${c.start + n}`)) });
    await Promise.resolve();
    await Promise.resolve();
  };
  return { calls, fetch, serve };
}

test("asks for the pages it shows and the next one ahead", () => {
  const { calls, fetch } = manual();
  const cache = new RowCache(fetch, () => {});
  cache.setList("1:D:\\x", 1, 4, 1000);
  cache.ensure(0, 30);
  expect(calls.map((c) => [c.generation, c.start, c.count])).toEqual([
    [4, 0, PAGE],
    [4, PAGE, PAGE],
  ]);
  // already asked: nothing more
  cache.ensure(10, 40);
  expect(calls).toHaveLength(2);
  // further down: the page there and its neighbours
  cache.ensure(300, 330);
  expect(calls.slice(2).map((c) => c.start)).toEqual([2 * PAGE, 3 * PAGE]);
});

test("the last page is cut at the row count, and none is asked past it", () => {
  const { calls, fetch } = manual();
  const cache = new RowCache(fetch, () => {});
  cache.setList("1:D:\\x", 1, 4, 130);
  cache.ensure(100, 129);
  expect(calls.map((c) => [c.start, c.count])).toEqual([
    [0, PAGE],
    [PAGE, 2],
  ]);
});

test("a page that arrives is drawn with its generation", async () => {
  const { fetch, serve } = manual();
  const changed = vi.fn();
  const cache = new RowCache(fetch, changed);
  cache.setList("1:D:\\x", 1, 4, 10);
  cache.ensure(0, 9);
  expect(cache.get(3)).toBeUndefined();
  await serve(0);
  expect(cache.get(3)).toEqual({ row: row("g4-3"), generation: 4 });
  expect(changed).toHaveBeenCalled();
});

test("a stale page is ignored", async () => {
  const { calls, fetch, serve } = manual();
  const cache = new RowCache(fetch, () => {});
  cache.setList("1:D:\\x", 1, 4, 10);
  cache.ensure(0, 9);
  cache.setList("1:D:\\x", 1, 5, 10);
  cache.ensure(0, 9);
  // the old generation's answer comes last: never drawn as generation 5
  await serve(1);
  await serve(0);
  expect(cache.get(0)).toEqual({ row: row("g5-0"), generation: 5 });
  // Rust's refusal is ignored too, and the page asked again with the next generation
  cache.setList("1:D:\\x", 1, 6, 10);
  cache.ensure(0, 9);
  calls[2]!.answer("stale");
  await Promise.resolve();
  cache.setList("1:D:\\x", 1, 7, 10);
  cache.ensure(0, 9);
  expect(calls.map((c) => c.generation)).toEqual([4, 5, 6, 7]);
});

test("a new generation empties the cache: its pages are asked again", async () => {
  const { calls, fetch, serve } = manual();
  const cache = new RowCache(fetch, () => {});
  cache.setList("1:D:\\x", 1, 4, 10);
  cache.ensure(0, 9);
  await serve(0);
  cache.setList("1:D:\\x", 1, 5, 12);
  cache.ensure(0, 11);
  expect(calls.map((c) => [c.generation, c.start])).toEqual([
    [4, 0],
    [5, 0],
  ]);
  // until it comes, the same folder's last rows stand in, marked with their own generation,
  // so that a click on one is dropped by Rust
  expect(cache.get(2)?.generation).toBe(4);
  await serve(1);
  expect(cache.get(2)).toEqual({ row: row("g5-2"), generation: 5 });
});

test("another folder or tab empties everything, with nothing standing in", async () => {
  const { fetch, serve } = manual();
  const cache = new RowCache(fetch, () => {});
  cache.setList("1:D:\\x", 1, 4, 10);
  cache.ensure(0, 9);
  await serve(0);
  cache.setList("1:D:\\y", 1, 5, 10);
  expect(cache.get(2)).toBeUndefined();
  cache.setList("2:D:\\x", 2, 4, 10);
  expect(cache.get(2)).toBeUndefined();
});
