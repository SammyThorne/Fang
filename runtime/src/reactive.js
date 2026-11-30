// @ts-check
// Fine-grained reactivity (Fang task P3.1): signals, computed values, effects, batching.
//
// The compiler inlines this file (everything above the "exports" marker) after rt.js. Struct
// fields and collections in a program with components are signal-backed (decision F23):
// reading one inside an effect or computed value records a dependency, and writing it marks
// the dependents stale. Effects run again once the outermost batch ends.
//
// The algorithm is push-pull with three states, as in Reactively and SolidJS 2: a write marks
// direct observers DIRTY and theirs CHECK; a node in CHECK refreshes its sources first and only
// runs if one of them really changed. That makes updates glitch-free (no effect sees a mix of
// old and new values) and lazy (a computed value nobody reads never runs).
//
// The API is shaped like the TC39 Signals proposal's (State, Computed, an effect on top), so it
// can be swapped for the platform's later.

const RT_CLEAN = 0;
const RT_CHECK = 1;
const RT_DIRTY = 2;
const RT_DEAD = 3;

/**
 * A node of the dependency graph: a signal (no `fn`), a computed value, or an effect.
 * @typedef {{ v: any, fn: ((old: any) => any) | null, st: number, src: RtNode[] | null,
 *   obs: Set<RtNode> | null, eff: boolean, id: number, ep: number, lk: number, m: number, cl: (() => void)[] | null }} RtNode
 */

/** The node whose function is running: reads are recorded as its sources. @type {RtNode | null} */
let RT_OBS = null;
let rt_batch_n = 0;
let rt_running_effects = false;
let rt_ids = 0;
let rt_epoch = 0;
/** Effects that are stale. @type {RtNode[]} */
let rt_queue = [];
/** The scope collecting effects made by `rt_root`, for disposing them together. @type {RtNode[] | null} */
let RT_SCOPE = null;

/** @param {any} v @param {((old: any) => any) | null} fn @param {boolean} eff @returns {RtNode} */
function rt_node_new(v, fn, eff) {
  return { v, fn, st: fn ? RT_DIRTY : RT_CLEAN, src: fn ? [] : null, obs: null, eff, id: ++rt_ids, ep: 0, lk: 0, m: 0, cl: null };
}

/** A signal holding `v`. @param {any} v */
function rt_signal(v) {
  return rt_node_new(v, null, false);
}

/** A cached value computed by `fn`, recomputed lazily when a source changes. @param {() => any} fn */
function rt_computed(fn) {
  return rt_node_new(undefined, fn, false);
}

/** Record that the running node reads `n`. @param {RtNode} n */
function rt_link(n) {
  const o = RT_OBS;
  if (!o || n.lk === o.ep) return;
  n.lk = o.ep;
  /** @type {RtNode[]} */ (o.src).push(n);
  (n.obs || (n.obs = new Set())).add(o);
}

/** The value of a signal or computed value, recording the dependency. @param {RtNode} n */
function rt_get(n) {
  if (n.fn) rt_fresh(n);
  if (RT_OBS) rt_link(n);
  return n.v;
}

/** Write a signal. Dependents run when the outermost batch ends (at once outside a batch).
 * @param {RtNode} n @param {any} v */
function rt_set(n, v) {
  if (n.v === v) return;
  n.v = v;
  rt_changed(n);
}

/** Tell the observers of `n` that it changed. @param {RtNode} n */
function rt_changed(n) {
  if (n.obs) for (const o of n.obs) rt_stale(o, RT_DIRTY);
  if (rt_batch_n === 0) rt_run_effects();
}

/** @param {RtNode} n @param {number} state */
function rt_stale(n, state) {
  if (n.st >= state) return;
  const was = n.st;
  n.st = state;
  if (was !== RT_CLEAN) return;
  if (n.eff) rt_queue.push(n);
  else if (n.obs) for (const o of n.obs) rt_stale(o, RT_CHECK);
}

/** Bring a computed value or effect up to date. @param {RtNode} n */
function rt_fresh(n) {
  if (n.st === RT_CHECK) {
    for (const s of /** @type {RtNode[]} */ (n.src)) {
      if (s.fn) rt_fresh(s);
      if (/** @type {number} */ (n.st) === RT_DIRTY) break;
    }
    if (n.st === RT_CHECK) n.st = RT_CLEAN;
  }
  if (n.st === RT_DIRTY) rt_run(n);
}

/** Run a node's function, recording what it reads. @param {RtNode} n */
function rt_run(n) {
  const old = /** @type {RtNode[]} */ (n.src);
  rt_cleanup(n);
  n.src = [];
  n.ep = ++rt_epoch;
  const saved = RT_OBS;
  RT_OBS = n;
  let v;
  try {
    v = /** @type {(old: any) => any} */ (n.fn)(n.v);
  } finally {
    RT_OBS = saved;
    const ep = n.ep;
    for (const s of n.src) s.m = ep;
    for (const s of old) if (s.m !== ep && s.obs) s.obs.delete(n);
    if (n.st !== RT_DEAD) n.st = RT_CLEAN;
  }
  if (!n.eff && v !== n.v) {
    n.v = v;
    if (n.obs) for (const o of n.obs) if (o.st === RT_CHECK) o.st = RT_DIRTY;
  }
}

