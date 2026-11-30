// Check the compiler's HTML data (Viper's crates/lang_sema/src/check/html_data.txt, decision F24)
// against a real browser: every element must be a known HTML element, and every attribute should
// be reflected as a property of that element (or be one of the few the DOM does not reflect).
//
//   node scripts/check-html-data.mjs [path/to/html_data.txt]
//
// Uses headless Chromium (`chromium`, or CHROMIUM): the checks run in a page, and
// `--dump-dom` returns their result. Exits 1 if an element is unknown or an attribute is
// neither reflected nor listed below as known to be unreflected.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const path = process.argv[2] ?? join(import.meta.dirname, "../../new_language/crates/lang_sema/src/check/html_data.txt");
const lines = readFileSync(path, "utf8").split("\n");
const global = (lines.find((l) => l.startsWith("global:")) ?? "").slice(7).trim().split(/\s+/);
/** @type {Record<string, string[]>} */
const elements = {};
for (const line of lines) {
  const m = line.match(/^element (\S+):(.*)$/);
  if (m) elements[m[1]] = m[2].trim().split(/\s+/).filter(Boolean);
}

// Attributes the standard defines with no property of the same name (or with one only some
// browsers have yet). Checked by hand against the standard's IDL.
const UNREFLECTED = new Set([
  "class", "for", "http-equiv", "accept-charset", // reflected under other names: className, htmlFor, ...
  "is", "itemid", "itemprop", "itemref", "itemscope", "itemtype", "style", "alpha", "colorspace", "closedby",
  "writingsuggestions", "autocorrect", "blocking", "shadowrootclonable", "shadowrootdelegatesfocus",
  "shadowrootserializable", "shadowrootmode", "command", "commandfor", "color", "popovertargetaction", "popovertarget",
  "charset",
]);

const page = `<!doctype html><meta charset="utf-8"><body><script>
const elements = ${JSON.stringify(elements)};
const global = ${JSON.stringify(global)};
const out = { unknownElements: [], unreflected: [] };
const norm = (s) => s.toLowerCase().replace(/-/g, "");
for (const [tag, attrs] of Object.entries(elements)) {
  const el = document.createElement(tag);
  if (el instanceof HTMLUnknownElement) { out.unknownElements.push(tag); continue; }
  const props = new Set();
  for (let o = el; o; o = Object.getPrototypeOf(o)) for (const k of Object.getOwnPropertyNames(o)) props.add(norm(k));
  for (const a of [...global, ...attrs]) if (!props.has(norm(a))) out.unreflected.push(tag + " " + a);
}
document.body.textContent = JSON.stringify(out);
</script>`;

const dir = mkdtempSync(join(tmpdir(), "html-data-"));
try {
  writeFileSync(join(dir, "check.html"), page);
  const dom = execFileSync(process.env.CHROMIUM || "chromium", [
    "--headless=new", "--no-first-run", `--user-data-dir=${join(dir, "profile")}`, "--dump-dom", `file://${join(dir, "check.html")}`,
  ], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  const json = dom.match(/<body>(\{.*\})/s)?.[1];
  if (!json) throw new Error(`no result from the browser:\n${dom}`);
  const result = JSON.parse(json.replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"'));
  const problems = result.unreflected.filter((/** @type {string} */ e) => !UNREFLECTED.has(e.split(" ")[1]));
  for (const tag of result.unknownElements) console.log(`unknown element: <${tag}>`);
  for (const e of problems) console.log(`not reflected: ${e}`);
  const count = Object.keys(elements).length;
  console.log(`${count} elements checked; ${result.unknownElements.length} unknown, ${problems.length} attributes not reflected`);
  process.exitCode = result.unknownElements.length || problems.length ? 1 : 0;
} finally {
  rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
}
