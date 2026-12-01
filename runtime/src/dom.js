// Markup in the page (Fang Phases 2 and 3): building the DOM from markup trees and keeping it
// up to date.
//
// The compiler inlines this file after rt.js and reactive.js, so it uses their names freely.
//
// Markup trees ("descriptors") come from the prelude's `__h_` functions:
//   { h: "text", text }   { h: "raw", html }   { h: "frag", kids }
//   { h: "el", tag, attrs: [name, value, ...], kids,
//     dyn: [[index, fn]],       attributes that change: attrs[index] is the name
//     cls: [[name, fn]], sty: [[property, fn]], on: [[event, fn, eventTd | null]],
//     bind: [property, read, write, td], ref: write }
//   { h: "dyn", fn }          a hole that changes: fn gives the markup to show
//   { h: "comp", c }          a component: c is { v, vt } with vt the `Component` vtable
//   { h: "boundary", fb, kids }   an ErrorBoundary
// Any of them may carry `key`.
//
// In the page, each descriptor becomes a block, which owns its DOM nodes and the effects that
// update them. Updating a block with a new descriptor (`rt_b_patch`) changes only what differs,
// and keeps blocks (and component state) whose key or position matches. A component's `render`
// runs in an effect: when a value it read directly changes, it runs again and its markup is
// patched (decision F23); holes and attributes that read values have their own effects.

const RT_SVG_NS = "http://www.w3.org/2000/svg";

/** What the blocks being made belong to: the nearest component, `provide` or ErrorBoundary block.
 * Each links to the one around it with `bd`, up to the app root. @type {any} */
let RT_BOUNDARY = null;
/** Component blocks made during this update, children first: their `mount` runs once the
 * update is done. @type {any[] | null} */
let RT_MOUNTED = null;
/** The element `mount` put the app in, where events are delegated. @type {any} */
let RT_ROOT = null;
/** The value a binding or ref is setting, read by `__h_bind_value` / `__h_ref_value`. @type {any} */
let RT_SETTING = null;

/** Events that do not bubble, so delegation cannot see them: handled on the element. */
const RT_NO_BUBBLE = new Set([
  "focus", "blur", "mouseenter", "mouseleave", "pointerenter", "pointerleave", "load", "error", "scroll", "scrollend",
  "abort", "canplay", "canplaythrough", "durationchange", "emptied", "ended", "loadeddata", "loadedmetadata",
  "loadstart", "pause", "play", "playing", "progress", "ratechange", "seeked", "seeking", "stalled", "suspend",
  "timeupdate", "volumechange", "waiting", "toggle", "cancel", "close", "invalid", "gotpointercapture",
  "lostpointercapture",
]);

/** Struct field names that are JS keywords in DOM property names. */
const RT_DOM_PROPS = /** @type {Record<string, string>} */ ({
  class_: "className", for_: "htmlFor", tabindex: "tabIndex", readonly: "readOnly", maxlength: "maxLength",
  minlength: "minLength", colspan: "colSpan", rowspan: "rowSpan", contenteditable: "contentEditable",
  accesskey: "accessKey", autocomplete: "autocomplete", novalidate: "noValidate", formnovalidate: "formNoValidate",
  usemap: "useMap", crossorigin: "crossOrigin", referrerpolicy: "referrerPolicy", srcset: "srcset",
  inputmode: "inputMode", enterkeyhint: "enterKeyHint", spellcheck: "spellcheck", http_equiv: "httpEquiv",
  accept_charset: "acceptCharset", is_: "is", as_: "as",
});

/** Event struct fields that have other names on DOM events. */
const RT_EVENT_PROPS = /** @type {Record<string, string>} */ ({
  ctrl: "ctrlKey", shift: "shiftKey", alt: "altKey", meta: "metaKey", x: "clientX", y: "clientY",
  page_x: "pageX", page_y: "pageY", delta_x: "deltaX", delta_y: "deltaY", delta_z: "deltaZ",
  pointer_id: "pointerId", pointer_type: "pointerType", is_composing: "isComposing", input_type: "inputType",
  related_key: "relatedTarget",
});

/* ------------------------------------------------------------------ descriptors */

/** A child as a markup tree: a `Html` trait object gives its tree through `__node`
 * (vtable slot 2: the descriptor, Display, then `__node`). @param {any} x */
function rt_h_node(x) {
  while (x && x.vt && !x.h) x = x.vt[2](x.v);
  return x;
}

/** @param {any} node @param {string} name @param {() => string | null} fn */
function rt_h_attr(node, name, fn) {
  node = rt_h_node(node);
  const attrs = node.attrs;
  for (let i = 0; i < attrs.length; i += 2) {
    if (attrs[i] === name && attrs[i + 1] === null) {
      (node.dyn || (node.dyn = [])).push([i, fn]);
      return node;
    }
  }
  attrs.push(name, null);
  (node.dyn || (node.dyn = [])).push([attrs.length - 2, fn]);
  return node;
}

/** A value used as a key: strings, numbers and booleans as they are, other values by their
 * structure. @param {any} key @param {any} td */
function rt_h_keyof(key, td) {
  const t = typeof key;
  if (t === "string" || t === "number" || t === "boolean") return key;
  return rt_key(key, td);
}

/** A closure passed to a markup builder: `f` with the cells it captured, copied when the markup
 * was made (decision F23). Its function and captures are kept for `rt_fn_same`.
 * @param {Function} f @param {{ v: any }[]} cells */
function rt_cl(f, cells) {
  const g = (/** @type {any[]} */ ...args) => f(cells, ...args);
  g.$f = f;
  g.$c = cells;
  return g;
}

/** A `class` value with a file's scope class added (P4.7). @param {string | null} v @param {string} scope */
function rt_scope(v, scope) {
  return v === null || v === "" || v === "\0" ? scope : v + " " + scope;
}

/** The same for a `class` that changes. @param {any} f @param {string} scope */
function rt_scoped(f, scope) {
  return Object.assign(() => rt_scope(f(), scope), { $f: f.$f, $c: f.$c });
}

/** Is `a` the same function as `b`, closing over the same values? Holes made again by a
 * `render` that ran again usually are, and then need not run. @param {any} a @param {any} b */
function rt_fn_same(a, b) {
  if (a === b) return true;
  if (!a || !b || a.$f === undefined || a.$f !== b.$f) return false;
  const x = a.$c;
  const y = b.$c;
  if (x.length !== y.length) return false;
  for (let i = 0; i < x.length; i++) if (x[i].v !== y[i].v) return false;
  return true;
}

