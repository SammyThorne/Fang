// Attaching to markup that a server wrote (Fang task P5.6, decision F44).
//
// The compiler inlines this file after router.js in builds whose pages a server renders, and has
// `mount` call `lrt_hydrate`. The page then has the data that the server rendered with, in a
// `<script id="rt-data">`: { at: the address, data: { component path: [resource states] } }.
//
// While hydrating, `rt_b_make` takes the nodes that are there instead of making them, parent by
// parent. Anything that is not as expected gives up, and the app is mounted as usual.

/** The path of each component by its struct: its place among the components of the one around it. */
const RT_PATHS = new WeakMap();
/** How many components each one has so far. */
const RT_PATH_COUNTS = new Map();

/** The path of a component about to be rendered. @param {any} c */
function rt_path_of(c) {
  let b = RT_BOUNDARY;
  while (b && b.k !== "comp") b = b.bd;
  const outer = b ? RT_PATHS.get(b.v) : "";
  const n = RT_PATH_COUNTS.get(outer) || 0;
  RT_PATH_COUNTS.set(outer, n + 1);
  const path = outer + "/" + c.vt[0].name + n;
  RT_PATHS.set(c.v, path);
  return path;
}

/** A component's resources, each with the type of its state. @param {any} c @returns {any[][]} */
function rt_path_resources(c) {
  const out = [];
  for (const [, prop, td] of c.vt[0].fields) {
    const v = td.k === "struct" ? c.v[prop] : null;
    if (v && v.__res && v.__res.res) out.push([v, td.fields.find((/** @type {any[]} */ f) => f[0] === "current")[2]]);
  }
  return out;
}

/** A value from what `rt_wire` made of it. @param {any} x @param {any} td @returns {any} */
function rt_unwire(x, td) {
  switch (td.k) {
    case "none":
      return undefined;
    case "float":
    case "sized":
      return typeof x === "string" ? Number(x) : x;
    case "list":
    case "frozenlist":
      return x.map((/** @type {any} */ v) => rt_unwire(v, td.elem));
    case "tuple":
      return x.map((/** @type {any} */ v, /** @type {number} */ i) => rt_unwire(v, td.items[i]));
    case "dict":
    case "frozendict": {
      const d = new RtDict(td.key);
      for (const [k, v] of x) d.set(rt_unwire(k, td.key), rt_unwire(v, td.val));
      return d;
    }
    case "opt":
      return x === null ? null : rt_unwire(x, td.inner);
    case "res":
      return x[0] ? { ok: true, v: rt_unwire(x[1], td.ok) } : { ok: false, e: rt_unwire(x[1], td.err) };
    case "struct":
      return new td.cls(...td.fields.map((/** @type {any[]} */ f, /** @type {number} */ i) => rt_unwire(x[i], f[2])));
    case "enum":
      return { t: x[0], f: td.variants[x[0]][1].map((/** @type {any[]} */ f, /** @type {number} */ i) => rt_unwire(x[i + 1], f[1])) };
    default:
      return x;
  }
}

/** Give a component's resources what the server had. @param {any} c @param {Record<string, any[]>} data */
function rt_path_fill(c, data) {
  const states = data[rt_path_of(c)];
  if (states) {
    rt_path_resources(c).forEach(([r, td], i) => {
      if (states[i]) r.current = rt_unwire(states[i], td);
    });
  }
}

/** A page's address as the server knows it: a static server may add a `/` at the end. @param {URL} at */
function rt_hydrate_at(at) {
  return at.pathname.replace(/\/+$/, "") + at.search;
}

/** @param {string} selector @param {any} node */
function rt_hydrate(selector, node) {
  const script = typeof document !== "undefined" && document.getElementById("rt-data");
  const target = script && document.querySelector(selector);
  const { at = null, data = null } = target ? JSON.parse(script.textContent || "{}") : {};
  if (script) script.remove();
  const here = typeof location === "undefined" ? null : new URL(location.href);
  if (!target || !here || rt_hydrate_at(new URL(at, here)) !== rt_hydrate_at(here)) {
    return RT_MARKUP_EXTERNS.lrt_mount(selector, node);
  }
  // The page's code is loaded first: what is there would not match an empty outlet.
  const loads = rt_route_find(here).filter((f) => !f.route.make).map((f) =>
    f.route.load().then((/** @type {any} */ make) => {
      f.route.make = make;
    }));
  const go = () => {
    if (!rt_hydrate_in(target, node, data)) rt_mount_in(target, node);
  };
  if (loads.length) Promise.all(loads).then(go);
  else go();
}

