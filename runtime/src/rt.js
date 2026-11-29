// @ts-check
// The JavaScript runtime that compiled programs run on (docs/plan/phase-1-core-to-js.md).
//
// The compiler inlines everything above the "exports" marker at the end of this file into each
// program, so every name here starts with `rt_` (or `RT_`) to stay clear of generated names.
// The export list after the marker is for the runtime's own tests.
//
// Value representations (decision F7 and docs/spec "How Fang maps to JavaScript"):
//   int, float, sized numbers -> number          bool -> boolean        str -> string
//   None (no value) -> undefined                 T? -> the T, or null for None
//   list, tuple[T, ...] -> Array                 tuple[A, B] -> Array
//   dict, set (a dict with None values), frozendict -> RtDict
//   struct -> instance of a generated class      enum -> { t: variant index, f: [fields] }
//   Result -> { ok: true, v } or { ok: false, e }
//   trait object -> { v: value, vt: vtable }, where vtable = [type descriptor,
//     ...vtables of the trait's required traits, ...methods]
//   function value -> JS function
//
// Type descriptors ("td") tell the generic helpers (display, equality, ordering, hashing,
// copying) how to treat a value: { k: kind, ... }.

/* ------------------------------------------------------------------ panics and output */

class RtPanic extends Error {
  /** @param {string} message @param {string} [where] */
  constructor(message, where) {
    super(message);
    this.where = where || "";
  }
}

/** @param {string} message @param {string} [where] @returns {never} */
function rt_panic(message, where) {
  throw new RtPanic(message, where);
}

const rt_node = typeof process !== "undefined" && !!(process.stdout && process.stdout.write);
let rt_buffer = "";

/** @param {string} text */
function rt_write(text) {
  rt_buffer += text;
  if (rt_buffer.length > 1 << 16) rt_flush();
}

function rt_flush() {
  if (rt_buffer === "") return;
  if (rt_node) process.stdout.write(rt_buffer);
  else console.log(rt_buffer.replace(/\n$/, ""));
  rt_buffer = "";
}

/** @param {string} text */
function rt_ewrite(text) {
  if (rt_node) process.stderr.write(text);
  else console.error(text);
}

/** Run `main`, which is `async` when it waits (P1.9). A panic prints its message and ends the
 * program with status 101; a main that is still waiting when nothing else can run is a deadlock.
 * @param {() => any} main @param {any} [resultTd] the type descriptor when main returns a Result */
function rt_main(main, resultTd) {
  let finished = false;
  const done = (/** @type {any} */ result) => {
    finished = true;
    rt_flush();
    if (resultTd && result && result.ok === false) {
      rt_ewrite("error: " + rt_error_text(result.e, resultTd.err) + "\n");
      if (rt_node) process.exitCode = 1;
    }
  };
  const fail = (/** @type {any} */ error) => {
    finished = true;
    rt_flush();
    if (error instanceof RtPanic) {
      rt_ewrite("panic: " + error.message + "\n" + (error.where ? "  --> " + error.where + "\n" : ""));
      if (rt_node) process.exitCode = 101;
    } else if (error instanceof RangeError && /call stack/.test(error.message)) {
      rt_ewrite("panic: stack overflow\n  the program ran out of stack, which is usually a function that calls itself without end\n");
      if (rt_node) process.exitCode = 101;
    } else {
      throw error;
    }
  };
  let result;
  try {
    result = main();
  } catch (error) {
    fail(error);
    return;
  }
  if (!(result instanceof Promise)) {
    done(result);
    return;
  }
  if (rt_node) {
    process.once("beforeExit", () => {
      if (finished) return;
      rt_flush();
      rt_ewrite("panic: deadlock: main is waiting, and no task can run\n");
      process.exitCode = 101;
    });
  }
  result.then(done, fail);
}

/** `?`: an early return through any number of expression levels, caught by the function. */
class RtReturn {
  /** @param {any} value */
  constructor(value) {
    this.value = value;
  }
}

/** @param {any} r @param {(e: any) => any} [convert] */
function rt_try_result(r, convert) {
  if (r.ok) return r.v;
  throw new RtReturn({ ok: false, e: convert ? convert(r.e) : r.e });
}

/** @param {any} o */
function rt_try_option(o) {
  if (o !== null) return o;
  throw new RtReturn(null);
}

/** Debug builds: an `int` result must be exact (decision F7). @param {number} n */
function rt_ci(n) {
  if (!Number.isSafeInteger(n)) rt_panic("integer overflow: the result is outside ±(2**53 - 1)");
  return n;
}

/* ------------------------------------------------------------------ type descriptors */

const RT_T = {
  none: { k: "none" },
  bool: { k: "bool" },
  int: { k: "int" },
  float: { k: "float" },
  str: { k: "str" },
  func: { k: "func" },
  dyn: { k: "dyn" },
  opaque: { k: "opaque" },
};

/** Whether a dict with these keys can use a JS Map directly. @param {any} td */
function rt_prim_key(td) {
  return td.k === "int" || td.k === "str" || td.k === "bool" || td.k === "sized";
}

/* ------------------------------------------------------------------ dicts and sets */

class RtDict {
  /** @param {any} keyTd */
  constructor(keyTd) {
    this.ktd = keyTd;
    this.prim = rt_prim_key(keyTd);
    /** @type {Map<any, any>} for primitive keys: key -> value; otherwise canonical key -> [key, value] */
    this.m = new Map();
  }
  get size() {
    return this.m.size;
  }
  /** @param {any} k */
  has(k) {
    return this.m.has(this.prim ? k : rt_key(k, this.ktd));
  }
  /** @param {any} k @returns {any} the value, or undefined */
  get(k) {
    if (this.prim) return this.m.get(k);
    const entry = this.m.get(rt_key(k, this.ktd));
    return entry === undefined ? undefined : entry[1];
  }
  /** @param {any} k @param {any} v */
  set(k, v) {
    if (this.prim) this.m.set(k, v);
    else {
      const c = rt_key(k, this.ktd);
      const entry = this.m.get(c);
      if (entry) entry[1] = v;
      else this.m.set(c, [k, v]);
    }
    return this;
  }
  /** @param {any} k */
  delete(k) {
    return this.m.delete(this.prim ? k : rt_key(k, this.ktd));
  }
  clear() {
    this.m.clear();
  }
  /** @returns {any[]} */
  keys() {
    return this.prim ? [...this.m.keys()] : [...this.m.values()].map((e) => e[0]);
  }
  /** @returns {any[]} */
  values() {
    return this.prim ? [...this.m.values()] : [...this.m.values()].map((e) => e[1]);
  }
  /** @returns {any[][]} */
  items() {
    return this.prim ? [...this.m.entries()] : [...this.m.values()].map((e) => [e[0], e[1]]);
  }
  copy() {
    const d = new RtDict(this.ktd);
    for (const [k, v] of this.items()) d.set(k, v);
    return d;
  }
}

