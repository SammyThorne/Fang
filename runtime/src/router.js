// The router (Fang task P4.5): which page the address shows, and moving between addresses.
//
// The compiler inlines this file after dom.js, and adds one entry to RT_ROUTES for each `@route`:
//   { path: "/notes/{id}", fields: [[name, property, td, from]], layout, make, load }
// `from` is 0 for the path, 1 for the query. `make` is given the field values in order (undefined:
// use the default) and gives the component; when the route is a chunk of its own, `load` gives a
// promise of `make`. `layout` is true when the component renders `router.outlet()`.

/** @type {any[]} */
const RT_ROUTES = [];
/** Marks the outlets among the providers, so an outlet can count the ones around it. */
const RT_ROUTE_SLOT = {};
/** @type {any} */
let RT_NAV = null;

/** The router's state, made the first time the program uses it: `pages` is what each outlet
 * shows, outermost first. */
function rt_nav() {
  if (RT_NAV) return RT_NAV;
  const page = typeof document !== "undefined" && typeof location !== "undefined";
  const at = new URL(page ? location.href : "http://localhost/");
  RT_NAV = { at, sig: rt_signal(0), pages: [], turn: 0, key: "", page, watch: null };
  if (page) {
    history.scrollRestoration = "manual";
    addEventListener("popstate", () => rt_nav_to(new URL(location.href), "pop"));
    addEventListener("pagehide", rt_nav_save);
  }
  rt_nav_to(at, "load");
  return RT_NAV;
}

/** Show the address `at`, once the code of its pages has loaded. A navigation started meanwhile
 * replaces this one. @param {URL} at @param {"load" | "pop" | "push"} how */
function rt_nav_to(at, how) {
  const nav = RT_NAV;
  const turn = ++nav.turn;
  const found = rt_route_find(at);
  const loads = found.filter((f) => !f.route.make).map((f) =>
    f.route.load().then((/** @type {any} */ make) => {
      f.route.make = make;
    }));
  if (!loads.length) return rt_nav_show(at, how, found);
  Promise.all(loads).then(
    () => {
      if (turn === nav.turn) rt_nav_show(at, how, found);
    },
    (error) => {
      if (turn !== nav.turn) return;
      // The chunk could not be fetched. Asking the server for the page gives its current code.
      if (how === "push") location.assign(at.href);
      else throw error;
    },
  );
}

/** @param {URL} at @param {"load" | "pop" | "push"} how @param {any[]} found */
function rt_nav_show(at, how, found) {
  const nav = RT_NAV;
  if (nav.page) {
    if (how !== "load") rt_nav_save();
    if (nav.watch) nav.watch();
    // Each history entry has a key, under which its scroll position is kept.
    const fresh = Math.random().toString(36).slice(2);
    const same = at.href === location.href;
    if (how === "push") {
      nav.key = fresh;
      if (same) history.replaceState({ key: fresh }, "");
      else history.pushState({ key: fresh }, "", at.href);
    } else {
      nav.key = history.state && history.state.key;
      if (!nav.key) history.replaceState({ key: (nav.key = fresh) }, "");
    }
  }
  nav.at = at;
  rt_batch(() => {
    nav.pages = found.map((f, i) => {
      const old = nav.pages[i];
      if (!old || old.route !== f.route) return { ...f, c: rt_untrack(() => f.route.make(f.values)) };
      // The same page at another address keeps its state; the fields from the address change.
      f.route.fields.forEach((/** @type {any[]} */ [, prop, td], /** @type {number} */ n) => {
        if (f.values[n] !== old.values[n] && !rt_route_same(f.values[n], old.values[n], td)) {
          const v = f.values[n];
          old.c.v[prop] = v === undefined ? rt_untrack(() => f.route.make(f.values)).v[prop] : v;
        }
      });
      old.values = f.values;
      return old;
    });
    rt_set(nav.sig, nav.sig.v + 1);
  });
  // After the page has changed (the navigation may be inside a handler's batch).
  if (nav.page) queueMicrotask(() => rt_nav_scroll(how));
}