/* ------------------------------------------------------------------ rendering to text */

/** @param {string} s */
function rt_h_escape(s) {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/ /g, "&nbsp;");
}

/** As browsers write attribute values (the HTML serialisation algorithm). @param {string} s */
function rt_h_escape_attr(s) {
  return rt_h_escape(s).replace(/"/g, "&quot;");
}

/** The attributes of an element tree, with the changing ones computed. @param {any} node
 * @returns {(string | null)[]} */
function rt_h_attrs(node) {
  const attrs = node.attrs.slice();
  if (node.dyn) for (const [i, fn] of node.dyn) attrs[i + 1] = fn();
  if (node.bind) {
    const [prop, read] = node.bind;
    if (prop === "value") rt_h_set_attr(attrs, "value", String(read()));
    else if (prop === "checked") rt_h_set_attr(attrs, "checked", read() ? "\0" : null);
  }
  if (node.cls) {
    const on = node.cls.filter((/** @type {any} */ c) => c[1]()).map((/** @type {any} */ c) => c[0]);
    if (on.length) {
      const i = attrs.indexOf("class");
      if (i >= 0 && i % 2 === 0 && attrs[i + 1] !== null) attrs[i + 1] = attrs[i + 1] + " " + on.join(" ");
      else rt_h_set_attr(attrs, "class", on.join(" "));
    }
  }
  if (node.sty) {
    const css = node.sty.map((/** @type {any} */ s) => `${s[0]}: ${s[1]()};`).join(" ");
    const i = attrs.indexOf("style");
    if (i >= 0 && i % 2 === 0 && attrs[i + 1] !== null) attrs[i + 1] = attrs[i + 1] + "; " + css;
    else rt_h_set_attr(attrs, "style", css);
  }
  return attrs;
}

/** @param {(string | null)[]} attrs @param {string} name @param {string | null} value */
function rt_h_set_attr(attrs, name, value) {
  for (let i = 0; i < attrs.length; i += 2) {
    if (attrs[i] === name) {
      attrs[i + 1] = value;
      return;
    }
  }
  attrs.push(name, value);
}

/** HTML text for markup. @param {any} node @returns {string} */
function rt_h_render(node) {
  node = rt_h_node(node);
  switch (node.h) {
    case "text":
      return rt_h_escape(node.text);
    case "raw":
      return node.html;
    case "frag":
      return node.kids.map(rt_h_render).join("");
    case "dyn":
      return rt_h_render(node.fn());
    case "comp":
      return rt_owned({ k: "comp", vt: node.c.vt, bd: RT_BOUNDARY }, () => rt_h_render(node.c.vt[2](node.c.v)));
    case "provide":
      return rt_owned({ k: "provide", td: node.td, store: node.store, bd: RT_BOUNDARY }, () => rt_h_render(node.kid));
    case "boundary":
      try {
        return node.kids.map(rt_h_render).join("");
      } catch (e) {
        if (!(e instanceof RtPanic)) throw e;
        return rt_h_render(node.fb(e.message));
      }
    case "el": {
      let out = "<" + node.tag;
      const attrs = node.dyn || node.cls || node.sty || node.bind ? rt_h_attrs(node) : node.attrs;
      for (let i = 0; i < attrs.length; i += 2) {
        const value = attrs[i + 1];
        if (value === null) continue;
        out += " " + attrs[i] + '="' + (value === "\0" ? "" : rt_h_escape_attr(value)) + '"';
      }
      out += ">";
      if (RT_VOID.has(node.tag)) return out;
      return out + node.kids.map(rt_h_render).join("") + "</" + node.tag + ">";
    }
    default:
      return "";
  }
}

/** Run `fn` as part of the component or provider `owner`. @param {any} owner @param {() => any} fn */
function rt_owned(owner, fn) {
  const saved = RT_BOUNDARY;
  RT_BOUNDARY = owner;
  try {
    return fn();
  } finally {
    RT_BOUNDARY = saved;
  }
}

const RT_VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);

/** A URL from a hole: `javascript:` and `vbscript:` URLs, and `data:` URLs other than images,
 * become `about:blank`. @param {string | null} url */
function rt_h_url(url) {
  const compact = (url || "").replace(/[\u0000- ]/g, "").toLowerCase();
  if (/^(javascript|vbscript):/.test(compact)) return "about:blank";
  if (compact.startsWith("data:") && !/^data:image\/(png|gif|jpeg|webp|avif|bmp)[;,]/.test(compact)) return "about:blank";
  return url;
}

/** The same for a URL that changes. @param {any} f */
function rt_url_of(f) {
  return Object.assign(() => rt_h_url(f()), { $f: f.$f, $c: f.$c });
}

/* ------------------------------------------------------------------ blocks */

/** The first DOM node of a block. @param {any} b @returns {Node} */
function rt_b_first(b) {
  switch (b.k) {
    case "text":
    case "el":
      return b.n;
    case "raw":
      return b.ns[0];
    case "frag":
      return b.kids.length ? rt_b_first(b.kids[0]) : b.end;
    default:
      return rt_b_first(b.cur);
  }
}

/** The DOM nodes of a block, in order. @param {any} b @param {Node[]} out */
function rt_b_nodes(b, out) {
  switch (b.k) {
    case "text":
    case "el":
      out.push(b.n);
      break;
    case "raw":
      out.push(...b.ns);
      break;
    case "frag":
      for (const k of b.kids) rt_b_nodes(k, out);
      out.push(b.end);
      break;
    default:
      rt_b_nodes(b.cur, out);
  }
  return out;
}

/** Move a block's nodes before `before`, keeping focus and other element state where the
 * browser can (`moveBefore`). @param {any} b @param {Node} parent @param {Node | null} before */
function rt_b_move(b, parent, before) {
  const p = /** @type {any} */ (parent);
  for (const n of rt_b_nodes(b, [])) {
    if (p.moveBefore && p.isConnected) {
      try {
        p.moveBefore(n, before);
        continue;
      } catch {
        // not movable this way (another document, say): insert it
      }
    }
    parent.insertBefore(n, before);
  }
}

/** Take a block out of the page and stop it. @param {any} b */
function rt_b_remove(b) {
  const nodes = rt_b_nodes(b, []);
  rt_b_dispose(b);
  for (const n of nodes) n.parentNode && n.parentNode.removeChild(n);
}

/** Stop a block: its effects end, and components run `unmount`, parents before children.
 * @param {any} b */