/** @param {any} keyTd @param {any[][]} entries */
function rt_dict(keyTd, entries) {
  const d = new RtDict(keyTd);
  for (const [k, v] of entries) d.set(k, v);
  return d;
}

/** A canonical text for a hashable value, equal for equal values. @param {any} v @param {any} td @returns {string} */
function rt_key(v, td) {
  switch (td.k) {
    case "int":
    case "sized":
      return "i" + v;
    case "float":
      return "f" + v;
    case "bool":
      return v ? "T" : "F";
    case "str":
      return "s" + JSON.stringify(v);
    case "none":
      return "N";
    case "opt":
      return v === null ? "N" : "S" + rt_key(v, td.inner);
    case "tuple":
      return "(" + v.map((/** @type {any} */ x, /** @type {number} */ i) => rt_key(x, td.items[i])).join(",") + ")";
    case "list":
    case "frozenlist":
      return "[" + v.map((/** @type {any} */ x) => rt_key(x, td.elem)).join(",") + "]";
    case "struct":
      if (td.hash) return "h" + td.hash(v);
      return td.name + "(" + td.fields.map((/** @type {any} */ f) => rt_key(v[f[1]], f[2])).join(",") + ")";
    case "enum":
      if (td.hash) return "h" + td.hash(v);
      return td.name + "." + v.t + "(" + td.variants[v.t][1].map((/** @type {any} */ f, /** @type {number} */ i) => rt_key(v.f[i], f[1])).join(",") + ")";
    case "dyn":
      return rt_key(v.v, v.vt[0]);
    default:
      return "?" + String(v);
  }
}

/** @param {any} v @param {any} td */
function rt_hash(v, td) {
  if (td.k === "struct" && td.hash) return td.hash(v);
  const text = rt_key(v, td);
  let h = 0;
  for (let i = 0; i < text.length; i++) h = (Math.imul(h, 31) + text.charCodeAt(i)) | 0;
  return h;
}

/* ------------------------------------------------------------------ equality and ordering */

/** @param {any} a @param {any} b @param {any} td @returns {boolean} */
function rt_eq(a, b, td) {
  switch (td.k) {
    case "none":
      return true;
    case "int":
    case "float":
    case "bool":
    case "str":
    case "sized":
      return a === b;
    case "opt":
      if (a === null || b === null) return a === b;
      return rt_eq(a, b, td.inner);
    case "res":
      if (a.ok !== b.ok) return false;
      return a.ok ? rt_eq(a.v, b.v, td.ok) : rt_eq(a.e, b.e, td.err);
    case "tuple":
      return a.every((/** @type {any} */ x, /** @type {number} */ i) => rt_eq(x, b[i], td.items[i]));
    case "list":
    case "frozenlist":
      return a.length === b.length && a.every((/** @type {any} */ x, /** @type {number} */ i) => rt_eq(x, b[i], td.elem));
    case "dict":
    case "frozendict":
      if (a.size !== b.size) return false;
      for (const [k, v] of a.items()) {
        if (!b.has(k)) return false;
        if (td.val.k !== "none" && !rt_eq(v, b.get(k), td.val)) return false;
      }
      return true;
    case "struct":
      if (td.eq) return td.eq(a, b);
      return td.fields.every((/** @type {any} */ f) => rt_eq(a[f[1]], b[f[1]], f[2]));
    case "enum":
      if (td.eq) return td.eq(a, b);
      if (a.t !== b.t) return false;
      return td.variants[a.t][1].every((/** @type {any} */ f, /** @type {number} */ i) => rt_eq(a.f[i], b.f[i], f[1]));
    case "dyn":
      return a.vt[0] === b.vt[0] && rt_eq(a.v, b.v, a.vt[0]);
    default:
      return a === b;
  }
}

/** Negative, zero or positive. @param {any} a @param {any} b @param {any} td @returns {number} */
function rt_cmp(a, b, td) {
  switch (td.k) {
    case "int":
    case "float":
    case "sized":
      return a < b ? -1 : a > b ? 1 : 0;
    case "bool":
      return (a ? 1 : 0) - (b ? 1 : 0);
    case "str":
      return rt_cmp_str(a, b);
    case "opt":
      if (a === null || b === null) return (a === null ? 0 : 1) - (b === null ? 0 : 1);
      return rt_cmp(a, b, td.inner);
    case "tuple":
      for (let i = 0; i < td.items.length; i++) {
        const c = rt_cmp(a[i], b[i], td.items[i]);
        if (c !== 0) return c;
      }
      return 0;
    case "list":
    case "frozenlist": {
      const n = Math.min(a.length, b.length);
      for (let i = 0; i < n; i++) {
        const c = rt_cmp(a[i], b[i], td.elem);
        if (c !== 0) return c;
      }
      return a.length - b.length;
    }
    case "struct":
      if (td.cmp) return td.cmp(a, b);
      for (const f of td.fields) {
        const c = rt_cmp(a[f[1]], b[f[1]], f[2]);
        if (c !== 0) return c;
      }
      return 0;
    case "enum": {
      if (td.cmp) return td.cmp(a, b);
      if (a.t !== b.t) return a.t - b.t;
      const fields = td.variants[a.t][1];
      for (let i = 0; i < fields.length; i++) {
        const c = rt_cmp(a.f[i], b.f[i], fields[i][1]);
        if (c !== 0) return c;
      }
      return 0;
    }
    default:
      rt_panic("values of this type cannot be ordered");
  }
}

