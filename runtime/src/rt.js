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

/** Debug builds: an `int` result must be exact (decision F7). Results within ±(2**53 - 1) always
 * are; a larger one is checked against the exact answer, computed with BigInt.
 * @param {string} op @param {number} a @param {number} b */
function rt_ci(op, a, b) {
  const r = op === "+" ? a + b : op === "-" ? a - b : op === "*" ? a * b : op === "neg" ? -a : a ** b;
  if (Number.isSafeInteger(r)) return r;
  if (Number.isInteger(r) && Number.isInteger(a) && Number.isInteger(b)) {
    const x = BigInt(a);
    const y = BigInt(b);
    const exact = op === "+" ? x + y : op === "-" ? x - y : op === "*" ? x * y : op === "neg" ? -x : x ** y;
    if (BigInt(r) === exact) return r;
  }
  rt_panic(`integer overflow: the result of this ${op === "neg" ? "negation" : "`" + op + "`"} is not exact beyond ±(2**53 - 1)`);
}

/** @param {number[]} xs */
function rt_ci_sum(xs, start = 0) {
  let total = start;
  for (const x of xs) total = rt_ci("+", total, x);
  return total;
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

// A Viper `str` holds UTF-8 bytes, and `bytes` keeps binary data in one, so it need not be valid
// UTF-8. A JS string cannot hold such bytes, so a byte that is not part of valid UTF-8 is kept as
// a lone code unit U+DC80 + byte, as Python's "surrogateescape" does. Valid text is unchanged,
// and these helpers turn escaped units back into their single bytes.

const rt_encoder = new TextEncoder();
const rt_escaped = /[\uDC80-\uDCFF]/;

/** @param {string} s */
function rt_ascii(s) {
  for (let i = 0; i < s.length; i++) if (s.charCodeAt(i) > 0x7f) return false;
  return true;
}

/** Whether the string carries escaped bytes, which are not valid UTF-8. @param {string} s */
function rt_has_raw_bytes(s) {
  if (!rt_escaped.test(s)) return false;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0xd800 && c < 0xdc00 && i + 1 < s.length) {
      const d = s.charCodeAt(i + 1);
      if (d >= 0xdc00 && d < 0xe000) {
        i++;
        continue;
      }
    }
    if (c >= 0xdc80 && c <= 0xdcff) return true;
  }
  return false;
}

/** The string's bytes. @param {string} s @returns {Uint8Array} */
function rt_utf8(s) {
  if (!rt_has_raw_bytes(s)) return rt_encoder.encode(s);
  const out = [];
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0xd800 && c < 0xdc00 && i + 1 < s.length) {
      const d = s.charCodeAt(i + 1);
      if (d >= 0xdc00 && d < 0xe000) {
        for (const b of rt_encoder.encode(s.slice(i, i + 2))) out.push(b);
        i++;
        continue;
      }
    }
    if (c >= 0xdc80 && c <= 0xdcff) out.push(c - 0xdc00);
    else for (const b of rt_encoder.encode(s[i])) out.push(b);
  }
  return Uint8Array.from(out);
}

/** Bytes back to a string: valid UTF-8 decodes as text, any other byte is escaped.
 * @param {Uint8Array} bytes */
