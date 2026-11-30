// What the program names by path.
let held = null;
export const label = (n) => "bars: " + n;
export const hold = (f) => {
  held = f;
};
export const release = (...args) => held(...args);
export const tagOf = (element) => element.tagName;
window.release = release;