function rt_b_dispose(b) {
  switch (b.k) {
    case "el":
      if (b.effs) for (const e of b.effs) rt_dispose(e);
      b.inputEvents?.abort();
      if (b.d.on) b.n.$on = null;
      if (b.ref) {
        RT_SETTING = null;
        b.ref();
      }
      for (const k of b.kids) rt_b_dispose(k);
      break;
    case "frag":
      for (const k of b.kids) rt_b_dispose(k);
      break;
    case "dyn":
      rt_dispose(b.eff);
      if (b.cur) rt_b_dispose(b.cur);
      break;
    case "comp":
      if (b.dead) return;
      b.dead = true;
      if (b.mounted) {
        rt_b_call(b, () => b.vt[4](b.v));
        if (RT_RESOURCES) RT_RESOURCES.unmount(b);
      }
      rt_dispose(b.eff);
      if (b.cur) rt_b_dispose(b.cur);
      break;
    case "boundary":
    case "provide":
      b.dead = true;
      if (b.cur) rt_b_dispose(b.cur);
      break;
  }
}

/** An effect that belongs to a block: it runs with the boundary and root the block was made
 * with, sends panics to the boundary, and runs the `mount` of components it makes.
 * @param {() => void} fn */
function rt_b_effect(fn) {
  const bd = RT_BOUNDARY;
  const root = RT_ROOT;
  return rt_untrack(() =>
    rt_effect(() => {
      const savedBd = RT_BOUNDARY;
      const savedRoot = RT_ROOT;
      const savedMounted = RT_MOUNTED;
      RT_BOUNDARY = bd;
      RT_ROOT = root;
      const own = savedMounted === null;
      if (own) RT_MOUNTED = [];
      try {
        rt_batch(fn);
      } catch (e) {
        rt_b_fail(bd, e);
      } finally {
        const mounted = RT_MOUNTED;
        RT_BOUNDARY = savedBd;
        RT_ROOT = savedRoot;
        RT_MOUNTED = savedMounted;
        if (own) rt_b_mount_all(/** @type {any[]} */ (mounted));
      }
    }),
  );
}

/** Run the `mount` of components that are now in the page. @param {any[]} list */
function rt_b_mount_all(list) {
  if (!list.length) return;
  rt_batch(() => {
    for (const b of list) {
      if (b.dead) continue;
      b.mounted = true;
      if (RT_RESOURCES) RT_RESOURCES.mount(b);
      rt_b_call(b, () => b.vt[3](b.v));
    }
  });
}

/** Run user code (a handler, `mount` or `unmount`): a panic, now or when it next waits, goes
 * to the boundary. @param {any} bd @param {() => any} fn */
function rt_b_call(bd, fn) {
  const saved = RT_BOUNDARY;
  RT_BOUNDARY = bd;
  try {
    const r = fn();
    if (r && typeof r.then === "function") r.catch((/** @type {any} */ e) => rt_b_fail(bd, e));
  } catch (e) {
    rt_b_fail(bd, e);
  } finally {
    RT_BOUNDARY = saved;
  }
}

/** A panic inside a boundary replaces its content with its fallback; with no boundary, the
 * panic is reported as `main` would report it. @param {any} bd @param {any} e */
function rt_b_fail(bd, e) {
  while (bd && (bd.dead || bd.k !== "boundary")) bd = bd.bd;
  if (!bd) {
    rt_report(e);
    return;
  }
  const message = e instanceof RtPanic ? e.message : String(e && e.message ? e.message : e);
  // Logged as `main` would report it, then the boundary shows its fallback.
  if (e instanceof RtPanic) rt_ewrite("panic: " + e.message + "\n" + (e.where ? "  --> " + e.where + "\n" : ""));
  else console.error(e);
  queueMicrotask(() => {
    if (bd.dead || bd.failed) return;
    bd.failed = true;
    const old = bd.cur;
    const parent = /** @type {Node} */ (rt_b_first(old).parentNode);
    const before = rt_b_first(old);
    const saved = RT_BOUNDARY;
    const savedMounted = RT_MOUNTED;
    RT_BOUNDARY = bd.bd;
    RT_MOUNTED = [];
    try {
      bd.cur = rt_untrack(() => rt_b_make(bd.fb(message), parent, before));
    } catch (e2) {
      RT_BOUNDARY = saved;
      rt_b_fail(bd.bd, e2);
      return;
    } finally {
      const mounted = RT_MOUNTED;
      RT_MOUNTED = savedMounted;
      RT_BOUNDARY = saved;
      rt_b_remove(old);
      rt_b_mount_all(mounted);
    }
  });
}

/** Report a panic nothing caught, in the format `main` uses. @param {any} e */
function rt_report(e) {
  if (e instanceof RtPanic) {
    rt_ewrite("panic: " + e.message + "\n" + (e.where ? "  --> " + e.where + "\n" : ""));
    if (rt_node) process.exitCode = 101;
  } else {
    throw e;
  }
}

/** Make the block for a markup tree and put its nodes in `parent` before `before`.
 * @param {any} d @param {Node} parent @param {Node | null} before @returns {any} */
function rt_b_make(d, parent, before) {
  d = rt_h_node(d);
  const doc = /** @type {Document} */ (parent.ownerDocument || parent);
  switch (d.h) {
    case "text": {
      const n = doc.createTextNode(d.text);
      parent.insertBefore(n, before);
      return { k: "text", n, key: d.key };
    }
    case "raw": {
      const t = doc.createElement("template");
      t.innerHTML = d.html;
      const ns = [...t.content.childNodes];
      if (!ns.length) ns.push(doc.createTextNode(""));
      for (const n of ns) parent.insertBefore(n, before);
      return { k: "raw", ns, html: d.html, key: d.key };
    }
    case "frag": {
      const end = doc.createTextNode("");
      parent.insertBefore(end, before);
      const b = { k: "frag", kids: /** @type {any[]} */ ([]), end, key: d.key };
      for (const kid of d.kids) b.kids.push(rt_b_make(kid, parent, end));
      return b;
    }
    case "el":
      return rt_b_el(d, parent, before, doc);
    case "dyn": {
      const b = { k: "dyn", fn: d.fn, cur: /** @type {any} */ (null), eff: /** @type {any} */ (null), key: d.key };
      b.eff = rt_b_effect(() => {
        const next = b.fn();
        rt_untrack(() => {
          b.cur = b.cur ? rt_b_patch(b.cur, next) : rt_b_make(next, parent, before);
        });
      });
      if (!b.cur) b.cur = rt_b_make({ h: "text", text: "" }, parent, before);
      return b;
    }
    case "comp":
      return rt_b_comp(d, parent, before);
    case "boundary":
      // The descriptor brings its maker, so programs without boundaries leave it out.
    case "provide":
      return d.make(d, parent, before, doc);
    default:
      rt_panic("not markup: " + String(d));
  }
}

