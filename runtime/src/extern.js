// @ts-check
// Calling JavaScript libraries (Fang task P6.2, decision F35): what a function or method declared
// with `@extern(module=...)` does with its arguments and its result.
//
// The compiler inlines this file (everything above the "exports" marker) after router.js. A type
// is a table, as type descriptors are, but with what crossing needs:
//   "int" "float" "bool" "str" "none"
//   { k: "list" | "frozen", e }  { k: "tuple", es }  { k: "dict", e, n (none of its values) }  { k: "opt", e }
//   { k: "func", ps, r, run }  { k: "res", e, err }  { k: "value", td }  { k: "handle" }
//   { k: "struct", name, cls, fields: [[field, JavaScript's name, type, default or null]] }
//   { k: "js", name, cls: () => the class or undefined }

/** A value for JavaScript. @param {any} v @param {any} t @returns {any} */
function rt_to_js(v, t) {
  switch (t.k) {
    case "list":
    case "frozen":
      return v.map((/** @type {any} */ x) => rt_to_js(x, t.e));
    case "tuple":
      return v.map((/** @type {any} */ x, /** @type {number} */ i) => rt_to_js(x, t.es[i]));
    case "dict":
      return Object.fromEntries(v.items().map((/** @type {any[]} */ e) => [e[0], rt_to_js(e[1], t.e)]));
    case "opt":
      return v === null ? undefined : rt_to_js(v, t.e);
    case "func":
      return rt_js_callback(v, t);
    case "res":
      if (v.ok) return rt_to_js(v.v, t.e);
      throw new Error(t.text(v.e));
    case "value":
      return rt_js_json(v, t.td);
    case "handle":
      if (!v.__handle) rt_panic("an element or event that is not in the page cannot be passed to JavaScript");
      return v.__handle;
    case "struct": {
      /** @type {Record<string, any>} */
      const out = {};
      for (const [field, name, type] of t.fields) {
        const x = rt_to_js(v[field], type);
        if (x !== undefined) Object.defineProperty(out, name, { value: x, enumerable: true, writable: true, configurable: true });
      }
      return out;
    }
  }
  return t === "none" ? undefined : v;
}

/** A `json.Value` as the value it stands for. @param {any} v @param {any} td @returns {any} */
function rt_js_json(v, td) {
  switch (td.variants[v.t][0]) {
    case "Null":
      return null;
    case "Array":
      return v.f[0].map((/** @type {any} */ x) => rt_js_json(x, td));
    case "Object":
      return Object.fromEntries(v.f[0].items().map((/** @type {any[]} */ e) => [e[0], rt_js_json(e[1], td)]));
  }
  return v.f[0];
}

/** A function of the program, as JavaScript calls it: its writes are batched, and if it waits it
 * gives a promise. @param {any} fn @param {any} t */
function rt_js_callback(fn, t) {
  return (/** @type {any[]} */ ...args) => {
    const given = t.ps.map((/** @type {any} */ p, /** @type {number} */ i) => rt_from_js(args[i], p, "argument " + (i + 1) + " of a callback", ""));
    const r = t.run ? t.run(() => fn(...given)) : fn(...given);
    return r instanceof Promise ? r.then((x) => rt_to_js(x, t.r)) : rt_to_js(r, t.r);
  };
}

/** What a value is, for a message. @param {any} v */
function rt_js_kind(v) {
  if (v === null || v === undefined) return String(v);
  if (Array.isArray(v)) return "an array";
  if (typeof v === "string") return "the text " + rt_str_repr(v.length > 40 ? v.slice(0, 40) + "..." : v);
  if (typeof v === "number" || typeof v === "boolean") return String(v);
  if (typeof v !== "object") return "a " + typeof v;
  const name = v.constructor && v.constructor.name;
  return name && name !== "Object" ? "a `" + name + "`" : "an object";
}

/** @param {string} what @param {string} path @param {string} wanted @param {any} v @returns {never} */
function rt_js_mismatch(what, path, wanted, v) {
  rt_panic(what + (path ? ", at `" + path.replace(/^\./, "") + "`" : "") + ": expected " + wanted + ", found " + rt_js_kind(v));
}

/** A value from JavaScript. With `what` (debug builds) it is checked against the type.
 * @param {any} v @param {any} t @param {string} what @param {string} path @returns {any} */