/** Strings order by their UTF-8 bytes, as in Viper. @param {string} a @param {string} b */
function rt_cmp_str(a, b) {
  if (rt_ascii(a) && rt_ascii(b)) return a < b ? -1 : a > b ? 1 : 0;
  const x = rt_utf8(a);
  const y = rt_utf8(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}

/** @param {any} v @param {any} td */
function rt_copy(v, td) {
  switch (td.k) {
    case "struct": {
      const c = Object.create(Object.getPrototypeOf(v));
      for (const f of td.fields) c[f[1]] = v[f[1]];
      return c;
    }
    case "list":
      return v.slice();
    case "dict":
      return v.copy();
    case "enum":
      return { t: v.t, f: v.f.slice() };
    default:
      return v;
  }
}

/* ------------------------------------------------------------------ display */

/** How `print` and `str()` show a value. @param {any} v @param {any} td @returns {string} */
function rt_disp(v, td) {
  return rt_show(v, td, false);
}

/** How a value shows inside a container, or with `!r`. @param {any} v @param {any} td @returns {string} */
function rt_repr(v, td) {
  return rt_show(v, td, true);
}

/** @param {any} v @param {any} td @param {boolean} repr @returns {string} */
function rt_show(v, td, repr) {
  switch (td.k) {
    case "none":
      return "None";
    case "int":
      return String(v);
    case "sized":
      return td.float ? rt_float_repr(v) : String(v);
    case "float":
      return rt_float_repr(v);
    case "bool":
      return v ? "True" : "False";
    case "str":
      return repr ? rt_str_repr(v) : v;
    case "opt":
      return v === null ? "None" : rt_show(v, td.inner, repr);
    case "res":
      return v.ok ? "Ok(" + rt_show(v.v, td.ok, true) + ")" : "Err(" + rt_show(v.e, td.err, true) + ")";
    case "tuple":
      return "(" + v.map((/** @type {any} */ x, /** @type {number} */ i) => rt_show(x, td.items[i], true)).join(", ") + (v.length === 1 ? ",)" : ")");
    case "list":
      return "[" + v.map((/** @type {any} */ x) => rt_show(x, td.elem, true)).join(", ") + "]";
    case "frozenlist":
      return "(" + v.map((/** @type {any} */ x) => rt_show(x, td.elem, true)).join(", ") + (v.length === 1 ? ",)" : ")");
    case "dict":
    case "frozendict": {
      const isSet = td.val.k === "none";
      if (isSet && v.size === 0) return "set()";
      const parts = v.items().map((/** @type {any[]} */ e) =>
        isSet ? rt_show(e[0], td.key, true) : rt_show(e[0], td.key, true) + ": " + rt_show(e[1], td.val, true),
      );
      return "{" + parts.join(", ") + "}";
    }
    case "struct":
    case "enum":
      return rt_show_user(v, td, repr);
    case "dyn":
      return rt_show_user(v.v, v.vt[0], repr);
    default:
      return "<" + td.k + ">";
  }
}

/** @param {any} v @param {any} td @param {boolean} repr @returns {string} */
function rt_show_user(v, td, repr) {
  if (td.k !== "struct" && td.k !== "enum") return rt_show(v, td, repr);
  if (td.display) return td.display(v);
  if (td.derivedDisplay) {
    if (td.k === "struct") {
      return td.name + "(" + td.fields.map((/** @type {any} */ f) => f[0] + "=" + rt_show(v[f[1]], f[2], true)).join(", ") + ")";
    }
    const [name, fields] = td.variants[v.t];
    if (fields.length === 0) return name;
    return name + "(" + fields.map((/** @type {any} */ f, /** @type {number} */ i) => f[0] + "=" + rt_show(v.f[i], f[1], true)).join(", ") + ")";
  }
  if (td.error) return td.error(v);
  return td.name;
}

/** How an error reads in messages: its `Error.message` when it has one. @param {any} e @param {any} td */
function rt_error_text(e, td) {
  if ((td.k === "struct" || td.k === "enum") && td.error) return td.error(e);
  if (td.k === "dyn") return rt_error_text(e.v, e.vt[0]);
  return rt_disp(e, td);
}

/** Python's `repr` of a string. @param {string} s */
function rt_str_repr(s) {
  const quote = s.includes("'") && !s.includes('"') ? '"' : "'";
  let out = quote;
  for (const ch of s) {
    const c = ch.codePointAt(0) || 0;
    if (ch === "\\") out += "\\\\";
    else if (ch === "\n") out += "\\n";
    else if (ch === "\r") out += "\\r";
    else if (ch === "\t") out += "\\t";
    else if (ch === quote) out += "\\" + quote;
    else if (c < 0x20 || c === 0x7f) out += "\\x" + c.toString(16).padStart(2, "0");
    else out += ch;
  }
  return out + quote;
}

/* ------------------------------------------------------------------ number formatting
 * Ported from Viper's `lang_format` crate so that output matches (Python's rules). */

/** The shortest digits that read back as `x` (positive, finite), and the exponent of the first.
 * @param {number} x @returns {[string, number]} */
function rt_shortest(x) {
  const [m, e] = x.toExponential().split("e");
  return [m.replace(".", ""), parseInt(e, 10)];
}

/** How a float prints, matching Python's `repr`. @param {number} x */
function rt_float_repr(x) {
  if (Number.isNaN(x)) return "nan";
  if (!Number.isFinite(x)) return x < 0 ? "-inf" : "inf";
  if (x === 0) return Object.is(x, -0) ? "-0.0" : "0.0";
  const sign = x < 0 ? "-" : "";
  const [digits, exp] = rt_shortest(Math.abs(x));
  const n = digits.length;
  if (exp >= -4 && exp < 16) {
    const point = exp + 1;
    if (exp < 0) return sign + "0." + "0".repeat(-exp - 1) + digits;
    if (point >= n) return sign + digits + "0".repeat(point - n) + ".0";
    return sign + digits.slice(0, point) + "." + digits.slice(point);
  }
  const mantissa = n > 1 ? digits[0] + "." + digits.slice(1) : digits;
  return sign + mantissa + "e" + (exp < 0 ? "-" : "+") + String(Math.abs(exp)).padStart(2, "0");
}

/** The exact decimal expansion of a finite, non-negative double: digits and the position of the
 * decimal point (value = 0.digits * 10^point). @param {number} x @returns {[string, number]} */
function rt_exact_decimal(x) {
  if (x === 0) return ["0", 1];
  const view = new DataView(new ArrayBuffer(8));
  view.setFloat64(0, x);
  const bits = view.getBigUint64(0);
  let exponent = Number((bits >> 52n) & 0x7ffn);
  let mantissa = bits & 0xfffffffffffffn;
  if (exponent === 0) exponent = 1;
  else mantissa |= 1n << 52n;
  exponent -= 1075; // x = mantissa * 2^exponent
  if (exponent >= 0) {
    const digits = (mantissa << BigInt(exponent)).toString();
    return [digits, digits.length];
  }
  // mantissa / 2^-e = mantissa * 5^-e / 10^-e
  const scaled = (mantissa * 5n ** BigInt(-exponent)).toString();
  return [scaled, scaled.length + exponent];
}

/** Round exact decimal digits to `keep` digits, half to even (like Rust's and Python's formatting
 * of the exact binary value). @param {string} digits @param {number} keep @returns {[string, boolean]} digits and carry */
function rt_round_digits(digits, keep) {
  if (keep < 0) return ["", false];
  if (digits.length <= keep) return [digits + "0".repeat(keep - digits.length), false];
  const head = digits.slice(0, keep);
  const next = digits.charCodeAt(keep) - 48;
  const rest = digits.slice(keep + 1);
  const restNonZero = /[1-9]/.test(rest);
  const lastOdd = keep > 0 && (head.charCodeAt(keep - 1) - 48) % 2 === 1;
  const up = next > 5 || (next === 5 && (restNonZero || lastOdd));
  if (!up) return [head, false];
  const value = (BigInt(head || "0") + 1n).toString().padStart(keep, "0");
  if (value.length > keep) return [value.slice(0, keep), true];
  return [value, false];
}

/** `x` with `p` decimals (non-negative x). @param {number} x @param {number} p */
function rt_fixed(x, p) {
  const [digits, point] = rt_exact_decimal(x);
  // Digits before the point: `point` of them (padded when point <= 0).
  let all = digits;
  let pt = point;
  if (pt <= 0) {
    all = "0".repeat(1 - pt) + all;
    pt = 1;
  }
  let [kept, carry] = rt_round_digits(all, pt + p);
  if (carry) {
    kept = "1" + kept;
    pt += 1;
  }
  const intPart = kept.slice(0, pt).replace(/^0+(?=\d)/, "");
  const frac = kept.slice(pt);
  return p > 0 ? intPart + "." + frac : intPart;
}

/** `x` in scientific notation with `p` decimals: mantissa text and exponent. @param {number} x @param {number} p @returns {[string, number]} */
function rt_scientific(x, p) {
  if (x === 0) return [p > 0 ? "0." + "0".repeat(p) : "0", 0];
  const [digits, point] = rt_exact_decimal(x);
  const firstNonZero = digits.search(/[1-9]/);
  const significant = digits.slice(firstNonZero);
  let exp = point - firstNonZero - 1;
  let [kept, carry] = rt_round_digits(significant, p + 1);
  if (carry) {
    kept = "1" + kept.slice(0, p);
    exp += 1;
  }
  return [p > 0 ? kept[0] + "." + kept.slice(1) : kept, exp];
}

/** @param {number} exp */
function rt_exponent_text(exp) {
  return (exp < 0 ? "-" : "+") + String(Math.abs(exp)).padStart(2, "0");
}

/** @type {Map<string, any>} */
const rt_specs = new Map();

/** Python's format-spec mini-language. The compiler has already validated the text.
 * @param {string} text */
function rt_spec(text) {
  let spec = rt_specs.get(text);
  if (spec) return spec;
  const chars = [...text];
  let i = 0;
  spec = { fill: " ", align: "", sign: "-", alternate: false, zero: false, width: 0, grouping: "", precision: -1, kind: "" };
  const isAlign = (/** @type {string|undefined} */ c) => c === "<" || c === ">" || c === "^" || c === "=";
  if (chars.length >= 2 && isAlign(chars[1])) {
    spec.fill = chars[0];
    spec.align = chars[1];
    i = 2;
  } else if (isAlign(chars[0])) {
    spec.align = chars[0];
    i = 1;
  }
  if (chars[i] === "+" || chars[i] === "-" || chars[i] === " ") spec.sign = chars[i++];
  if (chars[i] === "#") {
    spec.alternate = true;
    i++;
  }
  if (chars[i] === "0") {
    spec.zero = true;
    i++;
  }
  let start = i;
  while (i < chars.length && chars[i] >= "0" && chars[i] <= "9") i++;
  if (i > start) spec.width = parseInt(chars.slice(start, i).join(""), 10);
  if (chars[i] === "," || chars[i] === "_") spec.grouping = chars[i++];
  if (chars[i] === ".") {
    i++;
    start = i;
    while (i < chars.length && chars[i] >= "0" && chars[i] <= "9") i++;
    spec.precision = parseInt(chars.slice(start, i).join(""), 10);
  }
  if (i < chars.length) spec.kind = chars[i];
  rt_specs.set(text, spec);
  return spec;
}

/** @param {any} spec @param {string} sign @param {string} body @param {string} defaultAlign */
function rt_pad(spec, sign, body, defaultAlign) {
  let fill = spec.fill;
  let align = spec.align;
  if (!align) {
    if (spec.zero) {
      fill = "0";
      align = "=";
    } else align = defaultAlign;
  }
  const len = [...sign].length + [...body].length;
  if (spec.width <= len) return sign + body;
  const n = spec.width - len;
  if (align === "<") return sign + body + fill.repeat(n);
  if (align === ">") return fill.repeat(n) + sign + body;
  if (align === "^") return fill.repeat(Math.floor(n / 2)) + sign + body + fill.repeat(n - Math.floor(n / 2));
  return sign + fill.repeat(n) + body;
}

/** @param {any} spec @param {boolean} negative */
function rt_sign_text(spec, negative) {
  if (negative) return "-";
  if (spec.sign === "+") return "+";
  if (spec.sign === " ") return " ";
  return "";
}

/** @param {string} digits @param {string} separator @param {number} every */
function rt_group(digits, separator, every) {
  let out = "";
  for (let i = 0; i < digits.length; i++) {
    if (i > 0 && (digits.length - i) % every === 0) out += separator;
    out += digits[i];
  }
  return out;
}

/** @param {number} value @param {string} text */
function rt_fmt_int(value, text) {
  const spec = rt_spec(text);
  if ("eEfFgG%".includes(spec.kind) && spec.kind !== "") return rt_fmt_float(value, text);
  const magnitude = Math.abs(value);
  let digits, prefix = "", every = 3;
  switch (spec.kind) {
    case "b": digits = magnitude.toString(2); prefix = "0b"; every = 4; break;
    case "o": digits = magnitude.toString(8); prefix = "0o"; every = 4; break;
    case "x": digits = magnitude.toString(16); prefix = "0x"; every = 4; break;
    case "X": digits = magnitude.toString(16).toUpperCase(); prefix = "0X"; every = 4; break;
    default: digits = String(magnitude);
  }
  if (spec.grouping) digits = rt_group(digits, spec.grouping, every);
  let sign = rt_sign_text(spec, value < 0);
  if (spec.alternate) sign += prefix;
  return rt_pad(spec, sign, digits, ">");
}

/** Python's `g` presentation. @param {number} x @param {number} precision @param {boolean} alternate @param {boolean} noType */
function rt_general(x, precision, alternate, noType) {
  const p = Math.max(precision, 1);
  const exp = x === 0 ? 0 : rt_scientific(x, p - 1)[1];
  const fixedLimit = noType ? p - 1 : p;
  if (exp >= -4 && exp < fixedLimit) {
    let text = rt_fixed(x, Math.max(p - 1 - exp, 0));
    if (!alternate && text.includes(".")) text = text.replace(/0+$/, "").replace(/\.$/, "");
    if (noType && !text.includes(".")) text += ".0";
    return text;
  }
  let [mantissa, e] = rt_scientific(x, p - 1);
  if (!alternate && mantissa.includes(".")) mantissa = mantissa.replace(/0+$/, "").replace(/\.$/, "");
  return mantissa + "e" + rt_exponent_text(e);
}

/** @param {number} value @param {string} text */
function rt_fmt_float(value, text) {
  const spec = rt_spec(text);
  const negative = (value < 0 || Object.is(value, -0)) && !Number.isNaN(value);
  const x = Math.abs(value);
  const upper = "EFG".includes(spec.kind) && spec.kind !== "";
  const p = spec.precision;
  let body;
  if (!Number.isFinite(x)) {
    body = Number.isNaN(x) ? "nan" : "inf";
    if (spec.kind === "%") body += "%";
  } else if (spec.kind === "" && p < 0) body = rt_float_repr(x);
  else if (spec.kind === "f" || spec.kind === "F") body = rt_fixed(x, p < 0 ? 6 : p);
  else if (spec.kind === "%") body = rt_fixed(x * 100, p < 0 ? 6 : p) + "%";
  else if (spec.kind === "e" || spec.kind === "E") {
    const [m, e] = rt_scientific(x, p < 0 ? 6 : p);
    body = m + "e" + rt_exponent_text(e);
  } else if (spec.kind === "g" || spec.kind === "G") body = rt_general(x, p < 0 ? 6 : p, spec.alternate, false);
  else body = rt_general(x, p, spec.alternate, true);
  if (upper) body = body.toUpperCase();
  if (spec.grouping) {
    let split = body.search(/[^0-9]/);
    if (split < 0) split = body.length;
    body = rt_group(body.slice(0, split), spec.grouping, 3) + body.slice(split);
  }
  return rt_pad(spec, rt_sign_text(spec, negative), body, ">");
}

/** @param {string} value @param {string} text */
function rt_fmt_str(value, text) {
  const spec = rt_spec(text);
  const v = spec.precision >= 0 ? [...value].slice(0, spec.precision).join("") : value;
  return rt_pad(spec, "", v, "<");
}

/* ------------------------------------------------------------------ strings (UTF-8 offsets) */

const rt_encoder = new TextEncoder();
const rt_decoder = new TextDecoder();

/** @param {string} s */
function rt_ascii(s) {
  for (let i = 0; i < s.length; i++) if (s.charCodeAt(i) > 0x7f) return false;
  return true;
}

/** @param {string} s */
function rt_utf8(s) {
  return rt_encoder.encode(s);
}

/** `len(text)`: its length in UTF-8 bytes. @param {string} s */
function rt_slen(s) {
  return rt_ascii(s) ? s.length : rt_utf8(s).length;
}

/** @param {number} i @param {number} n */
function rt_slice_bound(i, n) {
  if (i < 0) i += n;
  return Math.min(Math.max(i, 0), n);
}

/** `text[a:b]` with byte offsets. @param {string} s @param {number|undefined} a @param {number|undefined} b */
function rt_sslice(s, a, b) {
  if (rt_ascii(s)) {
    const n = s.length;
    return s.slice(a === undefined ? 0 : rt_slice_bound(a, n), b === undefined ? n : rt_slice_bound(b, n));
  }
  const bytes = rt_utf8(s);
  const n = bytes.length;
  return rt_decoder.decode(bytes.subarray(a === undefined ? 0 : rt_slice_bound(a, n), b === undefined ? n : rt_slice_bound(b, n)));
}

/** The byte offset of `sub` in `s`, or -1. @param {string} s @param {string} sub */
function rt_sfind(s, sub) {
  const i = s.indexOf(sub);
  if (i <= 0 || rt_ascii(s)) return i;
  return rt_slen(s.slice(0, i));
}

/** @param {string} s @param {string} sub */
function rt_srfind(s, sub) {
  const i = s.lastIndexOf(sub);
  if (i <= 0 || rt_ascii(s)) return i;
  return rt_slen(s.slice(0, i));
}

/** @param {string} s @param {number} n */
function rt_srepeat(s, n) {
  return n > 0 ? s.repeat(n) : "";
}

const rt_ws = /^[ \t\n\r\x0b\x0c]+|[ \t\n\r\x0b\x0c]+$/g;

/** @param {string} s @param {number} mode 0 both, 1 left, 2 right @param {string} [chars] */
function rt_strip(s, mode, chars) {
  const set = chars === undefined ? " \t\n\r\x0b\x0c" : chars;
  const items = [...s];
  let a = 0;
  let b = items.length;
  if (mode !== 2) while (a < b && set.includes(items[a])) a++;
  if (mode !== 1) while (b > a && set.includes(items[b - 1])) b--;
  return items.slice(a, b).join("");
}

/** @param {string} s */
function rt_split_ws(s) {
  return s.split(/[ \t\n\r\x0b\x0c]+/).filter((p) => p !== "");
}

/* ------------------------------------------------------------------ lists */

/** `xs[i]`, negative from the end. @param {any[]} xs @param {number} i @param {string} [where] */
function rt_lidx(xs, i, where) {
  const j = i < 0 ? i + xs.length : i;
  if (j < 0 || j >= xs.length) rt_panic(`index ${i} is out of range for a list of length ${xs.length}`, where);
  return xs[j];
}

/** @param {any[]} xs @param {number} i @param {any} v @param {string} [where] */
function rt_lset(xs, i, v, where) {
  const j = i < 0 ? i + xs.length : i;
  if (j < 0 || j >= xs.length) rt_panic(`index ${i} is out of range for a list of length ${xs.length}`, where);
  xs[j] = v;
}

/** @param {any[]} xs @param {number|undefined} a @param {number|undefined} b */
function rt_lslice(xs, a, b) {
  const n = xs.length;
  return xs.slice(a === undefined ? 0 : rt_slice_bound(a, n), b === undefined ? n : rt_slice_bound(b, n));
}

/** @param {any} x @param {any[]} xs @param {any} td */
function rt_lin(x, xs, td) {
  for (const y of xs) if (rt_eq(x, y, td)) return true;
  return false;
}

/** @param {any[]} xs @param {any} x @param {any} td */
function rt_lindex(xs, x, td) {
  for (let i = 0; i < xs.length; i++) if (rt_eq(xs[i], x, td)) return i;
  return -1;
}

/** A stable sort. @param {any[]} xs @param {(a: any, b: any) => number} cmp */
function rt_sort(xs, cmp) {
  xs.sort(cmp); // Array.prototype.sort is stable.
}

/** @param {any} d @param {any} k @param {any} keyTd @param {string} [where] */
function rt_dget(d, k, keyTd, where) {
  const v = d.get(k);
  if (v === undefined && !d.has(k)) rt_panic(`key ${rt_repr(k, keyTd)} is not in the dict`, where);
  return v;
}

/** @param {any} o @param {string} [where] */
function rt_unwrap(o, where) {
  if (o === null) rt_panic("unwrap() called on None", where);
  return o;
}

/** @param {any} r @param {any} td @param {string} [where] */
function rt_unwrap_result(r, td, where) {
  if (!r.ok) rt_panic("unwrap() called on an error: " + rt_error_text(r.e, td.err), where);
  return r.v;
}

/** @param {any} a @param {any} b @param {string} [where] */
function rt_floordiv(a, b, where) {
  if (b === 0) rt_panic("division by zero", where);
  return Math.floor(a / b);
}

/** Python's `%`: the result has the sign of the divisor. @param {number} a @param {number} b @param {string} [where] */
function rt_mod(a, b, where) {
  if (b === 0) rt_panic("division by zero", where);
  const r = a % b;
  return r !== 0 && (r < 0) !== (b < 0) ? r + b : r;
}

/** @param {number} a @param {number} b */
function rt_fmod(a, b) {
  const r = a % b;
  return r !== 0 && (r < 0) !== (b < 0) ? r + b : r;
}

/** @param {number} a @param {number} b @param {string} [where] */
function rt_truediv(a, b, where) {
  if (b === 0) rt_panic("division by zero", where);
  return a / b;
}

/** @param {number} a @param {number} b @param {string} [where] */
function rt_ipow(a, b, where) {
  if (b < 0) rt_panic("negative exponent for an int power", where);
  return a ** b;
}

/** 64-bit integer bit operations, through BigInt. @param {string} op @param {number} a @param {number} b */
function rt_bits(op, a, b) {
  const x = BigInt(a);
  const y = BigInt(b);
  let r;
  switch (op) {
    case "&": r = x & y; break;
    case "|": r = x | y; break;
    case "^": r = x ^ y; break;
    case "<<": r = x << y; break;
    default: r = x >> y;
  }
  return Number(BigInt.asIntN(64, r));
}

/* ------------------------------------------------------------------ parsing numbers */

/** @param {string} text @param {any} ParseError the prelude's ParseError class */
function rt_parse_int(text, ParseError) {
  const t = text.trim().replace(/_/g, "");
  if (/^[+-]?\d+$/.test(t) && !/^_|_$|__/.test(text.trim())) {
    const n = Number(t);
    if (Number.isSafeInteger(n)) return { ok: true, v: n };
  }
  return { ok: false, e: new ParseError(text, "int") };
}

/** @param {string} text @param {any} ParseError */
function rt_parse_float(text, ParseError) {
  const t = text.trim().toLowerCase();
  if (/^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/.test(t)) return { ok: true, v: Number(t) };
  if (/^[+-]?(inf|infinity)$/.test(t)) return { ok: true, v: t.startsWith("-") ? -Infinity : Infinity };
  if (/^[+-]?nan$/.test(t)) return { ok: true, v: NaN };
  return { ok: false, e: new ParseError(text, "float") };
}

/* ------------------------------------------------------------------ tasks, channels, mutexes
 * Tasks are promises on the one JavaScript thread (P1.9, decision F8). A task starts on a later
 * turn of the microtask queue, so `spawn` returns at once; tasks interleave wherever one of them
 * waits (join, channel send/receive, lock, sleep). */

let rt_task_ids = 0;

class RtTask {
  /** @param {() => any} body */
  constructor(body) {
    this.id = ++rt_task_ids;
    this.done = false;
    this.panicked = false;
    /** @type {any} */
    this.result = undefined;
    this.promise = Promise.resolve()
      .then(body)
      .then(
        (value) => {
          this.result = value;
          this.done = true;
        },
        (error) => {
          this.done = true;
          if (!(error instanceof RtPanic)) throw error;
          // A panic ends only this task (Viper, milestone 10); joining it panics.
          this.panicked = true;
          rt_flush();
          rt_ewrite(`panic in task ${this.id}: ${error.message}` + (error.where ? `\n  --> ${error.where}` : "") + "\n");
        },
      );
  }
  /** @param {string} [where] */
  async join(where) {
    await this.promise;
    if (this.panicked) rt_panic("joined a task that panicked", where);
    return this.result;
  }
  /** The value, or None if the task is still running after `seconds`. For a task with no value,
   * whether it finished. @param {number} seconds @param {boolean} finishedOnly @param {string} [where] */
  async join_timeout(seconds, finishedOnly, where) {
    if (!this.done) {
      let timer;
      const timeout = new Promise((resolve) => (timer = setTimeout(resolve, Math.max(0, seconds * 1000))));
      await Promise.race([this.promise, timeout]);
      clearTimeout(timer);
    }
    if (!this.done) return finishedOnly ? false : null;
    if (this.panicked) rt_panic("joined a task that panicked", where);
    return finishedOnly ? true : this.result;
  }
}

/** Resolvers waiting for a condition, woken in order. */
class RtWaiters {
  constructor() {
    /** @type {(() => void)[]} */
    this.queue = [];
  }
  wait() {
    return new Promise((/** @type {(value?: any) => void} */ resolve) => this.queue.push(resolve));
  }
  wakeOne() {
    const w = this.queue.shift();
    if (w) w();
  }
  wakeAll() {
    const ws = this.queue.splice(0);
    for (const w of ws) w();
  }
}

class RtChannel {
  /** A channel with room for `capacity` values; 0 means a send waits for its receiver.
   * @param {number} capacity */
  constructor(capacity) {
    this.capacity = Math.max(0, capacity);
    /** @type {any[]} */
    this.items = [];
    this.closed = false;
    this.receivers = new RtWaiters();
    this.senders = new RtWaiters();
    this.taken = 0;
  }
  /** @param {any} v @param {string} [where] */
  async send(v, where) {
    while (!this.closed && this.capacity > 0 && this.items.length >= this.capacity) await this.senders.wait();
    if (this.closed) rt_panic("send on a closed channel", where);
    this.items.push(v);
    this.receivers.wakeOne();
    if (this.capacity === 0) {
      // Unbuffered: wait until a receiver has taken this value.
      const target = this.taken + this.items.length;
      while (this.taken < target && !this.closed) await this.senders.wait();
    }
  }
  /** The next value, or None once the channel is closed and empty. */
  async recv() {
    while (this.items.length === 0 && !this.closed) await this.receivers.wait();
    if (this.items.length === 0) return null;
    return this.take();
  }
  try_recv() {
    return this.items.length > 0 ? this.take() : null;
  }
  take() {
    const v = this.items.shift();
    this.taken++;
    this.senders.wakeAll();
    return v;
  }
  close() {
    this.closed = true;
    this.receivers.wakeAll();
    this.senders.wakeAll();
  }
}

class RtMutex {
  /** @param {any} value */
  constructor(value) {
    this.value = value;
    this.locked = false;
    this.waiters = new RtWaiters();
  }
  /** Wait for the lock; the guard is the mutex itself. */
  async lock() {
    while (this.locked) await this.waiters.wait();
    this.locked = true;
    return this;
  }
  unlock() {
    this.locked = false;
    this.waiters.wakeOne();
  }
}

/** The monotonic clock, in milliseconds. */
function rt_now_ms() {
  return typeof performance !== "undefined" ? performance.now() : Date.now();
}

/** `time.sleep(seconds)`. Timers can fire a little early by the monotonic clock, so wait again
 * until the full time has passed, as Viper's sleep guarantees. */
async function rt_sleep(/** @type {number} */ seconds) {
  if (!(seconds > 0)) return;
  const end = rt_now_ms() + Math.min(seconds, 1e9) * 1000;
  for (let left = end - rt_now_ms(); left > 0; left = end - rt_now_ms()) {
    await new Promise((resolve) => setTimeout(resolve, Math.ceil(left)));
  }
}

const rt_clock_start = rt_now_ms();

/* ------------------------------------------------------------------ JSON (decision F7: i64 as text) */

/** @param {any} v @param {any} td @returns {string} */
function rt_json_encode(v, td) {
  switch (td.k) {
    case "none":
      return "null";
    case "int":
    case "sized":
      return String(v);
    case "float":
      if (!Number.isFinite(v)) rt_panic("cannot encode " + rt_float_repr(v) + " as JSON");
      return rt_float_repr(v).replace(/\.0$/, ".0");
    case "bool":
      return v ? "true" : "false";
    case "str":
      return JSON.stringify(v);
    case "opt":
      return v === null ? "null" : rt_json_encode(v, td.inner);
    case "list":
    case "frozenlist":
      return "[" + v.map((/** @type {any} */ x) => rt_json_encode(x, td.elem)).join(",") + "]";
    case "tuple":
      return "[" + v.map((/** @type {any} */ x, /** @type {number} */ i) => rt_json_encode(x, td.items[i])).join(",") + "]";
    case "dict":
    case "frozendict":
      return "{" + v.items().map((/** @type {any[]} */ e) => JSON.stringify(td.key.k === "str" ? e[0] : rt_disp(e[0], td.key)) + ":" + rt_json_encode(e[1], td.val)).join(",") + "}";
    case "struct":
      return "{" + td.fields.map((/** @type {any} */ f) => JSON.stringify(f[3] || f[0]) + ":" + rt_json_encode(v[f[1]], f[2])).join(",") + "}";
    case "enum": {
      const [name, fields] = td.variants[v.t];
      if (fields.length === 0) return JSON.stringify(name);
      return "{" + JSON.stringify("type") + ":" + JSON.stringify(name) + "," + fields.map((/** @type {any} */ f, /** @type {number} */ i) => JSON.stringify(f[0]) + ":" + rt_json_encode(v.f[i], f[1])).join(",") + "}";
    }
    default:
      rt_panic("cannot encode this value as JSON");
  }
}

/** `json.decode[T](text)`: a `Result[T, json.JsonError]`. The error is shown as text until the
 * standard library's `json` module is ported (P1.10). @param {string} text @param {any} resultTd */
function rt_json_decode(text, resultTd) {
  let raw;
  try {
    raw = JSON.parse(text);
  } catch (error) {
    return { ok: false, e: String(error instanceof Error ? error.message : error) };
  }
  try {
    return { ok: true, v: rt_json_value(raw, resultTd.ok, "$") };
  } catch (error) {
    if (error instanceof RtJsonError) return { ok: false, e: error.message };
    throw error;
  }
}

class RtJsonError extends Error {}

/** @param {any} raw @param {any} td @param {string} path @returns {any} */
function rt_json_value(raw, td, path) {
  const fail = (/** @type {string} */ what) => {
    throw new RtJsonError(`${path}: expected ${what}`);
  };
  switch (td.k) {
    case "int":
    case "sized":
      if (typeof raw !== "number" || !Number.isInteger(raw)) fail("an integer");
      return raw;
    case "float":
      if (typeof raw !== "number") fail("a number");
      return raw;
    case "bool":
      if (typeof raw !== "boolean") fail("true or false");
      return raw;
    case "str":
      if (typeof raw !== "string") fail("a string");
      return raw;
    case "none":
      return undefined;
    case "opt":
      return raw === null || raw === undefined ? null : rt_json_value(raw, td.inner, path);
    case "list":
    case "frozenlist":
      if (!Array.isArray(raw)) fail("an array");
      return raw.map((x, i) => rt_json_value(x, td.elem, `${path}[${i}]`));
    case "tuple":
      if (!Array.isArray(raw) || raw.length !== td.items.length) fail(`an array of ${td.items.length}`);
      return raw.map((x, i) => rt_json_value(x, td.items[i], `${path}[${i}]`));
    case "dict":
    case "frozendict": {
      if (raw === null || typeof raw !== "object" || Array.isArray(raw)) fail("an object");
      const d = new RtDict(td.key);
      for (const [k, v] of Object.entries(raw)) d.set(td.key.k === "int" ? Number(k) : k, rt_json_value(v, td.val, `${path}.${k}`));
      return d;
    }
    case "struct": {
      if (raw === null || typeof raw !== "object" || Array.isArray(raw)) fail("an object");
      const v = Object.create(td.cls.prototype);
      for (const f of td.fields) {
        const key = f[3] || f[0];
        if (!(key in raw)) {
          if (f[2].k === "opt") {
            v[f[1]] = null;
            continue;
          }
          throw new RtJsonError(`${path}: missing field "${key}"`);
        }
        v[f[1]] = rt_json_value(raw[key], f[2], `${path}.${key}`);
      }
      return v;
    }
    case "enum": {
      const name = typeof raw === "string" ? raw : raw && raw.type;
      const t = td.variants.findIndex((/** @type {any} */ variant) => variant[0] === name);
      if (t < 0) fail(`one of ${td.variants.map((/** @type {any} */ variant) => variant[0]).join(", ")}`);
      return { t, f: td.variants[t][1].map((/** @type {any} */ f) => rt_json_value(raw[f[0]], f[1], `${path}.${f[0]}`)) };
    }
    default:
      fail("a value this build can decode");
  }
}

/* ------------------------------------------------------------------ more built-ins */

/** @param {number} x @param {string} [where] */
function rt_int_of_float(x, where) {
  if (!Number.isFinite(x)) rt_panic(`cannot convert ${rt_float_repr(x)} to int`, where);
  return Math.trunc(x);
}

/** @param {string} s @param {string} sep @param {string} [where] */
function rt_ssplit(s, sep, where) {
  if (sep === "") rt_panic("split(): empty separator", where);
  return s.split(sep);
}

/** @param {any[]} xs @param {any[]} ys */
function rt_lextend(xs, ys) {
  for (const y of ys.slice()) xs.push(y);
}

/** Python's `insert`: the index is clamped. @param {any[]} xs @param {number} i @param {any} x */
function rt_linsert(xs, i, x) {
  xs.splice(i < 0 ? Math.max(0, xs.length + i) : Math.min(i, xs.length), 0, x);
}

/** @param {any[]} xs @param {number|undefined} i @param {string} [where] */
function rt_lpop(xs, i, where) {
  if (xs.length === 0) rt_panic("pop() from an empty list", where);
  if (i === undefined) return xs.pop();
  const j = i < 0 ? i + xs.length : i;
  if (j < 0 || j >= xs.length) rt_panic(`index ${i} is out of range for a list of length ${xs.length}`, where);
  return xs.splice(j, 1)[0];
}

/** @param {any[]} xs @param {any} x @param {any} td @param {string} [where] */
function rt_lremove(xs, x, td, where) {
  const i = rt_lindex(xs, x, td);
  if (i < 0) rt_panic("remove(): the value is not in the list", where);
  xs.splice(i, 1);
}

/** @param {any[]} xs @param {any} x @param {any} td @param {string} [where] */
function rt_lindex_or_panic(xs, x, td, where) {
  const i = rt_lindex(xs, x, td);
  if (i < 0) rt_panic("index(): the value is not in the list", where);
  return i;
}

/** @param {any[]} xs @param {((x: any) => any) | null} key @param {boolean} reverse @param {any} td */
function rt_sort_by(xs, key, reverse, td) {
  const k = key || ((/** @type {any} */ x) => x);
  const sign = reverse ? -1 : 1;
  xs.sort((a, b) => sign * rt_cmp(k(a), k(b), td));
}

/** @param {any} d @param {any} k */
function rt_dget_opt(d, k) {
  const v = d.get(k);
  return v === undefined && !d.has(k) ? null : v;
}

/** @param {any} d @param {any} k @param {any} fallback */
function rt_dget_or(d, k, fallback) {
  return d.has(k) ? d.get(k) : fallback;
}

/** @param {any} d @param {any} k */
function rt_dpop(d, k) {
  if (!d.has(k)) return null;
  const v = d.get(k);
  d.delete(k);
  return v;
}

/** @param {any} d @param {any} k @param {any} keyTd @param {string} [where] */
function rt_ddelete(d, k, keyTd, where) {
  if (!d.delete(k)) rt_panic(`key ${rt_repr(k, keyTd)} is not in the dict`, where);
}

/** @param {any} o @param {any} fallback */
function rt_or(o, fallback) {
  return o === null ? fallback : o;
}

/** @param {any} r @param {any} fallback */
function rt_result_or(r, fallback) {
  return r.ok ? r.v : fallback;
}

/** @param {any} r @param {string} [where] */
function rt_unwrap_err(r, where) {
  if (r.ok) rt_panic("unwrap_err() called on an Ok value", where);
  return r.e;
}

/** @param {any[]} xs @param {any} td @param {number} which -1 for min, 1 for max */
function rt_extreme(xs, td, which) {
  let best = xs[0];
  for (let i = 1; i < xs.length; i++) if (rt_cmp(xs[i], best, td) * which > 0) best = xs[i];
  return best;
}

/** @param {any[]} xs @param {any} td @param {number} which @param {string} [where] */
function rt_extreme_list(xs, td, which, where) {
  if (xs.length === 0) rt_panic(`${which < 0 ? "min" : "max"}() of an empty list`, where);
  return rt_extreme(xs, td, which);
}

/** @param {any[]} xs @param {any[]} ys */
function rt_zip(xs, ys) {
  const n = Math.min(xs.length, ys.length);
  const out = [];
  for (let i = 0; i < n; i++) out.push([xs[i], ys[i]]);
  return out;
}

/** Wrap an integer to a sized type. @param {number} x @param {number} bits @param {boolean} signed */
function rt_wrap(x, bits, signed) {
  if (bits >= 53) return x;
  const big = signed ? BigInt.asIntN(bits, BigInt(x)) : BigInt.asUintN(bits, BigInt(x));
  return Number(big);
}

/** `input()`: a line from standard input, or None at the end (Node only). */
function rt_input() {
  rt_flush();
  if (!rt_node) return null;
  const fs = process.getBuiltinModule ? process.getBuiltinModule("fs") : null;
  if (!fs) return null;
  let line = "";
  const buffer = new Uint8Array(1);
  for (;;) {
    let n = 0;
    try {
      n = fs.readSync(0, buffer, 0, 1, null);
    } catch {
      break;
    }
    if (n === 0) return line === "" ? null : line;
    if (buffer[0] === 10) return line.replace(/\r$/, "");
    line += String.fromCharCode(buffer[0]);
  }
  return line === "" ? null : line;
}

/** @param {any} a @param {number} expected @param {number} next */
function rt_cas(a, expected, next) {
  if (a.value !== expected) return false;
  a.value = next;
  return true;
}

/* ------------------------------------------------------------------ externs */

/** Functions the prelude and standard library bind with `@extern`. Missing ones are not
 * available in the browser yet. @type {Record<string, (...args: any[]) => any>} */
const RT_EXTERNS = {
  lrt_panic: (message, where) => rt_panic(message, where),
  lrt_time_sleep: (seconds) => rt_sleep(seconds),
  lrt_time_monotonic: () => (rt_now_ms() - rt_clock_start) / 1000,
  lrt_time_now: () => Date.now() / 1000,
  lrt_str_count: (text, sub) => (sub === "" ? [...text].length + 1 : text.split(sub).length - 1),
  lrt_str_rfind: (text, sub) => rt_srfind(text, sub),
  lrt_str_title: (text) => text.replace(/[A-Za-z]+/g, (w) => w[0].toUpperCase() + w.slice(1).toLowerCase()),
  lrt_str_capitalize: (text) => (text === "" ? "" : [...text][0].toUpperCase() + [...text].slice(1).join("").toLowerCase()),
  lrt_str_strip_chars: (text, chars, mode) => rt_strip(text, mode, chars),
  lrt_str_ord: (text) => text.codePointAt(0),
  lrt_str_chr_ok: (code) => (code >= 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff) ? 1 : 0),
  lrt_str_chr: (code) => String.fromCodePoint(code),
  lrt_str_class: (text, classId) => {
    const patterns = [/^\d+$/u, /^\p{L}+$/u, /^[\p{L}\p{N}]+$/u, /^\s+$/u];
    if (classId < 4) return patterns[classId].test(text) ? 1 : 0;
    const cased = /\p{L}/u.test(text);
    if (classId === 4) return cased && text === text.toUpperCase() && text !== text.toLowerCase() ? 1 : 0;
    return cased && text === text.toLowerCase() && text !== text.toUpperCase() ? 1 : 0;
  },
};

/** @param {string} symbol @param {any[]} args */
function rt_extern(symbol, args) {
  const f = RT_EXTERNS[symbol];
  if (!f) rt_panic(`\`${symbol}\` is not available in the browser yet`);
  return f(...args);
}

// --- exports (removed when the compiler inlines this file) ---
export {
  RtPanic, RtDict, RT_T, rt_panic, rt_float_repr, rt_fmt_int, rt_fmt_float, rt_fmt_str, rt_disp, rt_repr,
  rt_eq, rt_cmp, rt_key, rt_slen, rt_sslice, rt_sfind, rt_mod, rt_floordiv, rt_fixed, rt_scientific, rt_str_repr,
};