/** @param {any} d @param {Node} parent @param {Node | null} before @param {Document} doc */
function rt_b_el(d, parent, before, doc) {
  const svg = d.tag === "svg" || (/** @type {Element} */ (parent).namespaceURI === RT_SVG_NS && parent.nodeName !== "foreignObject");
  const el = /** @type {any} */ (svg ? doc.createElementNS(RT_SVG_NS, d.tag) : doc.createElement(d.tag));
  const b = { k: "el", n: el, d, kids: /** @type {any[]} */ ([]), effs: /** @type {any[] | null} */ (null), key: d.key };
  el.$bd = RT_BOUNDARY;
  rt_b_wire_attrs(b, d);
  for (const kid of d.kids) b.kids.push(rt_b_make(kid, el, null));
  rt_b_wire_controls(b, d);
  if (d.on) rt_b_events(el, d.on);
  if (d.ref) rt_b_ref(b, el, d.ref);
  parent.insertBefore(el, before);
  return b;
}

/** @param {any} b @param {any} d */
function rt_b_wire_attrs(b, d) {
  const el = b.n;
  const attrs = d.attrs;
  let dyn = 0;
  for (let i = 0; i < attrs.length; i += 2) {
    const value = attrs[i + 1];
    if (d.dyn && dyn < d.dyn.length && d.dyn[dyn][0] === i) {
      rt_b_attr_effect(b, el, attrs[i], d.dyn[dyn][1]);
      dyn++;
    } else if (value !== null) {
      el.setAttribute(attrs[i], value === "\0" ? "" : value);
    }
  }
}

/** Bind a select after its options exist. @param {any} b @param {any} d */
function rt_b_wire_controls(b, d) {
  const el = b.n;
  if (d.bind) d.bind[4](b, el, d.bind);
  if (d.cls) for (const [name, fn] of d.cls) rt_b_class(b, el, name, fn);
  if (d.sty) for (const [prop, fn] of d.sty) rt_b_style(b, el, prop, fn);
}

/** @param {any} b @param {any} effect */
function rt_b_own(b, effect) {
  (b.effs || (b.effs = [])).push(effect);
  return effect;
}

/** @param {any} b @param {any} el @param {string} name @param {() => string | null} fn */
function rt_b_attr_effect(b, el, name, fn) {
  const cell = { fn };
  const e = rt_b_own(
    b,
    rt_b_effect(() => {
      const value = cell.fn();
      if (value === null) el.removeAttribute(name);
      else el.setAttribute(name, value === "\0" ? "" : value);
      if (name === "value" && el.value !== value && value !== null) el.value = value;
      else if (name === "checked" || name === "selected") el[name] = value !== null;
    }),
  );
  e.cell = cell;
  e.name = name;
}

/** @param {any} b @param {any} el @param {string} name @param {() => boolean} fn */
function rt_b_class(b, el, name, fn) {
  const cell = { fn };
  const e = rt_b_own(b, rt_b_effect(() => el.classList.toggle(name, !!cell.fn())));
  e.cell = cell;
}

/** @param {any} b @param {any} el @param {string} prop @param {() => string} fn */
function rt_b_style(b, el, prop, fn) {
  const cell = { fn };
  const e = rt_b_own(b, rt_b_effect(() => el.style.setProperty(prop, cell.fn())));
  e.cell = cell;
}

/** Handlers: kept on the element and found by one listener per event type on the root.
 * @param {any} el @param {any[]} handlers */
function rt_b_events(el, handlers) {
  const on = (el.$on = {});
  for (const [type, fn, td] of handlers) {
    on[type] = [fn, td];
    if (RT_NO_BUBBLE.has(type)) {
      const direct = el.$direct || (el.$direct = new Set());
      if (!direct.has(type)) {
        direct.add(type);
        el.addEventListener(type, rt_dispatch_direct);
      }
    } else {
      const root = RT_ROOT || el.ownerDocument;
      const listening = root.$listening || (root.$listening = new Set());
      if (!listening.has(type)) {
        listening.add(type);
        root.addEventListener(type, rt_dispatch);
      }
    }
  }
}

/** The root's listener: run the handlers from the target up to the root. @param {Event} ev */
function rt_dispatch(ev) {
  const root = ev.currentTarget;
  /** @type {any} */
  let n = ev.target;
  while (n && n !== root) {
    const h = n.$on && n.$on[ev.type];
    if (h) {
      rt_handle(n, h, ev);
      if (ev.cancelBubble) return;
    }
    n = n.parentNode;
  }
}

/** @this {any} @param {Event} ev */
function rt_dispatch_direct(ev) {
  const h = this.$on && this.$on[ev.type];
  if (h) rt_handle(this, h, ev);
}

/** Run one handler, its writes batched. `submit` is prevented unless the handler takes the
 * event. @param {any} el @param {any[]} h @param {Event} ev */
function rt_handle(el, h, ev) {
  const [fn, takesEvent] = h;
  if (ev.type === "submit" && !takesEvent) ev.preventDefault();
  rt_b_call(el.$bd, () => rt_batch(() => (takesEvent ? fn(ev) : fn())));
}

/** A DOM event as the handler's event struct (`fang.dom`), field by field. @param {any} ev @param {any} td */
function rt_dom_event(ev, td) {
  if (td.k !== "struct" || !td.cls) return ev;
  const target = ev.target || {};
  const values = td.fields.map((/** @type {any[]} */ f) => {
    const name = f[0];
    if (name === "__handle") return ev;
    if (name === "value" || name === "checked") return rt_dom_conv(target[name], f[2]);
    return rt_dom_conv(ev[RT_EVENT_PROPS[name] || name], f[2]);
  });
  return new td.cls(...values);
}

/** A JS value as a Fang value of the type `td`. @param {any} v @param {any} td @returns {any} */
function rt_dom_conv(v, td) {
  switch (td.k) {
    case "str":
      return v === undefined || v === null ? "" : String(v);
    case "bool":
      return !!v;
    case "int":
      return Math.trunc(Number(v) || 0);
    case "float":
      return Number(v) || 0;
    case "opt":
      return v === undefined || v === null ? null : rt_dom_conv(v, td.inner);
    case "list":
      return v ? [...v].map((x) => rt_dom_conv(x, td.elem)) : [];
    case "struct":
      return v && td.cls ? rt_dom_handle(v, td) : null;
    default:
      return v;
  }
}

