// Rendering in Node.js (Fang task P5.6, decision F44): the `render` that a server module exports.
//
// The compiler inlines this file after hydrate.js. A render runs `main`, whose `mount` gives the
// tree, and makes text of it. Components that hold resources have `mount` called and the resources
// loaded, and the program is rendered again with what they gave, until nothing is left to load.
// The last render used only the program's first state and that data, as the page's own will.

/** The render that is under way: they are done one at a time, as the program's state is global.
 * @type {any} */
let RT_SSR = null;
/** @type {Promise<any>} */
let RT_SSR_LAST = Promise.resolve();
const RT_SSR_TIMEOUT = 10000;

/** A value as JSON can hold it, read back by `rt_unwire`. What has no text form throws.
 * @param {any} v @param {any} td @returns {any} */
function rt_wire(v, td) {
  switch (td.k) {
    case "none":
      return null;
    case "int":
    case "bool":
    case "str":
      return v;
    case "float":
    case "sized":
      return Number.isFinite(v) && !Object.is(v, -0) ? v : Object.is(v, -0) ? "-0" : String(v);
    case "list":
    case "frozenlist":
      return v.map((/** @type {any} */ x) => rt_wire(x, td.elem));
    case "tuple":
      return v.map((/** @type {any} */ x, /** @type {number} */ i) => rt_wire(x, td.items[i]));
    case "dict":
    case "frozendict":
      return v.keys().map((/** @type {any} */ k) => [rt_wire(k, td.key), rt_wire(v.get(k), td.val)]);
    case "opt":
      return v === null ? null : rt_wire(v, td.inner);
    case "res":
      return v.ok ? [true, rt_wire(v.v, td.ok)] : [false, rt_wire(v.e, td.err)];
    case "struct":
      if (!td.cls) break;
      return td.fields.map((/** @type {any[]} */ f) => rt_wire(v[f[1]], f[2]));
    case "enum":
      return [v.t, ...td.variants[v.t][1].map((/** @type {any[]} */ f, /** @type {number} */ i) => rt_wire(v.f[i], f[1]))];
  }
  throw new TypeError("a " + (td.name || td.k) + " cannot be sent to the page");
}

/** @param {any} fn a method @returns whether its body is empty */
function rt_ssr_empty(fn) {
  return /\{\s*\}$/.test(String(fn));
}

/** Start the loads of a component whose data is not here yet. @param {any} c @param {string} path @param {any[][]} resources */
function rt_ssr_load(c, path, resources) {
  const run = RT_SSR;
  const owner = { k: "comp", v: c.v, vt: c.vt, bd: RT_BOUNDARY };
  const note = (/** @type {any} */ e) => run.errors.push(path + ": " + (e && e.message ? e.message : e));
  try {
    const r = rt_owned(owner, () => c.vt[3](c.v));
    if (r && typeof r.then === "function") r.catch(note);
  } catch (e) {
    note(e);
  }
  run.loads.push(Promise.all(resources.map(([r, td]) => {
    if (!r.load) return null;
    return rt_owned(owner, () => Promise.resolve().then(() => rt_owned(owner, () => r.load())).then(
      (x) => {
        const state = x.ok ? { t: 1, f: [x.v] } : { t: 2, f: [x.e] };
        if (!x.ok) note(new Error("its data did not load"));
        try {
          return rt_wire(state, td);
        } catch (e) {
          note(e);
          return null;
        }
      },
      (e) => {
        note(e);
        return null;
      },
    ));
  })).then((states) => {
    run.data[path] = states;
  }));
}

/** The function before `rt_ssr_start`. */
const rt_ssr_text = rt_h_render;

/** `rt_h_render`, noticing what the page would need a script for. @param {any} node */
function rt_ssr_node(node) {
  const run = RT_SSR;
  if (!run) return rt_ssr_text(node);
  node = rt_h_node(node);
  if (node.h === "el" && ((node.on && !node.link) || node.bind || node.ref)) run.script = true;
  if (node.h !== "comp") return rt_ssr_text(node);
  const { v, vt } = node.c;
  const path = rt_path_of(node.c);
  const resources = rt_path_resources(node.c);
  if (resources.length || !rt_ssr_empty(vt[3]) || !rt_ssr_empty(vt[4])) run.script = true;
  const states = run.data[path];
  if (states) resources.forEach(([r, td], i) => states[i] && (r.current = rt_unwire(states[i], td)));
  else if (resources.length) rt_ssr_load(node.c, path, resources);
  return rt_owned({ k: "comp", v, vt, bd: RT_BOUNDARY }, () => rt_ssr_node(vt[2](v)));
}