function rt_from_utf8(bytes) {
  let out = "";
  let i = 0;
  const n = bytes.length;
  while (i < n) {
    const b = bytes[i];
    if (b < 0x80) {
      out += String.fromCharCode(b);
      i++;
      continue;
    }
    // The length and the valid range of the second byte, per RFC 3629.
    let len = 0, lo = 0x80, hi = 0xbf;
    if (b >= 0xc2 && b <= 0xdf) len = 2;
    else if (b >= 0xe0 && b <= 0xef) {
      len = 3;
      if (b === 0xe0) lo = 0xa0;
      if (b === 0xed) hi = 0x9f;
    } else if (b >= 0xf0 && b <= 0xf4) {
      len = 4;
      if (b === 0xf0) lo = 0x90;
      if (b === 0xf4) hi = 0x8f;
    }
    let ok = len > 0 && i + len <= n && bytes[i + 1] >= lo && bytes[i + 1] <= hi;
    for (let k = 2; ok && k < len; k++) ok = bytes[i + k] >= 0x80 && bytes[i + k] <= 0xbf;
    if (!ok) {
      out += String.fromCharCode(0xdc00 + b);
      i++;
      continue;
    }
    let cp = b & (0xff >> (len + 1));
    for (let k = 1; k < len; k++) cp = (cp << 6) | (bytes[i + k] & 0x3f);
    out += String.fromCodePoint(cp);
    i += len;
  }
  return out;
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
  return rt_from_utf8(bytes.subarray(a === undefined ? 0 : rt_slice_bound(a, n), b === undefined ? n : rt_slice_bound(b, n)));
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

/** @param {number} a @param {number} b @param {string} [where] @param {boolean} [checked] debug: the result must be exact */
function rt_ipow(a, b, where, checked) {
  if (b < 0) rt_panic("negative exponent for an int power", where);
  return checked ? rt_ci("**", a, b) : a ** b;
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
          if (error instanceof RangeError && /call stack/.test(error.message)) {
            // As in Viper, a stack overflow in a task ends the whole program.
            rt_flush();
            rt_ewrite("panic: stack overflow in a task\n  the task ran out of stack, which is usually a function that calls itself without end\n");
            if (rt_node) process.exit(101);
            throw error;
          }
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

/* ------------------------------------------------------------------ JSON (P1.10)
 * Ported from Viper's `lang_rt/src/json.rs` and `lang_codegen/src/json.rs`, so that encoded
 * text and decoding errors match Viper's exactly. Decoding reads the text once, straight into
 * typed values, checking RFC 8259 strictly (no comments, trailing commas, leading zeros or lone
 * surrogates). The first error is kept with its path (`addresses[1].zip`).
 *
 * Type descriptors carry what JSON needs: a struct's fields are [name, property, td, json name],
 * its `defaults` are thunks (or null) and `strict` is `@json(strict)`; an enum's variant fields
 * are [name, td, json name]; `jsonValue` marks `json.Value`; `jsonString` is [to, from] for a
 * type with its own `JsonString` implementation. */

const RT_JSON_MAX_DEPTH = 512;
/** The result of a read that failed; the reader holds the error. */
const RT_FAIL = Symbol("json failure");

/** @param {number} c */
function rt_json_ws(c) {
  return c === 32 || c === 9 || c === 10 || c === 13;
}

/** @param {string} s @param {number} pos */
function rt_json_skip_ws(s, pos) {
  while (pos < s.length && rt_json_ws(s.charCodeAt(pos))) pos++;
  return pos;
}

/** @param {string} s @param {number} pos */
function rt_json_hex4(s, pos) {
  const digits = s.slice(pos, pos + 4);
  return /^[0-9a-fA-F]{4}$/.test(digits) ? parseInt(digits, 16) : -1;
}

/** A string starting at the `"` at `pos`: [text, end] or throws [message, at]. @param {string} s @param {number} pos @returns {[string, number]} */
function rt_json_scan_string(s, pos) {
  let i = pos + 1;
  let out = "";
  let start = i;
  for (;;) {
    if (i >= s.length) throw ["the string has no closing quote", i];
    const c = s.charCodeAt(i);
    if (c === 34) {
      out += s.slice(start, i);
      return [out, i + 1];
    }
    if (c < 0x20) throw ["a control character must be escaped in a string", i];
    if (c !== 92) {
      i++;
      continue;
    }
    out += s.slice(start, i);
    if (i + 1 >= s.length) throw ["the string has no closing quote", i];
    const escape = s[i + 1];
    i += 2;
    switch (escape) {
      case '"': out += '"'; break;
      case "\\": out += "\\"; break;
      case "/": out += "/"; break;
      case "b": out += "\b"; break;
      case "f": out += "\f"; break;
      case "n": out += "\n"; break;
      case "r": out += "\r"; break;
      case "t": out += "\t"; break;
      case "u": {
        const unit = rt_json_hex4(s, i);
        if (unit < 0) throw ["`\\u` needs four hexadecimal digits", i];
        i += 4;
        if (unit >= 0xd800 && unit < 0xdc00) {
          const low = s[i] === "\\" && s[i + 1] === "u" ? rt_json_hex4(s, i + 2) : -1;
          if (!(low >= 0xdc00 && low < 0xe000)) throw ["an unpaired surrogate in a `\\u` escape", i];
          i += 6;
          out += String.fromCharCode(unit, low);
        } else if (unit >= 0xdc00 && unit < 0xe000) {
          throw ["an unpaired surrogate in a `\\u` escape", i];
        } else {
          out += String.fromCharCode(unit);
        }
        break;
      }
      default:
        throw [`invalid escape \`\\${escape}\``, i - 1];
    }
    start = i;
  }
}

/** A number at `pos`: [int or float, isInt, end], or throws a message. @param {string} s @param {number} pos @returns {[number, boolean, number]} */
function rt_json_scan_number(s, pos) {
  let i = pos;
  const isDigit = (/** @type {number} */ at) => at < s.length && s.charCodeAt(at) >= 48 && s.charCodeAt(at) <= 57;
  if (s[i] === "-") i++;
  if (s[i] === "0") {
    i++;
    if (isDigit(i)) throw "a number cannot have a leading zero";
  } else if (isDigit(i)) {
    while (isDigit(i)) i++;
  } else {
    throw "invalid number";
  }
  let integral = true;
  if (s[i] === ".") {
    integral = false;
    i++;
    if (!isDigit(i)) throw "a number needs digits after its decimal point";
    while (isDigit(i)) i++;
  }
  if (s[i] === "e" || s[i] === "E") {
    integral = false;
    i++;
    if (s[i] === "+" || s[i] === "-") i++;
    if (!isDigit(i)) throw "a number needs digits in its exponent";
    while (isDigit(i)) i++;
  }
  const text = s.slice(pos, i);
  if (integral) {
    // As Viper: integers that fit in 64 bits are ints (exact in Fang only to 2^53, F7).
    const big = BigInt(text);
    if (big >= -(1n << 63n) && big < 1n << 63n) return [Number(big), true, i];
  }
  const value = Number(text);
  if (!Number.isFinite(value)) throw "the number is too large";
  return [value, false, i];
}

/** Skip one value at `pos`, checking its syntax: the position after it, or throws [message, at].
 * @param {string} s @param {number} pos @param {number} depth @returns {number} */
function rt_json_skip(s, pos, depth) {
  if (depth > RT_JSON_MAX_DEPTH) throw ["the JSON is nested too deeply", pos];
  pos = rt_json_skip_ws(s, pos);
  const c = s[pos];
  if (c === '"') return rt_json_scan_string(s, pos)[1];
  if (c === "-" || (c >= "0" && c <= "9")) {
    try {
      return rt_json_scan_number(s, pos)[2];
    } catch (message) {
      throw [message, pos];
    }
  }
  if (c === "t" && s.startsWith("true", pos)) return pos + 4;
  if (c === "f" && s.startsWith("false", pos)) return pos + 5;
  if (c === "n" && s.startsWith("null", pos)) return pos + 4;
  if (c === "[" || c === "{") {
    const close = c === "[" ? "]" : "}";
    let i = rt_json_skip_ws(s, pos + 1);
    if (s[i] === close) return i + 1;
    for (;;) {
      if (c === "{") {
        if (s[i] !== '"') throw ["expected a string key", i];
        i = rt_json_scan_string(s, i)[1];
        i = rt_json_skip_ws(s, i);
        if (s[i] !== ":") throw ["expected `:` after the key", i];
        i++;
      }
      i = rt_json_skip(s, i, depth + 1);
      i = rt_json_skip_ws(s, i);
      if (s[i] === close) return i + 1;
      if (s[i] === ",") i = rt_json_skip_ws(s, i + 1);
      else throw [`expected \`,\` or \`${close}\``, i];
    }
  }
  if (pos >= s.length) throw ["unexpected end of the input", pos];
  throw ["invalid JSON value", pos];
}

class RtJsonReader {
  /** @param {string} input */
  constructor(input) {
    this.s = input;
    this.pos = 0;
    /** @type {boolean[]} one per open array or object: no element read from it yet */
    this.first = [];
    /** @type {(string|number)[]} keys, and array indexes as numbers */
    this.path = [];
    /** @type {[string, string] | null} message and path of the first error */
    this.error = null;
  }
  get depth() {
    return this.first.length;
  }
  failed() {
    return this.error !== null;
  }
  /** @param {string} message */
  fail(message) {
    if (this.error) return;
    let path = "";
    for (const part of this.path) {
      if (typeof part === "number") path += `[${part}]`;
      else path += (path === "" ? "" : ".") + part;
    }
    this.error = [message, path];
  }
  skipWs() {
    this.pos = rt_json_skip_ws(this.s, this.pos);
  }
  /** What the value here looks like, for messages. */
  found() {
    const c = this.s[this.pos];
    if (c === undefined) return "the end of the input";
    if (c === "{") return "an object";
    if (c === "[") return "an array";
    if (c === '"') return "a string";
    if (c === "t" || c === "f") return "a boolean";
    if (c === "n") return "null";
    if (c === "-" || (c >= "0" && c <= "9")) return "a number";
    return "`" + c + "`";
  }
  /** @param {string} what */
  expected(what) {
    this.fail(`expected ${what}, found ${this.found()}`);
  }
  /** @param {string} word */
  literal(word) {
    if (this.s.startsWith(word, this.pos)) {
      this.pos += word.length;
      return true;
    }
    return false;
  }
  /** @returns {string | null} */
  string() {
    this.skipWs();
    if (this.s[this.pos] !== '"') {
      this.expected("a string");
      return null;
    }
    try {
      const [text, end] = rt_json_scan_string(this.s, this.pos);
      this.pos = end;
      return text;
    } catch (error) {
      if (!Array.isArray(error)) throw error;
      this.pos = error[1];
      this.fail(error[0]);
      return null;
    }
  }
  /** @param {string} open @param {string} what */
  open(open, what) {
    if (this.failed()) return false;
    this.skipWs();
    if (this.s[this.pos] !== open) {
      this.expected(what);
      return false;
    }
    if (this.depth >= RT_JSON_MAX_DEPTH) {
      this.fail("the JSON is nested too deeply");
      return false;
    }
    this.pos++;
    this.first.push(true);
    return true;
  }
  /** Before the next element of the open array or object: 1 if there is one, 0 at its end, -1 on error. @param {string} close */
  next(close) {
    if (this.failed()) return -1;
    this.skipWs();
    const top = this.depth - 1;
    if (this.s[this.pos] === close) {
      this.pos++;
      this.first.pop();
      return 0;
    }
    if (!this.first[top]) {
      if (this.s[this.pos] !== ",") {
        this.expected(close === "]" ? "`,` or `]`" : "`,` or `}`");
        return -1;
      }
      this.pos++;
      this.skipWs();
      if (this.s[this.pos] === close) {
        this.fail("a trailing comma is not allowed");
        return -1;
      }
    }
    this.first[top] = false;
    return 1;
  }
  /** The next key with its `:` consumed; null at the end of the object or on error. */
  key() {
    if (this.next("}") !== 1) return null;
    const key = this.string();
    if (key === null) return null;
    this.skipWs();
    if (this.s[this.pos] !== ":") {
      this.expected("`:` after the key");
      return null;
    }
    this.pos++;
    return key;
  }
  readNull() {
    if (this.failed()) return false;
    this.skipWs();
    return this.literal("null");
  }
  /** @returns {[number, boolean] | null} */
  number() {
    if (this.failed()) return null;
    this.skipWs();
    const c = this.s[this.pos];
    if (!(c === "-" || (c >= "0" && c <= "9"))) return null;
    try {
      const [value, isInt, end] = rt_json_scan_number(this.s, this.pos);
      this.pos = end;
      return [value, isInt];
    } catch (message) {
      if (typeof message !== "string") throw message;
      this.fail(message);
      return null;
    }
  }
  readInt() {
    this.skipWs();
    const start = this.pos;
    const n = this.number();
    if (n === null) {
      if (!this.failed()) this.expected("an integer");
      return RT_FAIL;
    }
    if (!n[1]) {
      this.fail(`expected an integer, found ${this.s.slice(start, this.pos)}`);
      return RT_FAIL;
    }
    if (!Number.isSafeInteger(n[0])) {
      // An `int` is exact only to ±(2**53 - 1) in Fang (decision F7): refuse rather than round.
      this.fail(`the integer ${this.s.slice(start, this.pos)} is outside the exact range of \`int\` in the browser, ±(2**53 - 1)`);
      return RT_FAIL;
    }
    return n[0];
  }
  readFloat() {
    const n = this.number();
    if (n === null) {
      if (!this.failed()) this.expected("a number");
      return RT_FAIL;
    }
    return n[0];
  }
  readBool() {
    if (this.failed()) return RT_FAIL;
    this.skipWs();
    if (this.literal("true")) return true;
    if (this.literal("false")) return false;
    this.expected("a boolean");
    return RT_FAIL;
  }
  readStr() {
    if (this.failed()) return RT_FAIL;
    const s = this.string();
    return s === null ? RT_FAIL : s;
  }
  skipValue() {
    if (this.failed()) return false;
    try {
      this.pos = rt_json_skip(this.s, this.pos, this.depth);
      return true;
    } catch (error) {
      if (!Array.isArray(error)) throw error;
      this.pos = error[1];
      this.fail(error[0]);
      return false;
    }
  }
  /** The string value of `key` in the object starting here, without consuming anything; null
   * if there is none. @param {string} wanted */
  peekTag(wanted) {
    const s = this.s;
    let i = rt_json_skip_ws(s, this.pos);
    if (s[i] !== "{") return null;
    i = rt_json_skip_ws(s, i + 1);
    try {
      while (s[i] === '"') {
        const [key, end] = rt_json_scan_string(s, i);
        i = rt_json_skip_ws(s, end);
        if (s[i] !== ":") return null;
        i = rt_json_skip_ws(s, i + 1);
        if (key === wanted) return s[i] === '"' ? rt_json_scan_string(s, i)[0] : null;
        i = rt_json_skip_ws(s, rt_json_skip(s, i, this.depth + 1));
        if (s[i] !== ",") return null;
        i = rt_json_skip_ws(s, i + 1);
      }
    } catch (error) {
      if (!Array.isArray(error)) throw error;
      return null;
    }
    return null;
  }
  /** After the value, only whitespace may follow. */
  finish() {
    if (!this.failed()) {
      this.skipWs();
      if (this.pos < this.s.length) {
        this.path = [];
        this.fail("unexpected text after the JSON value");
      }
    }
    return !this.failed();
  }
}

/** Read a value of type `td`, or RT_FAIL. @param {RtJsonReader} r @param {any} td @returns {any} */
function rt_json_read(r, td) {
  if (td.jsonValue) return rt_json_read_value(r, td);
  if (td.jsonString) {
    const text = r.readStr();
    if (text === RT_FAIL) return RT_FAIL;
    const parsed = td.jsonString[1](text);
    if (!parsed.ok) {
      r.fail(parsed.e);
      return RT_FAIL;
    }
    return parsed.v;
  }
  switch (td.k) {
    case "int":
      return r.readInt();
    case "float":
      return r.readFloat();
    case "sized":
      return td.float ? r.readFloat() : r.readInt();
    case "bool":
      return r.readBool();
    case "str":
      return r.readStr();
    case "none":
      if (r.readNull()) return undefined;
      r.skipWs();
      r.expected("null");
      return RT_FAIL;
    case "opt":
      if (r.readNull()) return null;
      return rt_json_read(r, td.inner);
    case "list":
    case "frozenlist": {
      if (!r.open("[", "an array")) return RT_FAIL;
      const out = [];
      for (let i = 0; ; i++) {
        const more = r.next("]");
        if (more < 0) return RT_FAIL;
        if (more === 0) break;
        r.path.push(i);
        const v = rt_json_read(r, td.elem);
        if (v === RT_FAIL) return RT_FAIL;
        r.path.pop();
        out.push(v);
      }
      return out;
    }
    case "dict":
    case "frozendict": {
      if (td.val.k === "none") {
        // A set is read from an array; repeated elements are added once.
        if (!r.open("[", "an array")) return RT_FAIL;
        const set = new RtDict(td.key);
        for (let i = 0; ; i++) {
          const more = r.next("]");
          if (more < 0) return RT_FAIL;
          if (more === 0) break;
          r.path.push(i);
          const v = rt_json_read(r, td.key);
          if (v === RT_FAIL) return RT_FAIL;
          r.path.pop();
          set.set(v, undefined);
        }
        return set;
      }
      if (!r.open("{", "an object")) return RT_FAIL;
      const d = new RtDict(td.key);
      for (;;) {
        const key = r.key();
        if (key === null) {
          if (r.failed()) return RT_FAIL;
          break;
        }
        r.path.push(key);
        const v = rt_json_read(r, td.val);
        if (v === RT_FAIL) return RT_FAIL;
        r.path.pop();
        d.set(key, v);
      }
      return d;
    }
    case "tuple": {
      const message = `expected an array of ${td.items.length} elements`;
      if (!r.open("[", "an array")) return RT_FAIL;
      const out = [];
      for (let i = 0; i < td.items.length; i++) {
        if (r.next("]") !== 1) {
          r.fail(message);
          return RT_FAIL;
        }
        r.path.push(i);
        const v = rt_json_read(r, td.items[i]);
        if (v === RT_FAIL) return RT_FAIL;
        r.path.pop();
        out.push(v);
      }
      if (r.next("]") !== 0) {
        r.fail(message);
        return RT_FAIL;
      }
      return out;
    }
    case "struct": {
      const fields = td.fields.map((/** @type {any} */ f, /** @type {number} */ i) => [f[3], f[2], td.defaults[i]]);
      const values = rt_json_read_fields(r, fields, null, td.strict);
      if (values === RT_FAIL) return RT_FAIL;
      const v = Object.create(td.cls.prototype);
      td.fields.forEach((/** @type {any} */ f, /** @type {number} */ i) => (v[f[1]] = values[i]));
      return v;
    }
    case "enum": {
      const fieldless = td.variants.every((/** @type {any} */ variant) => variant[1].length === 0);
      let tag;
      if (fieldless) {
        tag = r.readStr();
        if (tag === RT_FAIL) return RT_FAIL;
      } else {
        tag = r.peekTag("type");
        if (tag === null) {
          r.skipWs();
          r.expected('an object with a string "type"');
          return RT_FAIL;
        }
      }
      const t = td.variants.findIndex((/** @type {any} */ variant) => variant[0] === tag);
      if (t < 0) {
        r.fail("unknown variant; expected one of " + td.variants.map((/** @type {any} */ variant) => `"${variant[0]}"`).join(", "));
        return RT_FAIL;
      }
      if (fieldless) return { t, f: [] };
      const fields = td.variants[t][1].map((/** @type {any} */ f) => [f[2], f[1], null]);
      const values = rt_json_read_fields(r, fields, "type", false);
      if (values === RT_FAIL) return RT_FAIL;
      return { t, f: values };
    }
    default:
      r.fail("this type cannot be read from JSON");
      return RT_FAIL;
  }
}

/** An object's fields, by JSON name: [json name, td, default thunk or null] each.
 * @param {RtJsonReader} r @param {any[][]} fields @param {string|null} skipKey @param {boolean} strict @returns {any} */
function rt_json_read_fields(r, fields, skipKey, strict) {
  if (!r.open("{", "an object")) return RT_FAIL;
  const values = new Array(fields.length);
  const seen = new Array(fields.length).fill(false);
  for (;;) {
    const key = r.key();
    if (key === null) {
      if (r.failed()) return RT_FAIL;
      break;
    }
    const index = fields.findIndex((f) => f[0] === key);
    if (index >= 0) {
      r.path.push(key);
      const v = rt_json_read(r, fields[index][1]);
      if (v === RT_FAIL) return RT_FAIL;
      r.path.pop();
      values[index] = v;
      seen[index] = true;
    } else if (key === skipKey || !strict) {
      if (!r.skipValue()) return RT_FAIL;
    } else {
      r.fail("unknown key " + rt_str_repr(key));
      return RT_FAIL;
    }
  }
  for (let i = 0; i < fields.length; i++) {
    if (seen[i]) continue;
    const [name, td, fallback] = fields[i];
    if (fallback) values[i] = fallback();
    else if (td.k === "opt") values[i] = null;
    else {
      r.fail(`missing key "${name}"`);
      return RT_FAIL;
    }
  }
  return values;
}

/** `json.Value`: whatever comes next. @param {RtJsonReader} r @param {any} td */
function rt_json_read_value(r, td) {
  const variant = (/** @type {string} */ name) => td.variants.findIndex((/** @type {any} */ v) => v[0] === name);
  if (r.failed()) return RT_FAIL;
  r.skipWs();
  const c = r.s[r.pos];
  if (c === "n") {
    r.readNull();
    return { t: variant("Null"), f: [] };
  }
  if (c === "t" || c === "f") {
    const b = r.readBool();
    return b === RT_FAIL ? RT_FAIL : { t: variant("Bool"), f: [b] };
  }
  if (c === "-" || (c >= "0" && c <= "9")) {
    const n = r.number();
    if (n === null) {
      if (!r.failed()) r.expected("a number");
      return RT_FAIL;
    }
    // An integer too large to be exact becomes the nearest Float (decision F19).
    const isInt = n[1] && Number.isSafeInteger(n[0]);
    return { t: variant(isInt ? "Int" : "Float"), f: [n[0]] };
  }
  if (c === '"') {
    const s = r.readStr();
    return s === RT_FAIL ? RT_FAIL : { t: variant("Str"), f: [s] };
  }
  if (c === "[" || c === "{") {
    const name = c === "[" ? "Array" : "Object";
    const payload = rt_json_read(r, td.variants[variant(name)][1][0][1]);
    return payload === RT_FAIL ? RT_FAIL : { t: variant(name), f: [payload] };
  }
  r.expected("a JSON value");
  return RT_FAIL;
}

/** `json.decode[T](text)`: `Result[T, json.JsonError]`. @param {string} text @param {any} resultTd @param {any} JsonError */
function rt_json_decode(text, resultTd, JsonError) {
  const r = new RtJsonReader(text);
  const v = rt_json_read(r, resultTd.ok);
  const finished = r.finish();
  if (v !== RT_FAIL && finished) return { ok: true, v };
  const [message, path] = r.error || ["invalid JSON", ""];
  return { ok: false, e: new JsonError(message, path) };
}

/** A string as a JSON string literal: `"`, `\` and control characters escaped, the rest as is.
 * @param {string} text */
function rt_json_string(text) {
  let out = '"';
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (c !== 34 && c !== 92 && c >= 0x20) continue;
    out += text.slice(start, i);
    if (c === 34) out += '\\"';
    else if (c === 92) out += "\\\\";
    else if (c === 10) out += "\\n";
    else if (c === 13) out += "\\r";
    else if (c === 9) out += "\\t";
    else if (c === 8) out += "\\b";
    else if (c === 12) out += "\\f";
    else out += "\\u00" + c.toString(16).padStart(2, "0");
    start = i + 1;
  }
  return out + text.slice(start) + '"';
}

/** The compact JSON text of a value. @param {any} v @param {any} td @returns {string} */
function rt_json_encode(v, td) {
  if (td.jsonValue) {
    const [, fields] = td.variants[v.t];
    return fields.length === 0 ? "null" : rt_json_encode(v.f[0], fields[0][1]);
  }
  if (td.jsonString) return rt_json_string(td.jsonString[0](v));
  switch (td.k) {
    case "none":
      return "null";
    case "int":
      return String(v);
    case "sized":
      return td.float ? (Number.isFinite(v) ? rt_float_repr(v) : "null") : String(v);
    case "float":
      return Number.isFinite(v) ? rt_float_repr(v) : "null";
    case "bool":
      return v ? "true" : "false";
    case "str":
      return rt_json_string(v);
    case "opt":
      return v === null ? "null" : rt_json_encode(v, td.inner);
    case "list":
    case "frozenlist":
      return "[" + v.map((/** @type {any} */ x) => rt_json_encode(x, td.elem)).join(",") + "]";
    case "tuple":
      return "[" + v.map((/** @type {any} */ x, /** @type {number} */ i) => rt_json_encode(x, td.items[i])).join(",") + "]";
    case "dict":
    case "frozendict":
      if (td.val.k === "none") return "[" + v.keys().map((/** @type {any} */ k) => rt_json_encode(k, td.key)).join(",") + "]";
      return "{" + v.items().map((/** @type {any[]} */ e) => rt_json_encode(e[0], td.key) + ":" + rt_json_encode(e[1], td.val)).join(",") + "}";
    case "struct":
      return "{" + td.fields.map((/** @type {any} */ f) => rt_json_string(f[3]) + ":" + rt_json_encode(v[f[1]], f[2])).join(",") + "}";
    case "enum": {
      const [name, fields] = td.variants[v.t];
      if (td.variants.every((/** @type {any} */ variant) => variant[1].length === 0)) return rt_json_string(name);
      let out = '{"type":' + rt_json_string(name);
      fields.forEach((/** @type {any} */ f, /** @type {number} */ i) => (out += "," + rt_json_string(f[2]) + ":" + rt_json_encode(v.f[i], f[1])));
      return out + "}";
    }
    case "dyn":
      return rt_json_encode(v.v, v.vt[0]);
    default:
      rt_panic("cannot encode this value as JSON");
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

/* ------------------------------------------------------------------ standard library externs
 * The `@extern` functions of Viper's standard library modules, ported from `lang_rt`. Errors
 * are recorded for the module's `last_error()` (`lrt_io_error`), as in Viper. */

let rt_last_error = "";

/** @param {string} message */
function rt_record_error(message) {
  rt_last_error = message;
}

/** Rust's `{:?}` for a string: double quotes, with escapes. @param {string} s */
function rt_debug_str(s) {
  let out = '"';
  for (const ch of s) {
    const c = ch.codePointAt(0) || 0;
    if (ch === '"') out += '\\"';
    else if (ch === "\\") out += "\\\\";
    else if (ch === "\n") out += "\\n";
    else if (ch === "\r") out += "\\r";
    else if (ch === "\t") out += "\\t";
    else if (c < 0x20 || c === 0x7f) out += "\\u{" + c.toString(16) + "}";
    else out += ch;
  }
  return out + '"';
}

/** Rust's `{:?}` for a character: single quotes. @param {string} ch */
function rt_debug_char(ch) {
  if (ch === "'") return "'\\''";
  if (ch === "\\") return "'\\\\'";
  return "'" + ch + "'";
}

/** The byte offset of UTF-16 index `i` in `s`. @param {string} s @param {number} i */
function rt_byte_offset(s, i) {
  return i === 0 || rt_ascii(s) ? i : rt_slen(s.slice(0, i));
}

/** The UTF-16 index of byte offset `b` in `s` (clamped to the string). @param {string} s @param {number} b */
function rt_char_index(s, b) {
  if (b <= 0) return 0;
  if (rt_ascii(s)) return Math.min(b, s.length);
  return rt_sslice(s, 0, b).length;
}

/* ---- re: Viper's (Rust's) regex syntax, translated to a JS RegExp ---- */

/** @type {{ re: RegExp, groups: Map<string, number> }[]} index 0 unused, so ids are positive */
const rt_regexes = [{ re: /(?:)/, groups: new Map() }];
/** Spans from the last find/find_all/split: [start, end] in bytes, or [-1, -1]. @type {number[][]} */
let rt_spans = [];

const rt_re_word = "\\p{Alphabetic}\\p{M}\\p{Nd}\\p{Pc}\\p{Join_Control}";

/** Translate a pattern, or throw an error message. @param {string} pattern @returns {[string, string, Map<string, number>]} */
function rt_re_translate(pattern) {
  let flags = "";
  let p = pattern;
  const inline = /^\(\?([imsU]+)\)/.exec(p);
  if (inline) {
    for (const f of inline[1]) {
      if (f === "U") throw "the `U` flag (lazy by default) is not supported in the browser";
      if (!flags.includes(f)) flags += f;
    }
    p = p.slice(inline[0].length);
  }
  let out = "";
  let inClass = false;
  let group = 0;
  /** @type {Map<string, number>} */
  const groups = new Map();
  for (let i = 0; i < p.length; i++) {
    const c = p[i];
    if (c === "\\") {
      const e = p[i + 1];
      if (e === undefined) throw "the pattern ends with a lone `\\`";
      i++;
      if (e >= "1" && e <= "9") throw "backreferences are not supported";
      if (e === "k") throw "backreferences are not supported";
      if (e === "d") out += inClass ? "\\p{Nd}" : "\\p{Nd}";
      else if (e === "D") out += inClass ? (() => { throw "`\\D` inside a class is not supported in the browser"; })() : "\\P{Nd}";
      else if (e === "w") out += inClass ? rt_re_word : "[" + rt_re_word + "]";
      else if (e === "W") out += inClass ? (() => { throw "`\\W` inside a class is not supported in the browser"; })() : "[^" + rt_re_word + "]";
      else if (e === "A") out += "^";
      else if (e === "z") out += "$";
      else if ((e === "p" || e === "P") && p[i + 1] !== "{") {
        out += "\\" + e + "{" + p[i + 1] + "}";
        i++;
      } else if (/[A-Za-z0-9]/.test(e)) out += "\\" + e;
      else out += "\\u{" + e.codePointAt(0).toString(16) + "}";
      continue;
    }
    if (inClass) {
      if (c === "]") inClass = false;
      if (c === "[" ) {
        if (p[i + 1] === ":") throw "POSIX classes such as `[:alpha:]` are not supported in the browser";
        out += "\\[";
        continue;
      }
      out += c;
      continue;
    }
    if (c === "[") {
      inClass = true;
      out += c;
      if (p[i + 1] === "^") {
        out += "^";
        i++;
      }
      if (p[i + 1] === "]") {
        out += "\\]";
        i++;
      }
      continue;
    }
    if (c === "(") {
      if (p[i + 1] !== "?") {
        group++;
        out += "(";
        continue;
      }
      const rest = p.slice(i + 2);
      const named = /^P?<([A-Za-z_][A-Za-z0-9_]*)>/.exec(rest);
      if (named) {
        group++;
        groups.set(named[1], group);
        out += "(?<" + named[1] + ">";
        i += 1 + named[0].length;
        continue;
      }
      if (rest.startsWith(":")) {
        out += "(?:";
        i += 2;
        continue;
      }
      if (/^(=|!|<=|<!)/.test(rest)) throw "look-around is not supported";
      throw "inline flags inside a pattern are not supported in the browser; put `(?i)` at the start";
    }
    out += c;
  }
  return [out, flags, groups];
}

/** @param {number} id */
function rt_regex(id) {
  return rt_regexes[id].re;
}

/** Spans of a match, in bytes. @param {string} text @param {RegExpExecArray} m */
function rt_re_match_spans(text, m) {
  const indices = /** @type {any} */ (m).indices;
  const spans = [];
  for (let g = 0; g < m.length; g++) {
    const span = indices[g];
    spans.push(span ? [rt_byte_offset(text, span[0]), rt_byte_offset(text, span[1])] : [-1, -1]);
  }
  return spans;
}

/** Every match, left to right, as a JS regex with the `g` flag finds them. @param {number} id @param {string} text */
function rt_re_all(id, text) {
  const re = rt_regex(id);
  re.lastIndex = 0;
  const out = [];
  for (let m = re.exec(text); m !== null; m = re.exec(text)) {
    out.push(m);
    if (m[0] === "") re.lastIndex += (text.codePointAt(re.lastIndex) || 0) > 0xffff ? 2 : 1;
  }
  return out;
}

/** Rust's replacement syntax: `$1`, `$name`, `${name}`, `$$`. @param {string} replacement @param {RegExpExecArray} m @param {Map<string, number>} groups */
function rt_re_expand(replacement, m, groups) {
  let out = "";
  for (let i = 0; i < replacement.length; i++) {
    const c = replacement[i];
    if (c !== "$") {
      out += c;
      continue;
    }
    if (replacement[i + 1] === "$") {
      out += "$";
      i++;
      continue;
    }
    let name;
    if (replacement[i + 1] === "{") {
      const end = replacement.indexOf("}", i + 2);
      if (end < 0) {
        out += c;
        continue;
      }
      name = replacement.slice(i + 2, end);
      i = end;
    } else {
      const word = /^[A-Za-z0-9_]+/.exec(replacement.slice(i + 1));
      if (!word) {
        out += c;
        continue;
      }
      name = word[0];
      i += name.length;
    }
    const index = /^\d+$/.test(name) ? Number(name) : groups.get(name);
    if (index !== undefined && index < m.length && m[index] !== undefined) out += m[index];
  }
  return out;
}

const RT_RE_EXTERNS = {
  /** @param {string} pattern */
  lrt_re_compile: (pattern) => {
    try {
      const [source, flags, groups] = rt_re_translate(pattern);
      rt_regexes.push({ re: new RegExp(source, "gdu" + flags), groups });
      return rt_regexes.length - 1;
    } catch (error) {
      rt_record_error(typeof error === "string" ? error : String(error instanceof Error ? error.message : error));
      return -1;
    }
  },
  /** @param {number} id @param {string} text */
  lrt_re_is_match: (id, text) => {
    const re = rt_regex(id);
    re.lastIndex = 0;
    return re.test(text) ? 1 : 0;
  },
  /** @param {number} id @param {string} text @param {number} start */
  lrt_re_find: (id, text, start) => {
    const re = rt_regex(id);
    re.lastIndex = rt_char_index(text, start);
    const m = re.exec(text);
    if (m === null) return 0;
    rt_spans = rt_re_match_spans(text, m);
    return rt_spans.length;
  },
  /** @param {number} id @param {string} text */
  lrt_re_find_all: (id, text) => {
    rt_spans = rt_re_all(id, text).map((m) => rt_re_match_spans(text, m)[0]);
    return rt_spans.length;
  },
  /** @param {number} id @param {string} text */
  lrt_re_split: (id, text) => {
    const pieces = [];
    let from = 0;
    for (const m of rt_re_all(id, text)) {
      const [a, b] = rt_re_match_spans(text, m)[0];
      pieces.push([from, a]);
      from = b;
    }
    pieces.push([from, rt_slen(text)]);
    rt_spans = pieces;
    return pieces.length;
  },
  /** @param {number} index @param {number} end */
  lrt_re_span: (index, end) => (rt_spans[index] ? rt_spans[index][end ? 1 : 0] : -1),
  /** @param {number} id @param {string} name */
  lrt_re_group_index: (id, name) => rt_regexes[id].groups.get(name) ?? -1,
  /** @param {number} id @param {string} text @param {string} replacement @param {number} all */
  lrt_re_replace: (id, text, replacement, all) => {
    const matches = rt_re_all(id, text);
    const used = all ? matches : matches.slice(0, 1);
    let out = "";
    let from = 0;
    for (const m of used) {
      out += text.slice(from, m.index) + rt_re_expand(replacement, m, rt_regexes[id].groups);
      from = m.index + m[0].length;
    }
    return out + text.slice(from);
  },
};

/* ---- bytes: data kept in a str, see rt_from_utf8 ---- */

const RT_BYTES_EXTERNS = {
  /** @param {string} data @param {number} index */
  lrt_bytes_at: (data, index) => {
    const bytes = rt_utf8(data);
    const i = index < 0 ? index + bytes.length : index;
    return i < 0 || i >= bytes.length ? -1 : bytes[i];
  },
  /** @param {string} data @param {number} start @param {number} end */
  lrt_bytes_slice: (data, start, end) => rt_sslice(data, start, end),
  /** @param {string} data */
  lrt_bytes_is_utf8: (data) => (rt_has_raw_bytes(data) ? 0 : 1),
  /** @param {string} data */
  lrt_bytes_repr: (data) => {
    const bytes = rt_utf8(data);
    const has = (/** @type {number} */ b) => bytes.includes(b);
    const quote = has(39) && !has(34) ? '"' : "'";
    let out = "b" + quote;
    for (const b of bytes) {
      if (b === 92) out += "\\\\";
      else if (b === 10) out += "\\n";
      else if (b === 13) out += "\\r";
      else if (b === 9) out += "\\t";
      else if (String.fromCharCode(b) === quote) out += "\\" + quote;
      else if (b >= 0x20 && b <= 0x7e) out += String.fromCharCode(b);
      else out += "\\x" + b.toString(16).padStart(2, "0");
    }
    return out + quote;
  },
  /** @param {string} data */
  lrt_bytes_hex: (data) => Array.from(rt_utf8(data), (b) => b.toString(16).padStart(2, "0")).join(""),
};

/* ---- uuid ---- */

/** @param {number} n */
function rt_random_bytes(n) {
  const out = new Uint8Array(n);
  globalThis.crypto.getRandomValues(out);
  return out;
}

/** @param {Uint8Array} bytes */
function rt_uuid_text(bytes) {
  let out = "";
  bytes.forEach((b, i) => {
    if (i === 4 || i === 6 || i === 8 || i === 10) out += "-";
    out += b.toString(16).padStart(2, "0");
  });
  return out;
}

let rt_last_v7 = [-Infinity, 0n];

const RT_UUID_EXTERNS = {
  lrt_uuid_v4: () => {
    const b = rt_random_bytes(16);
    b[6] = 0x40 | (b[6] & 0x0f);
    b[8] = 0x80 | (b[8] & 0x3f);
    return rt_uuid_text(b);
  },
  lrt_uuid_v7: () => {
    // RFC 9562 method 1, as Viper: a 42-bit counter within a millisecond, starting at random.
    const now = Math.floor(rt_now_ns_big() / 1000000n > BigInt(Number.MAX_SAFE_INTEGER) ? Number.MAX_SAFE_INTEGER : Number(rt_now_ns_big() / 1000000n));
    const fresh = rt_random_bytes(10);
    let start = 0n;
    for (let i = 0; i < 6; i++) start = (start << 8n) | BigInt(fresh[i]);
    start &= (1n << 41n) - 1n;
    let [ms, counter] = rt_last_v7;
    if (now > ms) [ms, counter] = [now, start];
    else if (counter + 1n < 1n << 42n) counter += 1n;
    else [ms, counter] = [ms + 1, start];
    rt_last_v7 = [ms, counter];
    const b = new Uint8Array(16);
    let t = BigInt(Math.max(ms, 0)) & ((1n << 48n) - 1n);
    for (let i = 5; i >= 0; i--) {
      b[i] = Number(t & 0xffn);
      t >>= 8n;
    }
    b[6] = 0x70 | Number((counter >> 38n) & 0x0fn);
    b[7] = Number((counter >> 30n) & 0xffn);
    b[8] = 0x80 | Number((counter >> 24n) & 0x3fn);
    b[9] = Number((counter >> 16n) & 0xffn);
    b[10] = Number((counter >> 8n) & 0xffn);
    b[11] = Number(counter & 0xffn);
    b.set(fresh.subarray(6), 12);
    return rt_uuid_text(b);
  },
  /** @param {string} text */
  lrt_uuid_parse: (text) => {
    const bytes = rt_utf8(text);
    if (bytes.length !== 36) {
      rt_record_error(`a UUID is 36 characters (8-4-4-4-12 hex digits with hyphens), not ${[...text].length}`);
      return null;
    }
    const shown = (/** @type {number} */ i) => {
      const ch = [...rt_from_utf8(bytes.subarray(i))][0];
      return ch === undefined || rt_has_raw_bytes(ch) ? "a byte that is not UTF-8" : "`" + ch + "`";
    };
    for (let i = 0; i < 36; i++) {
      const c = bytes[i];
      if (i === 8 || i === 13 || i === 18 || i === 23) {
        if (c !== 45) {
          rt_record_error(`expected \`-\` at position ${i + 1}, found ${shown(i)}`);
          return null;
        }
      } else if (!((c >= 48 && c <= 57) || (c >= 97 && c <= 102) || (c >= 65 && c <= 70))) {
        rt_record_error(`expected a hex digit at position ${i + 1}, found ${shown(i)}`);
        return null;
      }
    }
    return text.toLowerCase();
  },
  /** @param {string} data */
  lrt_uuid_from_bytes: (data) => {
    const bytes = rt_utf8(data);
    if (bytes.length !== 16) {
      rt_record_error(`a UUID is 16 bytes, not ${bytes.length}`);
      return null;
    }
    return rt_uuid_text(bytes);
  },
  /** @param {string} text */
  lrt_uuid_bytes: (text) => {
    const hex = text.replace(/-/g, "");
    const bytes = new Uint8Array(16);
    for (let i = 0; i < 16; i++) bytes[i] = parseInt(hex.slice(2 * i, 2 * i + 2), 16);
    return rt_from_utf8(bytes);
  },
};

/* ---- datetime (Viper's lang_rt/src/datetime.rs); time zones come from Intl ---- */

const RT_DAY = 86400;
let rt_fixed_clock = null;

/** Nanoseconds since the epoch, as a BigInt. */
function rt_now_ns_big() {
  if (rt_fixed_clock !== null) return BigInt(rt_fixed_clock);
  const ms = Date.now();
  const extra = typeof performance !== "undefined" ? Math.floor((performance.now() % 1) * 1e6) : 0;
  return BigInt(ms) * 1000000n + BigInt(extra);
}

/** @param {number} a @param {number} b */
function rt_div(a, b) {
  return Math.floor(a / b);
}

/** @param {number} a @param {number} b */
function rt_rem(a, b) {
  return ((a % b) + b) % b;
}

/** @param {number} year @param {number} month @param {number} day */
function rt_days_from_civil(year, month, day) {
  const y = month <= 2 ? year - 1 : year;
  const era = rt_div(y, 400);
  const yoe = y - era * 400;
  const mp = (month + 9) % 12;
  const doy = Math.floor((153 * mp + 2) / 5) + day - 1;
  const doe = yoe * 365 + Math.floor(yoe / 4) - Math.floor(yoe / 100) + doy;
  return era * 146097 + doe - 719468;
}

/** @param {number} days @returns {[number, number, number]} */
function rt_civil(days) {
  const z = days + 719468;
  const era = rt_div(z, 146097);
  const doe = z - era * 146097;
  const yoe = Math.floor((doe - Math.floor(doe / 1460) + Math.floor(doe / 36524) - Math.floor(doe / 146096)) / 365);
  const doy = doe - (365 * yoe + Math.floor(yoe / 4) - Math.floor(yoe / 100));
  const mp = Math.floor((5 * doy + 2) / 153);
  const d = doy - Math.floor((153 * mp + 2) / 5) + 1;
  const m = mp < 10 ? mp + 3 : mp - 9;
  return [yoe + era * 400 + (m <= 2 ? 1 : 0), m, d];
}

/** @param {number} y */
function rt_is_leap(y) {
  return y % 4 === 0 && (y % 100 !== 0 || y % 400 === 0);
}

/** @param {number} y @param {number} m */
function rt_month_days(y, m) {
  if (m === 2) return rt_is_leap(y) ? 29 : 28;
  return m === 4 || m === 6 || m === 9 || m === 11 ? 30 : 31;
}

/** @param {number} days */
function rt_weekday(days) {
  return rt_rem(days + 3, 7);
}

/** @param {number} n @param {number} width */
function rt_pad0(n, width) {
  return String(n).padStart(width, "0");
}

/** @param {number} year @param {number} month @param {number} day */
function rt_check_date(year, month, day) {
  if (year < 1 || year > 9999) throw `year ${year} is out of range (1 to 9999)`;
  if (month < 1 || month > 12) throw `month ${month} is out of range (1 to 12)`;
  const last = rt_month_days(year, month);
  if (day < 1 || day > last) throw `day ${day} is out of range for ${rt_pad0(year, 4)}-${rt_pad0(month, 2)} (1 to ${last})`;
}

class RtDtCursor {
  /** @param {string} text */
  constructor(text) {
    this.text = text;
    this.chars = [...text];
    this.at = 0; // a character index; positions in messages count bytes, which are the same for ASCII
  }
  peek() {
    return this.chars[this.at];
  }
  /** @param {string} wanted */
  unexpected(wanted) {
    const c = this.peek();
    const shown = rt_debug_str(this.text);
    if (c !== undefined) {
      const position = rt_slen(this.chars.slice(0, this.at).join("")) + 1;
      return `unexpected ${rt_debug_char(c)} at position ${position} in ${shown}: expected ${wanted}`;
    }
    return `${shown} ends early: expected ${wanted}`;
  }
  /** @param {number} count @param {string} what */
  digits(count, what) {
    let value = 0;
    for (let i = 0; i < count; i++) {
      const c = this.peek();
      if (c === undefined || c < "0" || c > "9") throw this.unexpected(what);
      value = value * 10 + (c.charCodeAt(0) - 48);
      this.at++;
    }
    return value;
  }
  /** @param {string} ch @param {string} what */
  expect(ch, what) {
    if (this.peek() !== ch) throw this.unexpected(what);
    this.at++;
  }
  end() {
    if (this.at !== this.chars.length) throw this.unexpected("the end of the text");
  }
}

/** @param {RtDtCursor} c */
function rt_parse_date_part(c) {
  const year = c.digits(4, "a four-digit year");
  c.expect("-", "`-`");
  const month = c.digits(2, "a two-digit month");
  c.expect("-", "`-`");
  const day = c.digits(2, "a two-digit day");
  rt_check_date(year, month, day);
  return rt_days_from_civil(year, month, day);
}

/** RFC 3339 (with Viper's leniencies): [utc seconds, nano, offset]. @param {string} text */
function rt_parse_datetime(text) {
  const c = new RtDtCursor(text);
  const days = rt_parse_date_part(c);
  const sep = c.peek();
  if (sep === "T" || sep === "t" || sep === " ") c.at++;
  else throw c.unexpected("`T` or a space between the date and the time");
  const hour = c.digits(2, "a two-digit hour");
  c.expect(":", "`:`");
  const minute = c.digits(2, "two-digit minutes");
  let second = 0;
  let nano = 0;
  if (c.peek() === ":") {
    c.at++;
    second = c.digits(2, "two-digit seconds");
    if (c.peek() === "." || c.peek() === ",") {
      c.at++;
      const start = c.at;
      for (let d = c.peek(); d !== undefined && d >= "0" && d <= "9"; d = c.peek()) {
        if (c.at - start === 9) throw c.unexpected("at most 9 digits of fractional seconds");
        nano = nano * 10 + (d.charCodeAt(0) - 48);
        c.at++;
      }
      if (c.at === start) throw c.unexpected("digits of fractional seconds");
      nano *= 10 ** (9 - (c.at - start));
    }
  }
  if (hour > 23) throw `hour ${hour} is out of range (0 to 23)`;
  if (minute > 59) throw `minute ${minute} is out of range (0 to 59)`;
  if (second > 60) throw `second ${second} is out of range (0 to 59)`;
  let offset;
  const z = c.peek();
  if (z === "Z" || z === "z") {
    c.at++;
    offset = 0;
  } else if (z === "+" || z === "-") {
    c.at++;
    const hours = c.digits(2, "a two-digit offset hour");
    let minutes = 0;
    let seconds = 0;
    if (c.peek() === ":") {
      c.at++;
      minutes = c.digits(2, "two-digit offset minutes");
      if (c.peek() === ":") {
        c.at++;
        seconds = c.digits(2, "two-digit offset seconds");
      }
    } else if (c.peek() !== undefined && c.peek() >= "0" && c.peek() <= "9") {
      minutes = c.digits(2, "two-digit offset minutes");
    }
    if (hours > 23 || minutes > 59 || seconds > 59) throw `the offset in ${rt_debug_str(text)} is out of range`;
    const total = hours * 3600 + minutes * 60 + seconds;
    offset = z === "-" ? -total : total;
  } else {
    throw c.unexpected("`Z` or an offset such as `+01:00`");
  }
  c.end();
  const local = days * RT_DAY + hour * 3600 + minute * 60 + second;
  return [local - offset, nano, offset];
}

let rt_parsed = [false, 0, 0];

/** Go's duration syntax: nanoseconds, or throws a message. @param {string} text */
function rt_parse_duration(text) {
  const invalid = (/** @type {string} */ why) => `invalid duration ${rt_debug_str(text)}: ${why}`;
  let rest = text;
  const negative = rest.startsWith("-");
  if (negative || rest.startsWith("+")) rest = rest.slice(1);
  if (rest === "0") return 0;
  if (rest === "") throw invalid("expected a number and a unit, such as `30s` or `1h30m`");
  const units = { ns: 1n, us: 1000n, "µs": 1000n, "μs": 1000n, ms: 1000000n, s: 1000000000n, m: 60000000000n, h: 3600000000000n };
  let total = 0n;
  while (rest !== "") {
    const whole = /^[0-9]*/.exec(rest)[0];
    rest = rest.slice(whole.length);
    let fraction = "";
    if (rest.startsWith(".")) {
      fraction = /^[0-9]*/.exec(rest.slice(1))[0];
      rest = rest.slice(1 + fraction.length);
    }
    if (whole === "" && fraction === "") throw invalid("expected a number");
    const unitText = /^[^0-9.]*/.exec(rest)[0];
    rest = rest.slice(unitText.length);
    if (unitText === "") throw invalid("a number needs a unit (ns, us, ms, s, m or h)");
    const unit = /** @type {any} */ (units)[unitText];
    if (unit === undefined) throw invalid(`unknown unit \`${unitText}\` (use ns, us, ms, s, m or h)`);
    let value = (whole === "" ? 0n : BigInt(whole)) * unit;
    let scale = unit;
    for (const digit of fraction) {
      scale /= 10n;
      if (scale === 0n) break;
      value += BigInt(digit) * scale;
    }
    total += value;
    if (total > 9223372036854775808n) throw invalid("too large");
  }
  if (negative) total = -total;
  if (total > 9223372036854775807n || total < -9223372036854775808n) throw invalid("too large");
  return Number(total);
}

/** @param {number} value @param {number} scale */
function rt_push_decimal(value, scale) {
  let out = String(Math.floor(value / scale));
  const fraction = value % scale;
  if (fraction > 0) out += "." + rt_pad0(fraction, Math.round(Math.log10(scale))).replace(/0+$/, "");
  return out;
}

/** @param {number} ns */
function rt_format_duration(ns) {
  if (ns === 0) return "0s";
  let out = ns < 0 ? "-" : "";
  const u = Math.abs(ns);
  if (u < 1e9) {
    const [scale, unit] = u < 1e3 ? [1, "ns"] : u < 1e6 ? [1e3, "µs"] : [1e6, "ms"];
    return out + rt_push_decimal(u, scale) + unit;
  }
  const hours = Math.floor(u / 3.6e12);
  const minutes = Math.floor(u / 6e10) % 60;
  const rest = u % 6e10;
  if (hours > 0) out += hours + "h";
  if (hours > 0 || minutes > 0) out += minutes + "m";
  return out + rt_push_decimal(rest, 1e9) + "s";
}

/** @param {number} offset @param {boolean} colon */
function rt_offset_text(offset, colon) {
  const minutes = Math.floor(Math.abs(offset) / 60);
  return (offset < 0 ? "-" : "+") + rt_pad0(Math.floor(minutes / 60), 2) + (colon ? ":" : "") + rt_pad0(minutes % 60, 2);
}

/** @param {number} seconds @param {number} nano @param {number} offset */
function rt_format_iso(seconds, nano, offset) {
  const local = seconds + offset;
  const days = rt_div(local, RT_DAY);
  const time = rt_rem(local, RT_DAY);
  const [y, m, d] = rt_civil(days);
  let out = `${rt_pad0(y, 4)}-${rt_pad0(m, 2)}-${rt_pad0(d, 2)}T${rt_pad0(Math.floor(time / 3600), 2)}:${rt_pad0(Math.floor(time / 60) % 60, 2)}:${rt_pad0(time % 60, 2)}`;
  if (nano > 0) out += "." + rt_pad0(nano, 9).replace(/0+$/, "");
  return out + (offset === 0 ? "Z" : rt_offset_text(offset, true));
}

const RT_DAY_NAMES = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const RT_MONTH_NAMES = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** @param {number} seconds @param {number} nano @param {number} offset @param {string} abbrev @param {string} pattern */
function rt_format_pattern(seconds, nano, offset, abbrev, pattern) {
  const local = seconds + offset;
  const days = rt_div(local, RT_DAY);
  const time = rt_rem(local, RT_DAY);
  const [y, m, d] = rt_civil(days);
  let out = "";
  const chars = [...pattern];
  for (let i = 0; i < chars.length; i++) {
    if (chars[i] !== "%") {
      out += chars[i];
      continue;
    }
    const directive = chars[++i];
    switch (directive) {
      case "Y": out += rt_pad0(y, 4); break;
      case "m": out += rt_pad0(m, 2); break;
      case "d": out += rt_pad0(d, 2); break;
      case "H": out += rt_pad0(Math.floor(time / 3600), 2); break;
      case "M": out += rt_pad0(Math.floor(time / 60) % 60, 2); break;
      case "S": out += rt_pad0(time % 60, 2); break;
      case "f": out += rt_pad0(Math.floor(nano / 1000), 6); break;
      case "z": out += rt_offset_text(offset, false); break;
      case "Z": out += abbrev; break;
      case "a": out += RT_DAY_NAMES[rt_weekday(days)].slice(0, 3); break;
      case "A": out += RT_DAY_NAMES[rt_weekday(days)]; break;
      case "b": out += RT_MONTH_NAMES[m - 1].slice(0, 3); break;
      case "B": out += RT_MONTH_NAMES[m - 1]; break;
      case "j": out += rt_pad0(days - rt_days_from_civil(y, 1, 1) + 1, 3); break;
      case "%": out += "%"; break;
      case undefined:
        throw `the format ${rt_debug_str(pattern)} ends with a lone \`%\`; write \`%%\` for a percent sign`;
      default:
        throw `unknown directive \`%${directive}\` in the format ${rt_debug_str(pattern)}; the directives are %Y %m %d %H %M %S %f %z %Z %a %A %b %B %j and %%`;
    }
  }
  return out;
}

/* Time zones. A browser has no zoneinfo files, so offsets and abbreviations come from Intl. Where
 * Intl has no abbreviation (it says "GMT+10:30"), the numeric form a TZif file uses is given
 * instead ("+1030"), as Viper would read from the database. */

/** @type {string[]} index 0 is UTC */
const rt_zones = ["UTC"];
/** @type {Map<string, Intl.DateTimeFormat>} */
const rt_zone_formats = new Map();

/** @param {string} name */
function rt_zone_format(name) {
  let f = rt_zone_formats.get(name);
  if (!f) {
    f = new Intl.DateTimeFormat("en-US", {
      timeZone: name, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", second: "numeric", era: "short",
    });
    rt_zone_formats.set(name, f);
  }
  return f;
}

/** The zone's offset from UTC, in seconds, at an instant. @param {string} name @param {number} seconds */
function rt_zone_offset(name, seconds) {
  const parts = rt_zone_format(name).formatToParts(new Date(seconds * 1000));
  const get = (/** @type {string} */ type) => Number(parts.find((p) => p.type === type)?.value);
  let year = get("year");
  if (parts.find((p) => p.type === "era")?.value === "BC") year = 1 - year;
  const local = rt_days_from_civil(year, get("month"), get("day")) * RT_DAY + get("hour") * 3600 + get("minute") * 60 + get("second");
  return local - seconds;
}

/** @param {string} name @param {number} seconds */
function rt_zone_abbrev(name, seconds) {
  const date = new Date(seconds * 1000);
  for (const locale of ["en-US", "en-GB"]) {
    const part = new Intl.DateTimeFormat(locale, { timeZone: name, timeZoneName: "short" }).formatToParts(date).find((p) => p.type === "timeZoneName");
    if (part && !/^(GMT|UTC)[+-]/.test(part.value)) return part.value;
  }
  const offset = rt_zone_offset(name, seconds);
  const minutes = Math.floor(Math.abs(offset) / 60);
  return (offset < 0 ? "-" : "+") + rt_pad0(Math.floor(minutes / 60), 2) + (minutes % 60 ? rt_pad0(minutes % 60, 2) : "");
}

/** @param {string} name @param {number} seconds */
function rt_zone_is_dst(name, seconds) {
  const [year] = rt_civil(rt_div(seconds, RT_DAY));
  const jan = rt_zone_offset(name, rt_days_from_civil(year, 1, 1) * RT_DAY);
  const jul = rt_zone_offset(name, rt_days_from_civil(year, 7, 1) * RT_DAY);
  return jan !== jul && rt_zone_offset(name, seconds) > Math.min(jan, jul);
}

/** The offset that applies to a local time (seconds as if in UTC): for a time that happens
 * twice, the earlier instant's; in a gap, the offset from before it. As Viper resolves it.
 * @param {string} name @param {number} local */
function rt_zone_resolve(name, local) {
  const early = rt_zone_offset(name, local - RT_DAY);
  const late = rt_zone_offset(name, local + RT_DAY);
  const valid = (/** @type {number} */ offset) => rt_zone_offset(name, local - offset) === offset;
  const a = valid(early);
  const b = valid(late);
  return a && b ? Math.max(early, late) : a ? early : b ? late : early;
}

/** @param {string} name */
function rt_zone_register(name) {
  const at = rt_zones.indexOf(name);
  if (at > 0) return at;
  rt_zones.push(name);
  return rt_zones.length - 1;
}

const RT_DT_EXTERNS = {
  lrt_dt_now_ns: () => Number(rt_now_ns_big()),
  /** @param {number} ns @param {number} on */
  lrt_dt_set_clock: (ns, on) => {
    rt_fixed_clock = on ? ns : null;
  },
  /** @param {number} year @param {number} month @param {number} day */
  lrt_dt_days: (year, month, day) => {
    try {
      rt_check_date(year, month, day);
      return rt_days_from_civil(year, month, day);
    } catch (message) {
      rt_record_error(String(message));
      return 0;
    }
  },
  /** @param {number} days @param {number} part */
  lrt_dt_civil: (days, part) => {
    const [y, m, d] = rt_civil(days);
    return [y, m, d, rt_weekday(days)][part] ?? days - rt_days_from_civil(y, 1, 1) + 1;
  },
  /** @param {string} text */
  lrt_dt_parse: (text) => {
    try {
      const [seconds, nano, offset] = rt_parse_datetime(text);
      rt_parsed = [true, nano, offset];
      return seconds;
    } catch (message) {
      rt_parsed = [false, 0, 0];
      rt_record_error(String(message));
      return 0;
    }
  },
  /** @param {number} part */
  lrt_dt_parsed: (part) => (part === 0 ? rt_parsed[1] : part === 1 ? rt_parsed[2] : rt_parsed[0] ? 1 : 0),
  /** @param {string} text */
  lrt_dt_parse_date: (text) => {
    try {
      const c = new RtDtCursor(text);
      const days = rt_parse_date_part(c);
      c.end();
      return days;
    } catch (message) {
      rt_record_error(String(message));
      return 0;
    }
  },
  /** @param {string} text */
  lrt_dt_parse_duration: (text) => {
    try {
      return rt_parse_duration(text);
    } catch (message) {
      rt_record_error(String(message));
      return 0;
    }
  },
  lrt_dt_duration_str: rt_format_duration,
  lrt_dt_format_iso: rt_format_iso,
  /** @param {number} seconds @param {number} nano @param {number} offset @param {string} abbrev @param {string} pattern */
  lrt_dt_format: (seconds, nano, offset, abbrev, pattern) => {
    try {
      return rt_format_pattern(seconds, nano, offset, abbrev, pattern);
    } catch (message) {
      rt_record_error(String(message));
      return "";
    }
  },
  /** @param {string} name */
  lrt_tz_load: (name) => {
    try {
      rt_zone_format(name).format(0);
      return rt_zone_register(name);
    } catch {
      rt_record_error(`unknown time zone ${rt_debug_str(name)}`);
      return 0;
    }
  },
  lrt_tz_local: () => {
    const name = new Intl.DateTimeFormat().resolvedOptions().timeZone;
    return !name || name === "UTC" || name === "Etc/UTC" ? 0 : rt_zone_register(name);
  },
  /** @param {number} id @param {number} seconds */
  lrt_tz_offset: (id, seconds) => (id === 0 ? 0 : rt_zone_offset(rt_zones[id], seconds)),
  /** @param {number} id @param {number} seconds */
  lrt_tz_abbrev: (id, seconds) => (id === 0 ? "UTC" : rt_zone_abbrev(rt_zones[id], seconds)),
  /** @param {number} id @param {number} seconds */
  lrt_tz_is_dst: (id, seconds) => (id !== 0 && rt_zone_is_dst(rt_zones[id], seconds) ? 1 : 0),
  /** @param {number} id @param {number} local */
  lrt_tz_resolve: (id, local) => (id === 0 ? 0 : rt_zone_resolve(rt_zones[id], local)),
  /** @param {number} id */
  lrt_tz_name: (id) => rt_zones[id] ?? "UTC",
};

/* ---- log: one line per message on standard error (the browser console) ---- */

let rt_log_level = -1;
let rt_log_json = false;

/** @param {string} level */
function rt_log_level_number(level) {
  switch (level.toLowerCase()) {
    case "debug": return 0;
    case "info": return 1;
    case "warn": case "warning": return 2;
    case "error": return 3;
    case "off": case "none": return 4;
    default: return 1;
  }
}

function rt_log_threshold() {
  if (rt_log_level < 0) {
    const env = rt_node ? process.env.FANG_LOG : undefined;
    rt_log_level = env === undefined ? 1 : rt_log_level_number(env);
  }
  return rt_log_level;
}

/** @param {number} millis */
function rt_log_timestamp(millis) {
  return new Date(millis).toISOString();
}

/** @param {string} text */
function rt_log_json_string(text) {
  let out = '"';
  for (const ch of text) {
    const c = ch.codePointAt(0) || 0;
    if (ch === '"') out += '\\"';
    else if (ch === "\\") out += "\\\\";
    else if (ch === "\n") out += "\\n";
    else if (ch === "\r") out += "\\r";
    else if (ch === "\t") out += "\\t";
    else if (c < 0x20 || c === 0x7f) out += "\\u" + c.toString(16).padStart(4, "0");
    else out += ch;
  }
  return out + '"';
}

/** @param {string} name @param {string} value */
function rt_log_text_field(name, value) {
  const odd = /[\s\p{Cc}="]/u;
  let n = name === "" ? "_" : "";
  for (const ch of name) n += odd.test(ch) ? "_" : ch;
  return " " + n + "=" + (value === "" || odd.test(value) ? rt_log_json_string(value) : value);
}

/** @param {string} level @param {string} message @param {string} fields */
function rt_log_write(level, message, fields) {
  const number = rt_log_level_number(level);
  if (number < rt_log_threshold()) return;
  const parts = fields.split("\0");
  /** @type {[string, string][]} */
  const pairs = [];
  for (let i = 0; i + 1 < parts.length; i += 2) pairs.push([parts[i], parts[i + 1]]);
  const time = rt_log_timestamp(Date.now());
  let line;
  if (rt_log_json) {
    line = '{"time":"' + time + '","level":' + rt_log_json_string(level.toLowerCase()) + ',"msg":' + rt_log_json_string(message);
    for (const [name, value] of pairs) {
      const key = ["time", "level", "msg", "request_id", "trace_id", "span_id"].includes(name) ? "_" + name : name;
      line += "," + rt_log_json_string(key) + ":" + rt_log_json_string(value);
    }
    line += "}";
  } else {
    line = time + " " + level.toUpperCase().padEnd(5) + " " + message;
    for (const [name, value] of pairs) line += rt_log_text_field(name, value);
  }
  rt_flush();
  rt_ewrite(line + "\n");
}

const RT_LOG_EXTERNS = {
  /** @param {string} level @param {string} message */
  lrt_log_write: (level, message) => rt_log_write(level, message, ""),
  /** @param {string} level @param {string} message @param {string} fields */
  lrt_log_write_fields: (level, message, fields) => rt_log_write(level, message, fields),
  /** @param {string} level */
  lrt_log_enabled: (level) => (rt_log_level_number(level) >= rt_log_threshold() ? 1 : 0),
  /** @param {string} level */
  lrt_log_set_level: (level) => {
    rt_log_level = rt_log_level_number(level);
  },
  /** @param {string} format */
  lrt_log_set_format: (format) => {
    rt_log_json = format === "json";
  },
};

/* ------------------------------------------------------------------ markup (Phase 2)
 * Markup f-strings are rewritten by the checker into calls of the Fang prelude's `__h_`
 * functions, which build this tree:
 *   { h: "el", tag, attrs: [name, value, ...], kids: [...] }   value null: left out;
 *                                                               "\0": present, written bare
 *   { h: "text", text }   { h: "frag", kids }   { h: "raw", html }   (from unsafe_html)
 * Children arrive as `Node` trait objects ({ v, vt }); a value that is not a markup node is a
 * user type implementing `Node`, shown as its `Display` text. Text and attribute values are
 * escaped when rendered, so a hole can never add markup. */

const RT_VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);

/** A child as a markup node. @param {any} x */
function rt_h_node(x) {
  if (x && x.vt && !x.h) {
    if (x.v && x.v.h) return x.v;
    // A user type implementing Node: its Display text (Node's first required trait).
    return { h: "text", text: String(x.vt[1][1](x.v)) };
  }
  return x;
}

/** @param {string} s */
function rt_h_escape(s) {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** @param {string} s */
function rt_h_escape_attr(s) {
  return rt_h_escape(s).replace(/"/g, "&quot;");
}

/** HTML text for a node. @param {any} node @returns {string} */
function rt_h_render(node) {
  node = rt_h_node(node);
  switch (node.h) {
    case "text":
      return rt_h_escape(node.text);
    case "raw":
      return node.html;
    case "frag":
      return node.kids.map(rt_h_render).join("");
    case "el": {
      let out = "<" + node.tag;
      for (let i = 0; i < node.attrs.length; i += 2) {
        const value = node.attrs[i + 1];
        if (value === null) continue;
        out += " " + node.attrs[i] + (value === "\0" ? "" : '="' + rt_h_escape_attr(value) + '"');
      }
      out += ">";
      if (RT_VOID.has(node.tag)) return out;
      return out + node.kids.map(rt_h_render).join("") + "</" + node.tag + ">";
    }
    default:
      return "";
  }
}

/** DOM nodes for a node, in the browser. @param {any} node @param {Document} doc @returns {globalThis.Node} */
function rt_h_dom(node, doc) {
  node = rt_h_node(node);
  switch (node.h) {
    case "text":
      return doc.createTextNode(node.text);
    case "raw": {
      const t = doc.createElement("template");
      t.innerHTML = node.html;
      return t.content;
    }
    case "frag": {
      const f = doc.createDocumentFragment();
      for (const kid of node.kids) f.appendChild(rt_h_dom(kid, doc));
      return f;
    }
    default: {
      const svg = node.tag === "svg" || node.svg;
      const el = svg ? doc.createElementNS("http://www.w3.org/2000/svg", node.tag) : doc.createElement(node.tag);
      for (let i = 0; i < node.attrs.length; i += 2) {
        const value = node.attrs[i + 1];
        if (value !== null) el.setAttribute(node.attrs[i], value === "\0" ? "" : value);
      }
      for (const kid of node.kids) {
        const k = rt_h_node(kid);
        if (svg && k.h === "el") k.svg = true;
        el.appendChild(rt_h_dom(k, doc));
      }
      return el;
    }
  }
}

/** A URL from a hole: `javascript:` and `vbscript:` URLs, and `data:` URLs other than images,
 * become `about:blank`. @param {string} url */
function rt_h_url(url) {
  const compact = url.replace(/[\u0000- ]/g, "").toLowerCase();
  if (/^(javascript|vbscript):/.test(compact)) return "about:blank";
  if (compact.startsWith("data:") && !/^data:image\/(png|gif|jpeg|webp|avif|bmp)[;,]/.test(compact)) return "about:blank";
  return url;
}

const RT_MARKUP_EXTERNS = {
  /** @param {string} tag @param {(string|null)[]} attrs @param {any[]} kids */
  lrt_h_el: (tag, attrs, kids) => ({ h: "el", tag, attrs, kids: kids.map(rt_h_node) }),
  /** @param {string} text */
  lrt_h_text: (text) => ({ h: "text", text }),
  /** @param {any[]} kids */
  lrt_h_frag: (kids) => ({ h: "frag", kids: kids.map(rt_h_node) }),
  lrt_h_render: rt_h_render,
  lrt_h_url: rt_h_url,
  /** @param {string} html */
  lrt_unsafe_html: (html) => ({ h: "raw", html }),
  /** `mount(selector, node)`: in a browser, the node replaces the element's content; elsewhere
   * the HTML is printed. @param {string} selector @param {any} node */
  lrt_mount: (selector, node) => {
    const doc = typeof document !== "undefined" ? document : null;
    if (!doc) {
      rt_write(rt_h_render(node) + "\n");
      return;
    }
    const target = doc.querySelector(selector);
    if (!target) rt_panic(`mount(): nothing in the page matches ${rt_str_repr(selector)}`);
    target.replaceChildren(rt_h_dom(node, doc));
  },
};

/* ------------------------------------------------------------------ externs */

/** Functions the prelude and standard library bind with `@extern`. Missing ones are not
 * available in the browser yet. @type {Record<string, (...args: any[]) => any>} */
const RT_EXTERNS = {
  ...RT_MARKUP_EXTERNS,
  ...RT_RE_EXTERNS,
  ...RT_BYTES_EXTERNS,
  ...RT_UUID_EXTERNS,
  ...RT_LOG_EXTERNS,
  ...RT_DT_EXTERNS,
  // The last error, which reading clears, as in Viper.
  lrt_io_error: () => {
    const message = rt_last_error;
    rt_last_error = "";
    return message;
  },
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
  RtJsonReader, rt_json_read, RT_FAIL,
};