/** @param {any} a @param {any} b @param {any} td */
function rt_route_same(a, b, td) {
  if (a === undefined || b === undefined || a === null || b === null) return a === b;
  const t = td.k === "opt" ? td.inner : td;
  return !!t.jsonString && t.jsonString[0](a) === t.jsonString[0](b);
}

/** Remember how far the entry being left is scrolled. */
function rt_nav_save() {
  try {
    sessionStorage.setItem("scroll:" + RT_NAV.key, scrollX + "," + scrollY);
  } catch {
    // storage is off or full: the position is not restored
  }
}

/** Scroll a page that was just shown: to where it was, to the `#id`, or to the top.
 * @param {string} how */
function rt_nav_scroll(how) {
  const nav = RT_NAV;
  let saved = null;
  try {
    saved = how === "push" ? null : sessionStorage.getItem("scroll:" + nav.key);
  } catch {
    // storage is off
  }
  if (saved) {
    const [x, y] = saved.split(",").map(Number);
    scrollTo(x, y);
    if (Math.abs(scrollY - y) < 2) return;
    // The page is still too short, because it is loading its data: try again as it grows, until
    // the reader scrolls or moves on.
    const grown = new ResizeObserver(() => {
      scrollTo(x, y);
      if (Math.abs(scrollY - y) < 2) stop();
    });
    const events = ["wheel", "touchstart", "keydown", "pointerdown"];
    const stop = () => {
      grown.disconnect();
      nav.watch = null;
      events.forEach((e) => removeEventListener(e, stop));
    };
    nav.watch = stop;
    events.forEach((e) => addEventListener(e, stop, { passive: true }));
    grown.observe(document.body);
    return;
  }
  const id = rt_route_decode(nav.at.hash.slice(1));
  const target = id ? document.getElementById(id) : null;
  if (target) target.scrollIntoView();
  else if (how === "push" || !nav.at.hash) scrollTo(0, 0);
}

/** @param {string} text */
function rt_route_decode(text) {
  try {
    return decodeURIComponent(text);
  } catch {
    return null;
  }
}

/** The segments of a path; empty ones do not count, as in Viper's server. @param {string} path */
function rt_route_parts(path) {
  return path.split("/").filter((s) => s !== "");
}

/** The pages for an address: the layouts around the best match, then the match. @param {URL} at
 * @returns {{ route: any, values: any[] }[]} */
function rt_route_find(at) {
  // Fixed segments are better than `{name}`, that than `{name...}`, and `*` is last. The sort is
  // stable, so routes alike in this are tried in program order.
  const ranked = RT_ROUTES.map((route) => ({ route, rank: rt_route_rank(route.path) }));
  ranked.sort((a, b) => (a.rank < b.rank ? -1 : a.rank > b.rank ? 1 : 0));
  for (const { route } of ranked) {
    const own = rt_route_match(route, at, false);
    if (!own) continue;
    const pages = [];
    for (const r of ranked.slice().reverse()) {
      if (!r.route.layout || r.route === route || !rt_route_inside(route.path, r.route.path)) continue;
      const values = rt_route_match(r.route, at, true);
      if (values) pages.push({ route: r.route, values });
    }
    pages.sort((a, b) => rt_route_parts(a.route.path).length - rt_route_parts(b.route.path).length);
    pages.push({ route, values: own });
    return pages;
  }
  return [];
}

/** @param {string} path */
function rt_route_rank(path) {
  if (path === "*") return "3";
  return rt_route_parts(path).map((s) => (s[0] !== "{" ? "0" : s.endsWith("...}") ? "2" : "1")).join("");
}

/** Whether the route `path` is under the layout `outer`. @param {string} path @param {string} outer */
function rt_route_inside(path, outer) {
  if (outer === "*") return false;
  const o = rt_route_parts(outer);
  if (path === "*") return o.length === 0;
  const p = rt_route_parts(path);
  return o.length < p.length && o.every((s, i) => s === p[i] || (s[0] === "{" && p[i][0] === "{"));
}

/** The values of a route's fields at an address, or null if it does not match.
 * @param {any} route @param {URL} at @param {boolean} prefix */