/** The `fang.dom` struct for an element (what `ref` gives): its fields read and write the
 * element's properties, and `__handle` is the element. @param {any} el @param {any} td */
function rt_dom_handle(el, td) {
  if (el.$handle && el.$handle.$td === td) return el.$handle;
  const o = Object.create(td.cls.prototype);
  Object.defineProperty(o, "$td", { value: td });
  for (const [name, prop, ftd] of td.fields) {
    if (name === "__handle") {
      Object.defineProperty(o, prop, { value: el });
      continue;
    }
    if (name === "children") {
      Object.defineProperty(o, prop, { get: () => [] });
      continue;
    }
    const domName = RT_DOM_PROPS[name] || name.replace(/_$/, "");
    Object.defineProperty(o, prop, {
      get: () => rt_dom_conv(el[domName], ftd),
      set: (/** @type {any} */ v) => {
        el[domName] = v;
      },
    });
  }
  if (el instanceof Element) el.$handle = o;
  return o;
}

/** `bind:` (P3.8): the element shows the field, and input writes it. Text that is not a number
 * leaves a number field as it was. @param {any} b @param {any} el @param {any[]} bind */
function rt_b_bind(b, el, bind) {
  const cell = { read: bind[1], write: bind[2] };
  const prop = bind[0];
  const td = bind[3];
  const set = (/** @type {any} */ v) => {
    RT_SETTING = v;
    rt_b_call(el.$bd, () => rt_batch(() => cell.write()));
  };
  let first = true;
  const show = rt_b_effect(() => {
    const v = cell.read();
    if (prop === "value") {
      const text = String(v);
      if (td.k === "int" || td.k === "float") {
        if (el.value === "" || Number(el.value) !== v) el.value = text;
      } else if (el.value !== text) el.value = text;
      if (first) el.setAttribute("value", text);
    } else if (prop === "checked") {
      el.checked = !!v;
      if (first) v ? el.setAttribute("checked", "") : el.removeAttribute("checked");
    } else if (prop === "group") {
      el.checked = (td.k === "enum" ? td.variants[v.t][0] : v) === el.value;
    }
    first = false;
  });
  show.cell = cell;
  rt_b_own(b, show);
  b.binding = show;
  const controller = (b.inputEvents = new AbortController());
  const options = { signal: controller.signal };
  if (prop === "value") {
    el.addEventListener(el.localName === "select" ? "change" : "input", () => {
      const text = el.value;
      if (td.k === "int") {
        if (!/^\s*[-+]?\d+\s*$/.test(text)) return;
        set(parseInt(text, 10));
      } else if (td.k === "float") {
        const n = Number(text);
        if (text.trim() === "" || Number.isNaN(n)) return;
        set(n);
      } else set(text);
    }, options);
  } else if (prop === "checked") {
    el.addEventListener("change", () => set(el.checked), options);
  } else if (prop === "group") {
    el.addEventListener("change", () => {
      if (!el.checked) return;
      if (td.k !== "enum") return set(el.value);
      // An enum: the variant the radio's value names (a value naming none is ignored).
      const t = td.variants.findIndex((/** @type {any[]} */ v) => v[0] === el.value);
      if (t >= 0) set({ t, f: [] });
    }, options);
  } else if (prop === "files") {
    el.addEventListener("change", () => set(rt_dom_conv(el.files, td)), options);
  }
}

/** `ref`: the field is set to the element's struct before `mount`, and to None when it goes.
 * @param {any} b @param {any} el @param {() => void} write */
function rt_b_ref(b, el, write) {
  b.ref = write;
  RT_SETTING = el;
  write();
}

/** @param {any} d @param {Node} parent @param {Node | null} before */
function rt_b_comp(d, parent, before) {
  const c = d.c;
  const b = {
    k: "comp", v: c.v, vt: c.vt, cur: /** @type {any} */ (null), eff: /** @type {any} */ (null), key: d.key,
    bd: RT_BOUNDARY, dead: false, mounted: false, last: /** @type {any} */ (null),
  };
  const saved = RT_BOUNDARY;
  RT_BOUNDARY = b;
  b.eff = rt_b_effect(() => {
    const next = b.vt[2](b.v);
    rt_untrack(() => {
      b.cur = b.cur ? rt_b_patch(b.cur, next) : rt_b_make(next, parent, before);
    });
  });
  if (!b.cur) b.cur = rt_b_make({ h: "text", text: "" }, parent, before);
  RT_BOUNDARY = saved;
  if (RT_MOUNTED) RT_MOUNTED.push(b);
  return b;
}

/** @param {any} d @param {Node} parent @param {Node | null} before @param {Document} doc */
function rt_b_boundary(d, parent, before, doc) {
  const b = { k: "boundary", fb: d.fb, cur: /** @type {any} */ (null), bd: RT_BOUNDARY, dead: false, failed: false, key: d.key };
  const saved = RT_BOUNDARY;
  RT_BOUNDARY = b;
  const holder = doc.createDocumentFragment();
  try {
    b.cur = rt_b_make({ h: "frag", kids: d.kids }, holder, null);
  } catch (e) {
    if (!(e instanceof RtPanic)) throw e;
    b.failed = true;
    holder.replaceChildren();
    RT_BOUNDARY = saved;
    b.cur = rt_b_make(b.fb(e.message), holder, null);
  } finally {
    RT_BOUNDARY = saved;
  }
  parent.insertBefore(holder, before);
  return b;
}

/* ------------------------------------------------------------------ patching */

/** Whether block `b` can be updated to show `d`. @param {any} b @param {any} d */
function rt_b_same(b, d) {
  if (b.k !== d.h) return false;
  switch (b.k) {
    case "el":
      return b.d.tag === d.tag;
    case "comp":
      return b.vt === d.c.vt;
    case "boundary":
      return b.fb === d.fb || !b.failed;
    case "provide":
      return b.td === d.td && b.store === d.store;
    default:
      return true;
  }
}

/** Update a block to show `d`, keeping what can be kept. Returns the block now in its place.
 * @param {any} b @param {any} d @returns {any} */