function rt_from_js(v, t, what, path) {
  const no = (/** @type {string} */ wanted) => rt_js_mismatch(what, path, wanted, v);
  switch (t) {
    case "none":
      return undefined;
    case "int":
      if (what && !Number.isSafeInteger(v)) no("`int`");
      return v;
    case "float":
      if (what && typeof v !== "number") no("`float`");
      return v;
    case "bool":
      if (what && typeof v !== "boolean") no("`bool`");
      return v;
    case "str":
      if (what && typeof v !== "string") no("`str`");
      return v;
  }
  switch (t.k) {
    case "list":
    case "frozen":
      if (what && !Array.isArray(v)) no("an array");
      return Array.from(v, (x, i) => rt_from_js(x, t.e, what, path + "[" + i + "]"));
    case "tuple":
      if (what && !(Array.isArray(v) && v.length === t.es.length)) no("an array of " + t.es.length);
      return t.es.map((/** @type {any} */ e, /** @type {number} */ i) => rt_from_js(v[i], e, what, path + "[" + i + "]"));
    case "dict": {
      if (what && (typeof v !== "object" || v === null || Array.isArray(v))) no("an object");
      const out = new RtDict(RT_T.str);
      for (const [k, x] of Object.entries(v)) out.set(k, rt_from_js(x, t.e, what, path + "[" + JSON.stringify(k) + "]"));
      return out;
    }
    case "opt":
      return v === null || v === undefined ? null : rt_from_js(v, t.e, what, path);
    case "func":
      if (what && typeof v !== "function") no("a function");
      return (/** @type {any[]} */ ...args) =>
        rt_js_call(what || "a function from JavaScript", t.r, !!what, () => v(...rt_js_args(args, t.ps)));
    case "value":
      return rt_js_value(v, t.td, what, path);
    case "struct": {
      if (what && (typeof v !== "object" || v === null || Array.isArray(v))) no("an object");
      const fields = t.fields.map((/** @type {any[]} */ f) =>
        v[f[1]] === undefined && f[3] ? f[3]() : rt_from_js(v[f[1]], f[2], what, path + "." + f[1]),
      );
      return new t.cls(...fields);
    }
    case "js": {
      if (!what) return v;
      const cls = t.cls();
      const fits = typeof cls === "function" ? v instanceof cls : (typeof v === "object" && v !== null) || typeof v === "function";
      if (!fits) no("a `" + t.name + "`");
      return v;
    }
  }
  return v;
}

/** A value as a `json.Value`. @param {any} v @param {any} td @param {string} what @param {string} path @returns {any} */
function rt_js_value(v, td, what, path) {
  const make = (/** @type {string} */ name, /** @type {any[]} */ ...f) => ({
    t: td.variants.findIndex((/** @type {any[]} */ x) => x[0] === name),
    f,
  });
  if (v === null || v === undefined) return make("Null");
  if (typeof v === "boolean") return make("Bool", v);
  if (typeof v === "number") return Number.isSafeInteger(v) ? make("Int", v) : make("Float", v);
  if (typeof v === "string") return make("Str", v);
  if (Array.isArray(v)) return make("Array", v.map((x, i) => rt_js_value(x, td, what, path + "[" + i + "]")));
  if (typeof v !== "object") {
    if (what) rt_js_mismatch(what, path, "a JSON value", v);
    return make("Null");
  }
  const out = new RtDict(RT_T.str);
  for (const [k, x] of Object.entries(v)) {
    // As in JSON, what is undefined is not there.
    if (x !== undefined) out.set(k, rt_js_value(x, td, what, path + "[" + JSON.stringify(k) + "]"));
  }
  return make("Object", out);
}

/** Arguments for JavaScript. Missing ones at the end are left out, so its own defaults apply.
 * @param {any[]} args @param {any[]} types */
function rt_js_args(args, types) {
  const out = types.map((t, i) => rt_to_js(args[i], t));
  while (out.length && out[out.length - 1] === undefined) out.pop();
  return out;
}

/** Call JavaScript. What it throws is an `Err` if the declared result is a `Result`, and a panic
 * otherwise; a panic in a callback goes through. @param {string} name @param {any} t
 * @param {boolean} checked @param {() => any} call */
function rt_js_call(name, t, checked, call) {
  let v;
  try {
    v = call();
  } catch (e) {
    if (e instanceof RtPanic) throw e;
    const message = e instanceof Error ? e.message : String(e);
    if (t.k === "res") return { ok: false, e: t.err(message) };
    return rt_panic("`" + name + "` threw: " + message);
  }
  const what = checked ? "`" + name + "` gave a value of another type than declared" : "";
  return t.k === "res" ? { ok: true, v: rt_from_js(v, t.e, what, "") } : rt_from_js(v, t, what, "");
}

// --- exports (removed when the compiler inlines this file) ---
export { rt_to_js, rt_from_js, rt_js_call };