/** Run the stale effects, oldest (outermost) first, until none are left. */
function rt_run_effects() {
  if (rt_running_effects) return;
  rt_running_effects = true;
  try {
    while (rt_queue.length) {
      const queue = rt_queue;
      rt_queue = [];
      if (queue.length > 1) queue.sort((a, b) => a.id - b.id);
      for (const n of queue) if (n.st !== RT_DEAD && n.st !== RT_CLEAN) rt_fresh(n);
    }
  } finally {
    rt_running_effects = false;
  }
}

/** An effect: runs `fn` now and again whenever what it read changes. @param {() => void} fn */
function rt_effect(fn) {
  const n = rt_node_new(undefined, fn, true);
  if (RT_SCOPE) RT_SCOPE.push(n);
  rt_run(n);
  return n;
}

/** Run `fn` again now (its function was replaced). @param {RtNode} n */
function rt_rerun(n) {
  if (n.st === RT_DEAD) return;
  n.st = RT_DIRTY;
  rt_fresh(n);
}

/** Stop an effect or computed value: it forgets its sources and runs its cleanups. @param {RtNode} n */
function rt_dispose(n) {
  if (n.st === RT_DEAD) return;
  n.st = RT_DEAD;
  rt_cleanup(n);
  if (n.src) for (const s of n.src) if (s.obs) s.obs.delete(n);
  n.src = [];
}

/** Run `fn` when the running effect runs again or is disposed. @param {() => void} fn */
function rt_on_cleanup(fn) {
  if (RT_OBS) (RT_OBS.cl || (RT_OBS.cl = [])).push(fn);
}

/** @param {RtNode} n */
function rt_cleanup(n) {
  const cl = n.cl;
  if (!cl) return;
  n.cl = null;
  for (const f of cl) f();
}

/** Run `fn` with writes held until it returns: effects run once, after it. @template T @param {() => T} fn @returns {T} */
function rt_batch(fn) {
  rt_batch_n++;
  try {
    return fn();
  } finally {
    if (--rt_batch_n === 0) rt_run_effects();
  }
}

/** Run `fn` without recording what it reads. @template T @param {() => T} fn @returns {T} */
function rt_untrack(fn) {
  const saved = RT_OBS;
  RT_OBS = null;
  try {
    return fn();
  } finally {
    RT_OBS = saved;
  }
}

/** Run `fn(dispose)`, where `dispose` stops every effect made inside it. @template T
 * @param {(dispose: () => void) => T} fn @returns {T} */
function rt_root(fn) {
  const saved = RT_SCOPE;
  /** @type {RtNode[]} */
  const scope = [];
  RT_SCOPE = scope;
  try {
    return fn(() => {
      for (const n of scope) rt_dispose(n);
      scope.length = 0;
    });
  } finally {
    RT_SCOPE = saved;
  }
}

/* ---- state: struct fields and collections (P3.3) ----------------------------------------
 * A struct class in a program with components keeps field i in `this.$i` and creates the
 * field's signal in `this.$t[i]` the first time an effect reads it. A list, dict or set gets
 * one signal, `$s`, for changes to its items. */

/** The running node reads field `i` of struct `o`. @param {any} o @param {number} i */
function rt_track(o, i) {
  const t = o.$t || (o.$t = []);
  rt_link(t[i] || (t[i] = rt_signal(undefined)));
}

/** Field `i` of struct `o` was written. @param {any} o @param {number} i */
function rt_wrote(o, i) {
  const t = o.$t;
  if (t && t[i]) rt_changed(t[i]);
}

/**
 * The field accessors of a struct with many fields (the `fang.dom` element structs), made here
 * instead of written out in the class. Each behaves like the written-out ones.
 * @param {Function} cls @param {string[]} names @param {number[]} collections the indices of
 * list, dict and set fields
 */
function rt_fields(cls, names, collections) {
  names.forEach((name, i) => {
    const k = "$" + i;
    const c = collections.includes(i);
    Object.defineProperty(cls.prototype, name, {
      /** @this {any} */
      get() {
        const v = this[k];
        if (RT_OBS) {
          rt_track(this, i);
          if (c) rt_track_c(v);
        }
        return v;
      },
      /** @this {any} @param {any} v */
      set(v) {
        if (this[k] !== v) {
          this[k] = v;
          rt_wrote(this, i);
        }
      },
      configurable: true,
    });
  });
}

/** Read a collection (including through a local alias) and return it unchanged. @param {any} c */
function rt_track_c(c) {
  if (RT_OBS && c !== null && typeof c === "object") rt_link(c.$s || (c.$s = rt_signal(undefined)));
  return c;
}

/** The items of a collection changed. @param {any} c */
function rt_touch(c) {
  if (c.$s) rt_changed(c.$s);
}

// --- exports (removed when the compiler inlines this file) ---
export {
  rt_signal, rt_computed, rt_get, rt_set, rt_effect, rt_dispose, rt_batch, rt_untrack, rt_root, rt_on_cleanup,
  rt_rerun, rt_track, rt_wrote, rt_track_c, rt_touch,
};