function rt_b_patch(b, d) {
  d = rt_h_node(d);
  if (!rt_b_same(b, d)) {
    const first = rt_b_first(b);
    const nb = rt_b_make(d, /** @type {Node} */ (first.parentNode), first);
    rt_b_remove(b);
    return nb;
  }
  b.key = d.key;
  switch (b.k) {
    case "text":
      if (b.n.data !== d.text) b.n.data = d.text;
      return b;
    case "raw":
      if (b.html !== d.html) {
        const first = rt_b_first(b);
        const nb = rt_b_make(d, /** @type {Node} */ (first.parentNode), first);
        rt_b_remove(b);
        return nb;
      }
      return b;
    case "frag":
      b.kids = rt_b_reconcile(/** @type {Node} */ (b.end.parentNode), b.kids, d.kids, b.end);
      return b;
    case "el":
      return rt_b_patch_el(b, d);
    case "dyn":
      if (!rt_fn_same(b.fn, d.fn)) {
        b.fn = d.fn;
        rt_rerun(b.eff);
      }
      return b;
    case "comp":
      rt_b_props(b, d.c.v);
      return b;
    case "boundary":
      if (!b.failed) rt_b_patch_in(b, { h: "frag", kids: d.kids });
      b.fb = d.fb;
      return b;
    case "provide":
      rt_b_patch_in(b, d.kid);
      return b;
  }
  return b;
}

/** Update what a boundary or provider holds: blocks made meanwhile belong to it. @param {any} b @param {any} d */
function rt_b_patch_in(b, d) {
  const saved = RT_BOUNDARY;
  RT_BOUNDARY = b;
  try {
    b.cur = rt_b_patch(b.cur, d);
  } finally {
    RT_BOUNDARY = saved;
  }
}

/** Corresponding effects must still target the same attribute, class or style.
 * @param {any[][] | undefined} a @param {any[][] | undefined} z */
function rt_b_same_slots(a, z) {
  return a === z || (a && z && a.length === z.length && a.every((x, i) => x[0] === z[i][0]));
}

/** @param {any} b @param {any} d */
function rt_b_patch_el(b, d) {
  const el = b.n;
  const old = b.d;
  const attrs = d.attrs;
  // A branch may change which properties this element controls. Rewire those
  // effects, not the element (or its children, focus and component state).
  const rewire = attrs.length !== old.attrs.length || attrs.some((x, i) => !(i % 2) && (x !== old.attrs[i] ||
    (((x === "class" && d.cls) || (x === "style" && d.sty)) && attrs[i + 1] !== old.attrs[i + 1]))) ||
    !rt_b_same_slots(old.dyn, d.dyn) || !rt_b_same_slots(old.cls, d.cls) || !rt_b_same_slots(old.sty, d.sty) ||
    old.bind?.[0] !== d.bind?.[0] || old.bind?.[3] !== d.bind?.[3];
  if (rewire) {
    if (b.effs) for (const e of b.effs) rt_dispose(e);
    b.effs = null;
    b.inputEvents?.abort();
    b.inputEvents = b.binding = null;
    for (let i = 0; i < old.attrs.length; i += 2) el.removeAttribute(old.attrs[i]);
    if (old.cls) el.removeAttribute("class");
    if (old.sty) el.removeAttribute("style");
    if (old.bind) el.removeAttribute(old.bind[0]);
    rt_b_wire_attrs(b, d);
  } else {
    rt_b_update_attrs(b, d);
  }
  b.kids = rt_b_reconcile(el, b.kids, d.kids, null);
  if (rewire) rt_b_wire_controls(b, d);
  if (d.on || old.on) rt_b_events(el, d.on || []);
  if (!rt_fn_same(b.ref, d.ref)) {
    if (b.ref) { RT_SETTING = null; b.ref(); b.ref = null; }
    if (d.ref) rt_b_ref(b, el, d.ref);
  }
  b.d = d;
  return b;
}

/** Same binding targets: retain the effects and update their inputs. @param {any} b @param {any} d */
function rt_b_update_attrs(b, d) {
  const el = b.n;
  const old = b.d;
  // Fixed attributes.
  const attrs = d.attrs;
  for (let i = 0; i < attrs.length; i += 2) {
    const value = attrs[i + 1];
    if (value === old.attrs[i + 1] || (d.dyn && d.dyn.some((/** @type {any} */ x) => x[0] === i))) continue;
    if (value === null) el.removeAttribute(attrs[i]);
    else el.setAttribute(attrs[i], value === "\0" ? "" : value);
  }
  // Effects, in the order they were made: attributes, binding, classes, styles.
  const fns = [
    ...(d.dyn || []).map((/** @type {any} */ x) => x[1]),
    ...(d.cls || []).map((/** @type {any} */ x) => x[1]),
    ...(d.sty || []).map((/** @type {any} */ x) => x[1]),
  ];
  const effs = (b.effs || []).filter((/** @type {any} */ e) => e.cell && e.cell.fn);
  for (let i = 0; i < effs.length && i < fns.length; i++) {
    if (!rt_fn_same(effs[i].cell.fn, fns[i])) {
      effs[i].cell.fn = fns[i];
      rt_rerun(effs[i]);
    }
  }
  if (d.bind && b.binding) {
    const cell = b.binding.cell;
    const changed = !rt_fn_same(cell.read, d.bind[1]);
    cell.read = d.bind[1];
    cell.write = d.bind[2];
    if (changed) rt_rerun(b.binding);
  }
}

/** A component given new props by its parent: write the ones whose value the parent changed.
 * @param {any} b @param {any} next */
function rt_b_props(b, next) {
  if (next === b.v) return;
  const names = b.names || (b.names = b.vt[5](b.v));
  if (!b.last) {
    b.last = {};
    for (const name of names) b.last[name] = b.v[rt_prop_name(name)];
  }
  rt_batch(() => {
    for (const name of names) {
      const p = rt_prop_name(name);
      const value = next[p];
      if (value !== b.last[name]) {
        b.last[name] = value;
        b.v[p] = value;
      }
    }
  });
}

/** The JS property of a field (the code generator's `prop`). @param {string} name */
function rt_prop_name(name) {
  return RT_CLASHING_PROPS.has(name) ? name + "$" : name;
}

const RT_CLASHING_PROPS = new Set([
  "constructor", "__proto__", "prototype", "hasOwnProperty", "toString", "valueOf", "isPrototypeOf",
  "propertyIsEnumerable", "toLocaleString",
]);

/** Update a list of blocks to show `descs`, inside `parent` before `end`. Keyed lists keep
 * each key's block and move as few as possible (longest increasing subsequence); otherwise
 * blocks are matched by position. @param {Node} parent @param {any[]} old @param {any[]} descs
 * @param {Node | null} end @returns {any[]} */
