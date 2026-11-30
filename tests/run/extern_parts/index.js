// What tests/run/extern_js.fg and extern_js_checks.fg declare. `show` says exactly what arrived.
export const show = (...args) =>
  args
    .map(function text(v) {
      if (v === undefined) return "undefined";
      if (typeof v === "function") return "function";
      if (Array.isArray(v)) return "[" + v.map(text).join(", ") + "]";
      if (v && typeof v === "object") {
        const name = v.constructor === Object ? "" : v.constructor.name;
        return name + "{" + Object.entries(v).map(([k, x]) => k + ": " + text(x)).join(", ") + "}";
      }
      return JSON.stringify(v);
    })
    .join(" ");
export const echo = (v) => v;
export const nothing = (v) => (v ? null : undefined);
export const fail = (message) => {
  throw new TypeError(message);
};
export const failText = (message) => {
  throw message;
};
export const callTwice = (f) => [f(1), f(2)];
export const callLater = (f) => {
  const r = f("now");
  return show(r instanceof Promise);
};
export const adder = (n) => (m) => n + m;
export const throwing = () => () => fail("from a callback");
export const attempt = (f) => {
  try {
    f();
    return "fine";
  } catch (e) {
    return e.message;
  }
};
export const bare = () => ({ itemCount: 3, "data-id": "x" });
export const wrong = () => ({ items: [{ itemCount: 1 }, { itemCount: "two" }] });
export const half = () => 1.5;
export class Counter {
  #n;
  constructor(start) {
    if (start < 0) throw new RangeError("start is negative");
    this.#n = start;
  }
  addMany(...numbers) {
    for (const n of numbers) this.#n += n;
    return this;
  }
  value() {
    return this.#n;
  }
  static zero() {
    return new Counter(0);
  }
}
export default { name: "tools", greet(who = "you") { return this.name + " greets " + who; } };