/** @param {Element} target @param {any} node @param {Record<string, any[]>} data */
function rt_hydrate_in(target, node, data) {
  const root = { k: "boundary", fb: rt_root_fallback, cur: /** @type {any} */ (null), bd: null, dead: false, failed: false };
  const saved = [RT_ROOT, RT_MOUNTED, RT_BOUNDARY];
  const make = rt_b_make;
  /** The next node to take in each element. @type {Map<Node, Node | null>} */
  const next = new Map();
  const miss = {};
  /** Set once everything is there, as the server's markup is from before any was. @type {any[]} */
  const refs = [];
  const peek = (/** @type {Node} */ parent) => {
    const n = next.get(parent);
    return n === undefined ? parent.firstChild : n;
  };
  const text = (/** @type {Node} */ parent, /** @type {string} */ s) => {
    /** @type {any} */
    const n = peek(parent);
    if (s === "") {
      // Empty text is not in HTML.
      const made = /** @type {Document} */ (parent.ownerDocument).createTextNode("");
      parent.insertBefore(made, n);
      next.set(parent, n);
      return made;
    }
    if (!n || n.nodeType !== 3 || !n.data.startsWith(s)) throw miss;
    if (n.data.length > s.length) n.splitText(s.length);
    next.set(parent, n.nextSibling);
    return n;
  };
  /** @param {any} d @param {Node} parent @param {Node | null} before @returns {any} */
  const take = (d, parent, before) => {
    d = rt_h_node(d);
    switch (d.h) {
      case "text":
        return { k: "text", n: text(parent, d.text), key: d.key };
      case "raw": {
        const t = document.createElement("template");
        t.innerHTML = d.html;
        const ns = [...t.content.childNodes].map((/** @type {any} */ want) => {
          if (want.nodeType === 3) return text(parent, want.data);
          const n = peek(parent);
          if (!n || !n.isEqualNode(want)) throw miss;
          next.set(parent, n.nextSibling);
          return n;
        });
        return { k: "raw", ns: ns.length ? ns : [text(parent, "")], html: d.html, key: d.key };
      }
      case "frag": {
        const kids = d.kids.map((/** @type {any} */ kid) => take(kid, parent, null));
        return { k: "frag", kids, end: text(parent, ""), key: d.key };
      }
      case "el": {
        /** @type {any} */
        const el = peek(parent);
        if (!el || el.localName !== d.tag) throw miss;
        next.set(parent, el.nextSibling);
        const b = { k: "el", n: el, d, kids: [], effs: null, key: d.key };
        el.$bd = RT_BOUNDARY;
        rt_b_wire_attrs(b, d);
        for (const kid of d.kids) /** @type {any[]} */ (b.kids).push(take(kid, el, null));
        if (peek(el)) throw miss;
        rt_b_wire_controls(b, d);
        if (d.on) rt_b_events(el, d.on);
        if (d.ref) refs.push([b, el, d.ref]);
        return b;
      }
      case "boundary": {
        const b = { k: "boundary", fb: d.fb, cur: /** @type {any} */ (null), bd: RT_BOUNDARY, dead: false, failed: false, key: d.key };
        rt_owned(b, () => {
          b.cur = take({ h: "frag", kids: d.kids }, parent, null);
        });
        return b;
      }
      case "comp":
        rt_path_fill(d.c, data);
        return make(d, parent, before);
      default:
        return make(d, parent, before);
    }
  };
  const fail = rt_b_fail;
  RT_ROOT = target;
  RT_MOUNTED = [];
  RT_BOUNDARY = root;
  // @ts-ignore
  rt_b_make = take;
  // What an effect throws gets here through the boundary it belongs to.
  // @ts-ignore
  rt_b_fail = () => {
    throw miss;
  };
  RT_PATH_COUNTS.clear();
  return rt_root((dispose) => {
    let ok = false;
    try {
      root.cur = rt_untrack(() => rt_batch(() => take(node, target, null)));
      ok = !peek(target);
      if (ok) rt_batch(() => refs.forEach(([b, el, write]) => rt_owned(el.$bd, () => rt_b_ref(b, el, write))));
    } catch {
      // what is there is not what the app shows: it is made again
    }
    const mounted = /** @type {any[]} */ (RT_MOUNTED);
    // @ts-ignore
    rt_b_make = make;
    // @ts-ignore
    rt_b_fail = fail;
    [RT_ROOT, RT_MOUNTED, RT_BOUNDARY] = saved;
    if (ok) rt_b_mount_all(mounted);
    else {
      root.dead = true;
      dispose();
      console.warn("the page's markup is not what the program shows, so it was made again");
    }
    return ok;
  });
}

const RT_HYDRATE_EXTERNS = {
  lrt_hydrate: rt_hydrate,
};

Object.assign(RT_EXTERNS, RT_HYDRATE_EXTERNS);