function rt_b_reconcile(parent, old, descs, end) {
  const n = descs.length;
  const next = new Array(n);
  for (let i = 0; i < n; i++) next[i] = rt_h_node(descs[i]);
  let keyed = n > 0 && old.length > 0;
  for (let i = 0; keyed && i < n; i++) if (next[i].key === undefined) keyed = false;
  for (let i = 0; keyed && i < old.length; i++) if (old[i].key === undefined) keyed = false;
  if (!keyed) {
    const kids = new Array(n);
    const common = Math.min(n, old.length);
    for (let i = 0; i < common; i++) kids[i] = rt_b_patch(old[i], next[i]);
    for (let i = common; i < old.length; i++) rt_b_remove(old[i]);
    const before = end;
    for (let i = common; i < n; i++) kids[i] = rt_b_make(next[i], parent, before);
    return kids;
  }
  /** @type {Map<any, number>} */
  const index = new Map();
  for (let i = 0; i < old.length; i++) index.set(old[i].key, i);
  const kids = new Array(n);
  const from = new Int32Array(n).fill(-1);
  const used = new Uint8Array(old.length);
  for (let i = 0; i < n; i++) {
    const j = index.get(next[i].key);
    if (j !== undefined && !used[j]) {
      used[j] = 1;
      from[i] = j;
    }
  }
  for (let j = 0; j < old.length; j++) if (!used[j]) rt_b_remove(old[j]);
  for (let i = 0; i < n; i++) if (from[i] >= 0) kids[i] = rt_b_patch(old[from[i]], next[i]);
  const stay = rt_lis(from);
  const doc = /** @type {Document} */ (parent.ownerDocument || parent);
  const active = doc.activeElement;
  for (let i = n - 1; i >= 0; i--) {
    const before = i + 1 < n ? rt_b_first(kids[i + 1]) : end;
    if (from[i] < 0) kids[i] = rt_b_make(next[i], parent, before);
    else if (!stay[i]) rt_b_move(kids[i], parent, before);
  }
  // A browser without `moveBefore` blurs a focused element it moves: focus it again.
  if (active && active !== doc.activeElement && active.isConnected && /** @type {any} */ (active).focus) {
    /** @type {HTMLElement} */ (active).focus({ preventScroll: true });
  }
  return kids;
}

/** Which positions are in a longest increasing subsequence of `a` (ignoring -1s): the blocks
 * that can stay where they are. @param {Int32Array} a @returns {Uint8Array} */
function rt_lis(a) {
  const n = a.length;
  const prev = new Int32Array(n);
  /** @type {number[]} */
  const tails = [];
  for (let i = 0; i < n; i++) {
    const v = a[i];
    if (v < 0) continue;
    let lo = 0;
    let hi = tails.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (a[tails[mid]] < v) lo = mid + 1;
      else hi = mid;
    }
    prev[i] = lo > 0 ? tails[lo - 1] : -1;
    tails[lo] = i;
  }
  const stay = new Uint8Array(n);
  let k = tails.length ? tails[tails.length - 1] : -1;
  while (k >= 0) {
    stay[k] = 1;
    k = prev[k];
  }
  return stay;
}

/* ------------------------------------------------------------------ stores and resources */

/** `provide` (P4.3). @param {any} d @param {Node} parent @param {Node | null} before */
function rt_b_provide(d, parent, before) {
  const b = { k: "provide", td: d.td, store: d.store, cur: /** @type {any} */ (null), bd: RT_BOUNDARY, dead: false, key: d.key };
  rt_owned(b, () => {
    b.cur = rt_b_make(d.kid, parent, before);
  });
  return b;
}

/** `use[T]()`: the value of the nearest provided `Store[T]`. @param {any} td */
function rt_use(td) {
  const path = [];
  for (let b = RT_BOUNDARY; b; b = b.bd) {
    if (b.k === "provide" && b.td === td) return b.store.value;
    if (b.k === "comp") path.unshift(b.vt[0].name);
  }
  const name = td.name || td.k;
  rt_panic("use[" + name + "](): no `Store[" + name + "]` is provided" + (path.length ? " to " + path.join(" > ") : ""));
}

/** Continue after a wait as part of `owner`. @template T @param {any} owner @param {T} v */
function rt_at(owner, v) {
  RT_BOUNDARY = owner;
  return v;
}

/** `fn`, run later as part of what is running now. @param {() => any} fn */
function rt_bound(fn) {
  const owner = RT_BOUNDARY;
  return () => rt_owned(owner, fn);
}

/** Set by the first `Resource` a program makes, so programs without one leave it out.
 * @type {null | { mount: (b: any) => void, unmount: (b: any) => void }} */
let RT_RESOURCES = null;

/** A resource's bookkeeping (P4.2): `n` mounted components hold it, `eff` runs its loader, and
 * only the load numbered `turn` may store its result. */
function rt_res_new() {
  RT_RESOURCES = {
    mount: (b) => rt_res_each(b, (r) => {
      if (r.__res.n++ === 0) rt_res_start(r, b);
    }),
    unmount: (b) => rt_res_each(b, (r) => {
      if (--r.__res.n === 0) rt_res_stop(r);
    }),
  };
  return { res: true, n: 0, turn: 0, eff: /** @type {any} */ (null), bd: /** @type {any} */ (null) };
}

/** The resources in a component's fields; the list is kept for `unmount`. @param {any} b @param {(r: any) => void} fn */
function rt_res_each(b, fn) {
  if (!b.res) {
    b.res = [];
    for (const f of b.vt[0].fields) {
      const v = b.v[f[1]];
      if (v && typeof v === "object" && v.__res && v.__res.res) b.res.push(v);
    }
  }
  b.res.forEach(fn);
}

/** Run the loader, now and whenever what it read (before it first waited) changes.
 * @param {any} r @param {any} bd */
function rt_res_start(r, bd) {
  const h = r.__res;
  h.bd = bd;
  h.eff = rt_untrack(() => rt_effect(() => {
    const turn = ++h.turn;
    const load = r.load;
    if (!load) return;
    rt_b_call(bd, () => {
      const done = (/** @type {any} */ x) => {
        if (turn === h.turn) r.current = x.ok ? { t: 1, f: [x.v] } : { t: 2, f: [x.e] };
      };
      const x = load();
      return x && typeof x.then === "function" ? x.then(done) : rt_untrack(() => done(x));
    });
  }));
}

/** @param {any} r */
function rt_res_stop(r) {
  r.__res.turn++;
  rt_dispose(r.__res.eff);
  r.__res.eff = null;
}