function rt_route_match(route, at, prefix) {
  /** @type {Record<string, string>} */
  const named = {};
  if (route.path !== "*") {
    const want = rt_route_parts(route.path);
    const got = rt_route_parts(at.pathname);
    let rest = false;
    for (let i = 0; i < want.length; i++) {
      const name = want[i][0] === "{" ? want[i].slice(1, -1) : null;
      rest = !!name && name.endsWith("...");
      if (!rest && i >= got.length) return null;
      const text = rt_route_decode(rest ? got.slice(i).join("/") : got[i]);
      if (text === null) return null;
      if (name) named[rest ? name.slice(0, -3) : name] = text;
      else if (want[i] !== text) return null;
    }
    if (!rest && !prefix && got.length !== want.length) return null;
  }
  const values = [];
  for (const [name, , td, from] of route.fields) {
    const text = from ? at.searchParams.get(name) : named[name];
    const value = text === null ? undefined : rt_route_value(text, td);
    if (value === undefined && !from) return null;
    values.push(value);
  }
  return values;
}

/** Text from an address as a value, or undefined if it is not one. @param {string} text @param {any} td
 * @returns {any} */
function rt_route_value(text, td) {
  if (td.k === "opt") return rt_route_value(text, td.inner);
  if (td.jsonString) {
    const r = td.jsonString[1](text);
    return r.ok ? r.v : undefined;
  }
  switch (td.k) {
    case "str":
      return text;
    case "bool":
      return /^(true|1)$/i.test(text) ? true : /^(false|0)$/i.test(text) ? false : undefined;
    case "float":
      return /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(text) ? Number(text) : undefined;
    default:
      return /^[+-]?\d+$/.test(text) && Number.isSafeInteger(Number(text)) ? Number(text) : undefined;
  }
}

/** `router.outlet()`: the page for this depth of nesting. */
function rt_router_outlet() {
  return { h: "provide", td: RT_ROUTE_SLOT, store: RT_ROUTE_SLOT, kid: { h: "dyn", fn: rt_router_show }, make: rt_b_provide };
}

function rt_router_show() {
  const nav = rt_nav();
  rt_get(nav.sig);
  let depth = -1;
  for (let b = RT_BOUNDARY; b; b = b.bd) if (b.td === RT_ROUTE_SLOT) depth++;
  const page = nav.pages[depth];
  return page ? { h: "comp", c: page.c } : { h: "text", text: "" };
}

/** `router.go(path)`. An address on another site is left to the browser. @param {string} path */
function rt_router_go(path) {
  const nav = rt_nav();
  const at = new URL(rt_h_url(path), nav.at);
  if (nav.page && at.origin !== location.origin) location.assign(at.href);
  else rt_nav_to(at, "push");
}

/** `router.current()`: path, query and `#id`, read as state. */
function rt_router_current() {
  const nav = rt_nav();
  rt_get(nav.sig);
  return [nav.at.pathname, [...nav.at.searchParams], nav.at.hash.slice(1)];
}

/** `Link`: an `<a>` that a plain click follows without loading a page. Clicks that ask for a new
 * tab or window, and links to other sites, are the browser's. @param {string} to @param {string} cls
 * @param {any[]} kids */
function rt_router_link(to, cls, kids) {
  const href = rt_h_url(to);
  const follow = (/** @type {any} */ ev) => {
    if (ev.defaultPrevented || ev.button || ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
    if (new URL(href, location.href).origin !== location.origin) return;
    ev.preventDefault();
    rt_router_go(href);
  };
  const attrs = cls ? ["href", href, "class", cls] : ["href", href];
  return { h: "el", tag: "a", attrs, kids: kids.map(rt_h_node), on: [["click", follow, true]] };
}

/** A route's chunk: its code is a function of the names it shares with the rest of the program.
 * Its stylesheet is put in the page first. @param {Promise<any>} module @param {any} shared */
async function rt_route_chunk(module, shared) {
  const m = await module;
  if (m.css && ![...document.styleSheets].some((s) => s.href === m.css)) {
    await new Promise((resolve, reject) => {
      const link = document.createElement("link");
      link.rel = "stylesheet";
      link.href = m.css;
      link.onload = resolve;
      link.onerror = () => {
        link.remove();
        reject(new Error("cannot load " + m.css));
      };
      document.head.append(link);
    });
  }
  return m.default(shared);
}
