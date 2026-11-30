// The reactive core (P3.1): `npm test` in runtime/.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  rt_signal, rt_computed, rt_get, rt_set, rt_effect, rt_dispose, rt_batch, rt_untrack, rt_root, rt_on_cleanup,
} from "../src/reactive.js";

test("an effect runs again when a signal it read changes", () => {
  const a = rt_signal(1);
  const seen = [];
  rt_effect(() => seen.push(rt_get(a)));
  rt_set(a, 2);
  rt_set(a, 2); // same value: no run
  rt_set(a, 3);
  assert.deepEqual(seen, [1, 2, 3]);
});

test("diamond dependencies run each node once, without glitches", () => {
  const a = rt_signal(1);
  let bRuns = 0;
  let cRuns = 0;
  const b = rt_computed(() => (bRuns++, rt_get(a) * 2));
  const c = rt_computed(() => (cRuns++, rt_get(a) + 1));
  const seen = [];
  rt_effect(() => seen.push(`${rt_get(b)}/${rt_get(c)}`));
  rt_set(a, 5);
  // Never a mix such as "10/2": the effect sees both new values at once.
  assert.deepEqual(seen, ["2/2", "10/6"]);
  assert.equal(bRuns, 2);
  assert.equal(cRuns, 2);
});

test("a computed value that does not change stops the update", () => {
  const a = rt_signal(1);
  const parity = rt_computed(() => rt_get(a) % 2);
  let runs = 0;
  rt_effect(() => (runs++, rt_get(parity)));
  rt_set(a, 3);
  rt_set(a, 5);
  assert.equal(runs, 1);
  rt_set(a, 4);
  assert.equal(runs, 2);
});

test("computed values are lazy and cached", () => {
  const a = rt_signal(1);
  let runs = 0;
  const double = rt_computed(() => (runs++, rt_get(a) * 2));
  assert.equal(runs, 0);
  assert.equal(rt_get(double), 2);
  assert.equal(rt_get(double), 2);
  assert.equal(runs, 1);
  rt_set(a, 2);
  assert.equal(runs, 1); // nobody is watching: not recomputed until read
  assert.equal(rt_get(double), 4);
  assert.equal(runs, 2);
});

test("a batch runs effects once, after it ends", () => {
  const a = rt_signal(1);
  const b = rt_signal(1);
  const seen = [];
  rt_effect(() => seen.push(rt_get(a) + rt_get(b)));
  rt_batch(() => {
    rt_set(a, 10);
    rt_set(b, 20);
    assert.deepEqual(seen, [2]);
  });
  assert.deepEqual(seen, [2, 30]);
});

test("untrack reads without depending", () => {
  const a = rt_signal(1);
  const b = rt_signal(1);
  let runs = 0;
  rt_effect(() => {
    runs++;
    rt_get(a);
    rt_untrack(() => rt_get(b));
  });
  rt_set(b, 2);
  assert.equal(runs, 1);
  rt_set(a, 2);
  assert.equal(runs, 2);
});

test("dependencies follow the branch taken", () => {
  const flag = rt_signal(true);
  const a = rt_signal("a");
  const b = rt_signal("b");
  const seen = [];
  rt_effect(() => seen.push(rt_get(flag) ? rt_get(a) : rt_get(b)));
  rt_set(b, "B"); // not read yet
  rt_set(flag, false);
  rt_set(a, "A"); // no longer read
  rt_set(b, "BB");
  assert.deepEqual(seen, ["a", "B", "BB"]);
});

test("cleanups run before a rerun and on disposal", () => {
  const a = rt_signal(1);
  const log = [];
  const e = rt_effect(() => {
    const v = rt_get(a);
    log.push(`run ${v}`);
    rt_on_cleanup(() => log.push(`clean ${v}`));
  });
  rt_set(a, 2);
  rt_dispose(e);
  rt_set(a, 3);
  assert.deepEqual(log, ["run 1", "clean 1", "run 2", "clean 2"]);
});

test("a root disposes every effect made inside it", () => {
  const a = rt_signal(1);
  let runs = 0;
  rt_root((dispose) => {
    rt_effect(() => (runs++, rt_get(a)));
    rt_effect(() => (runs++, rt_get(a)));
    dispose();
  });
  rt_set(a, 2);
  assert.equal(runs, 2);
});

test("a disposed effect is not kept alive by the signal it read", async () => {
  const a = rt_signal(1);
  let ref;
  (() => {
    const e = rt_effect(() => rt_get(a));
    ref = new WeakRef(e);
    rt_dispose(e);
  })();
  assert.equal(a.obs.size, 0);
  if (typeof globalThis.gc === "function") {
    await new Promise((r) => setTimeout(r, 0));
    globalThis.gc();
    assert.equal(ref.deref(), undefined);
  }
});

test("effects that write signals settle", () => {
  const a = rt_signal(1);
  const b = rt_signal(0);
  rt_effect(() => rt_set(b, rt_get(a) * 10));
  const seen = [];
  rt_effect(() => seen.push(rt_get(b)));
  rt_set(a, 2);
  assert.deepEqual(seen, [10, 20]);
});
