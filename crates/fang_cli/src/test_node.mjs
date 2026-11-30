// Runs a file's tests in Node.js with happy-dom (P7.7): node test_node.mjs PACKAGES SCRIPT
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { join } from "node:path";

const [packages, script] = process.argv.slice(2);
const { Window } = await import(pathToFileURL(createRequire(join(packages, "x.js")).resolve("happy-dom")).href);
const window = new Window({ url: "http://localhost/" });
// What a page's code finds as globals. Timers, `fetch`, `URL` and the like stay Node's.
for (const name of Object.getOwnPropertyNames(window)) {
  if (!(name in globalThis) || name === "Event" || name === "CustomEvent" || name === "EventTarget" || name === "navigator") {
    try {
      Object.defineProperty(globalThis, name, { value: window[name], writable: true, configurable: true });
    } catch {
      // not needed
    }
  }
}
for (const name of ["addEventListener", "removeEventListener", "dispatchEvent"]) globalThis[name] = window[name].bind(window);
for (const name of ["window", "self", "document", "location", "history"]) {
  Object.defineProperty(globalThis, name, { value: name === "self" ? window : window[name] ?? window, writable: true, configurable: true });
}
await import(pathToFileURL(script).href);
