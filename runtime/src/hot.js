// @ts-check
// Hot replacement (Fang task P7.3, decision F41): a program's new code takes the place of the old
// while the page stays.
//
// In the dev server the runtime is a module of its own, which stays, and the program's module runs
// again after each edit. What the old code's values refer to (struct classes, type descriptors and
// vtables) is kept by a key that names the type and its fields, and filled again by the new code.
// So a component whose fields are the same gets the new methods, and one whose fields changed is
// another type to its parent, which makes it anew.

/** What programs have registered, by key. @type {Map<string, any>} */
const RT_HOT = new Map();
/** The vtables of the newest code. @type {Set<any>} */
let RT_HOT_LIVE = new Set();
/** What `rt_mount_in` put in the page. @type {{ target: any, root: any }[]} */
let RT_HOT_ROOTS = [];
/** The newest code's `main`, and the types whose values it may hold. @type {{ main: string, types: Record<string, string> } | null} */
let RT_HOT_PROGRAM = null;

/** New code starts. */
function rt_hot_begin() {
  RT_HOT_LIVE = new Set();
  RT_ROUTES.length = 0;
}

/** @template T @param {string} key @param {() => T} make @returns {T} */
function rt_hot_kept(key, make) {
  if (!RT_HOT.has(key)) RT_HOT.set(key, make());
  return RT_HOT.get(key);
}

/** @param {string} key */
function rt_hot_td(key) {
  return rt_hot_kept("type " + key, () => ({}));
}

/** @param {string} key */
function rt_hot_vt(key) {
  const vt = rt_hot_kept("vtable " + key, () => /** @type {any[]} */ ([]));
  vt.length = 0;
  RT_HOT_LIVE.add(vt);
  return vt;
}

/** @param {string} key @param {any} cls */
function rt_hot_class(key, cls) {
  return rt_hot_kept("class " + key, () => cls);
}

/** The components in a block, outer ones first, and whether a boundary shows its fallback.
 * @param {any} b @param {any[]} out @returns {boolean} */
function rt_hot_components(b, out) {
  if (!b) return false;
  let failed = b.failed === true;
  if (b.k === "comp") out.push(b);
  if (b.kids) for (const k of b.kids) failed = rt_hot_components(k, out) || failed;
  if (b.cur) failed = rt_hot_components(b.cur, out) || failed;
  return failed;
}

/** New code is ready: run it, or put it in the place of the old.
 * @param {() => void} run @param {string} main @param {Record<string, string>} types */
function rt_hot_main(run, main, types) {
  const old = RT_HOT_PROGRAM;
  RT_HOT_PROGRAM = { main, types };
  if (!old) return run();
  // Values of a type that changed may be anywhere, and `main` has already run: start again.
  if (!RT_HOT_ROOTS.length || old.main !== main || Object.keys(old.types).some((name) => old.types[name] !== types[name])) return rt_hot_restart(run);
  const all = () => {
    /** @type {any[]} */
    const list = [];
    const failed = RT_HOT_ROOTS.map(({ root }) => rt_hot_components(root, list)).some((x) => x);
    return { list, failed };
  };
  const { list, failed } = all();
  if (failed) return rt_hot_restart(run);
  rt_hot_routes();
  for (const b of list) {
    if (b.dead || !RT_HOT_LIVE.has(b.vt)) continue;
    b.names = null;
    rt_rerun(b.eff);
  }
  if (all().list.some((b) => !RT_HOT_LIVE.has(b.vt))) rt_hot_restart(run);
}

/** The pages being shown, made again only if their type changed. */
function rt_hot_routes() {
  const nav = RT_NAV;
  if (!nav) return;
  const found = rt_route_find(nav.at);
  nav.pages = found.map((f, i) => {
    const page = nav.pages[i];
    const c = rt_untrack(() => f.route.make(f.values));
    return { ...f, c: page && page.c.vt === c.vt && page.route.path === f.route.path ? page.c : c };
  });
  rt_set(nav.sig, nav.sig.v + 1);
}

/** Empty the page and run `main` again. @param {() => void} run */
function rt_hot_restart(run) {
  const roots = RT_HOT_ROOTS;
  RT_HOT_ROOTS = [];
  for (const { target, root } of roots) {
    root.dead = true;
    rt_b_dispose(root.cur);
    target.replaceChildren();
  }
  RT_RESOURCES = null;
  if (RT_NAV) {
    RT_NAV.pages = [];
    rt_nav_to(new URL(location.href), "load");
  }
  run();
}