/** Render one address. @param {() => any} main @param {string} url @param {string} api */
async function rt_ssr_page(main, url, api) {
  const end = Date.now() + RT_SSR_TIMEOUT;
  const given = new URL(url, "http://localhost/");
  const at = new URL("http://localhost/");
  at.pathname = given.pathname;
  at.search = given.search;
  /** @type {any} */
  const run = { api, data: {}, html: null, selector: "", script: false, loads: [], errors: [] };
  for (;;) {
    run.html = null;
    run.script = false;
    run.loads = [];
    RT_PATH_COUNTS.clear();
    RT_NAV = { at, sig: rt_signal(0), pages: [], turn: 0, key: "", page: false, watch: null };
    RT_SSR = run;
    RT_BOUNDARY = null;
    try {
      rt_nav_to(at, "load");
      const result = await main();
      if (result && result.ok === false) throw new Error("`main` failed");
      if (run.html === null) throw new Error("`main` did not call `mount`");
      if (!run.loads.length) break;
      const left = end - Date.now();
      if (left <= 0) throw new Error(`rendering ${at.pathname} took too long`);
      let timer;
      const late = new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error(`rendering ${at.pathname} took too long`)), left);
      });
      await Promise.race([Promise.all(run.loads), late]).finally(() => clearTimeout(timer));
    } finally {
      RT_SSR = null;
      rt_flush();
    }
  }
  const found = RT_ROUTES.length ? rt_route_find(at) : null;
  const status = found && (!found.length || found[found.length - 1].route.path === "*") ? 404 : 200;
  const json = JSON.stringify({ at: at.pathname + at.search, data: run.data }).replace(/</g, "\\u003c");
  return { html: run.html, status, script: run.script, selector: run.selector, data: `<script type="application/json" id="rt-data">${json}</script>`, errors: run.errors };
}

/** @param {() => any} main @param {string} url @param {string} api */
function rt_ssr_render(main, url, api) {
  const next = RT_SSR_LAST.then(() => rt_ssr_page(main, url, api));
  RT_SSR_LAST = next.catch(() => null);
  return next;
}

const RT_SSR_HTTP = RT_EXTERNS.lrt_http_exchange;
const RT_SSR_LINK = rt_router_link;

const RT_SSR_EXTERNS = {
  /** @param {string} selector @param {any} node */
  lrt_hydrate: (selector, node) => {
    const run = RT_SSR;
    if (!run) rt_panic("mount(): the page is already rendered");
    if (run.html !== null) rt_panic("mount() is called twice, which a server cannot render");
    run.selector = selector;
    run.html = rt_untrack(() => rt_h_render(node));
  },
  /** Text that the program asks for is no part of the page. @param {any} node */
  lrt_h_render: (node) => {
    const run = RT_SSR;
    RT_SSR = null;
    try {
      return rt_ssr_text(node);
    } finally {
      RT_SSR = run;
    }
  },
  /** Requests go to the API that the server named. @param {string} method @param {string} url @param {any[]} rest */
  lrt_http_exchange: (method, url, ...rest) => {
    let full = url;
    try {
      const { api } = RT_SSR || { api: "" };
      if (api) full = new URL(url, new URL(rt_http_config.base || "/", api)).href;
    } catch {
      // not an address: the request says so
    }
    return RT_SSR_HTTP(method, full, ...rest);
  },
  /** @param {string} to @param {string} cls @param {any[]} kids */
  lrt_router_link: (to, cls, kids) => Object.assign(RT_SSR_LINK(to, cls, kids), { link: true }),
};

/** Take over from the code that puts markup in a page. */
function rt_ssr_start() {
  // @ts-ignore
  rt_h_render = rt_ssr_node;
  Object.assign(RT_EXTERNS, RT_SSR_EXTERNS);
}