/* ------------------------------------------------------------------ externs */

const RT_MARKUP_EXTERNS = {
  /** @param {string} tag @param {(string|null)[]} attrs @param {any[]} kids */
  lrt_h_el: (tag, attrs, kids) => ({ h: "el", tag, attrs, kids: kids.map(rt_h_node) }),
  /** @param {string} text */
  lrt_h_text: (text) => ({ h: "text", text }),
  /** A fragment of one node is that node, so a list item `f'<Row key={k} />'` keeps its key.
   * @param {any[]} kids */
  lrt_h_frag: (kids) => (kids.length === 1 ? rt_h_node(kids[0]) : { h: "frag", kids: kids.map(rt_h_node) }),
  lrt_h_render: rt_h_render,
  lrt_h_url: rt_h_url,
  /** @param {string} html */
  lrt_unsafe_html: (html) => ({ h: "raw", html }),
  /** @param {any} c */
  lrt_h_comp: (c) => ({ h: "comp", c }),
  /** @param {any} fb @param {any[]} kids */
  lrt_h_boundary: (fb, kids) => ({ h: "boundary", fb, kids: kids.map(rt_h_node), make: rt_b_boundary }),
  /** @param {() => any} fn */
  lrt_h_dyn: (fn) => ({ h: "dyn", fn }),
  lrt_h_attr: rt_h_attr,
  /** @param {any} node @param {string} name @param {() => boolean} fn */
  lrt_h_class: (node, name, fn) => {
    node = rt_h_node(node);
    (node.cls || (node.cls = [])).push([name, fn]);
    return node;
  },
  /** @param {any} node @param {string} prop @param {() => string} fn */
  lrt_h_style: (node, prop, fn) => {
    node = rt_h_node(node);
    (node.sty || (node.sty = [])).push([prop, fn]);
    return node;
  },
  /** @param {any} node @param {string} event @param {() => any} fn */
  lrt_h_on0: (node, event, fn) => {
    node = rt_h_node(node);
    (node.on || (node.on = [])).push([event, fn, null]);
    return node;
  },
  /** @param {any} node @param {string} event @param {(e: any) => any} fn @param {any[]} tys */
  lrt_h_on1: (node, event, fn, tys) => {
    node = rt_h_node(node);
    const td = tys[2][0];
    // The handler takes the event struct (built only for programs that take one).
    (node.on || (node.on = [])).push([event, (/** @type {Event} */ ev) => fn(rt_dom_event(ev, td)), true]);
    return node;
  },
  /** @param {any} node @param {string} prop @param {() => any} read @param {() => void} write @param {any[]} tys */
  lrt_h_bind: (node, prop, read, write, tys) => {
    node = rt_h_node(node);
    node.bind = [prop, read, write, tys[2][0], rt_b_bind];
    return node;
  },
  /** @param {any} store @param {any} node @param {any[]} tys */
  lrt_provide: (store, node, _value, tys) => ({ h: "provide", td: tys[2], store, kid: rt_h_node(node), make: rt_b_provide }),
  /** @param {any[]} tys */
  lrt_use: (tys) => rt_use(tys[0]),
  lrt_resource_new: rt_res_new,
  lrt_router_outlet: rt_router_outlet,
  lrt_router_go: rt_router_go,
  lrt_router_current: rt_router_current,
  lrt_router_link: rt_router_link,
  /** @param {any} handle */
  lrt_resource_reload: (handle) => {
    if (handle.eff) rt_rerun(handle.eff);
  },
  lrt_h_bind_value: () => RT_SETTING,
  /** @param {any} node @param {() => void} write */
  lrt_h_ref: (node, write) => {
    node = rt_h_node(node);
    node.ref = write;
    return node;
  },
  /** @param {any[]} tys */
  /** An element or event method (`fang.dom`): nothing on a struct that is not in the page.
   * @param {any} handle @param {string} method */
  lrt_dom_call: (handle, method) => {
    if (handle && typeof handle[method] === "function") handle[method]();
  },
  lrt_h_ref_value: (tys) => {
    const td = tys[0];
    if (RT_SETTING === null) return null;
    return rt_dom_handle(RT_SETTING, td.k === "opt" ? td.inner : td);
  },
  /** @param {any} node @param {any} key @param {any[]} tys */
  lrt_h_key: (node, key, tys) => {
    node = rt_h_node(node);
    node.key = rt_h_keyof(key, tys[1]);
    return node;
  },
  /** `mount(selector, node)`: in a browser, the app replaces the element's content; elsewhere
   * its HTML is printed. @param {string} selector @param {any} node */
  lrt_mount: (selector, node) => {
    const doc = typeof document !== "undefined" ? document : null;
    if (!doc) {
      rt_write(rt_h_render(node) + "\n");
      return;
    }
    const target = doc.querySelector(selector);
    if (!target) rt_panic(`mount(): nothing in the page matches ${rt_str_repr(selector)}`);
    rt_mount_in(/** @type {Element} */ (target), node);
  },
};

/** Put an app in an element, replacing what it held. @param {Element} target @param {any} node */
function rt_mount_in(target, node) {
  target.replaceChildren();
  // The app root is a boundary too: a panic nothing else catches shows a plain message.
  const root = { k: "boundary", fb: rt_root_fallback, cur: /** @type {any} */ (null), bd: null, dead: false, failed: false };
  const savedRoot = RT_ROOT;
  const savedMounted = RT_MOUNTED;
  const savedBd = RT_BOUNDARY;
  RT_ROOT = target;
  RT_MOUNTED = [];
  RT_BOUNDARY = root;
  try {
    root.cur = rt_untrack(() => rt_batch(() => rt_b_make(node, target, null)));
  } catch (e) {
    root.cur = rt_b_make({ h: "text", text: "" }, target, null);
    rt_b_fail(root, e);
  } finally {
    const mounted = RT_MOUNTED;
    RT_ROOT = savedRoot;
    RT_MOUNTED = savedMounted;
    RT_BOUNDARY = savedBd;
    rt_b_mount_all(/** @type {any[]} */ (mounted));
  }
  return root;
}

/** What the app root shows after a panic no `ErrorBoundary` caught. @returns {any} */
function rt_root_fallback() {
  return { h: "el", tag: "p", attrs: ["role", "alert", "class", "fang-panic"], kids: [{ h: "text", text: "Something went wrong." }] };
}

Object.assign(RT_EXTERNS, RT_MARKUP_EXTERNS);
