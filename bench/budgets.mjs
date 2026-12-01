// The budgets that CI enforces (P8.2, docs/performance.md): the size of the runtime that a program
// ships, what programs do not ship, and the time to compile examples/notes.
//
//   node bench/budgets.mjs COMPILER        (a release build of the compiler; needs gzip)
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const compiler = resolve(process.argv[2]);
const root = fileURLToPath(new URL("..", import.meta.url));
const failures = [];
const report = (what, got, limit, unit) => {
  console.log(`${got <= limit ? "ok  " : "OVER"} ${what}: ${got} of ${limit} ${unit}`);
  if (got > limit) failures.push(what);
};

/** A program's release JavaScript. */
const build = (program, env = {}) =>
  execFileSync(compiler, ["build", program, "--emit=js"], { cwd: root, env: { ...process.env, FANG_RELEASE: "1", ...env }, stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1 << 26 });
// Node's own gzip is not the same in every version. This one is.
const gzip = (bytes) => execFileSync("gzip", ["-9nc"], { input: bytes }).length;

for (const [program, limit] of [["tests/dom/counter.fg", 7_500], ["examples/todomvc/app.fg", 10_000]]) {
  const js = build(program);
  // The runtime ends with the last registration of its externs.
  const ends = [...js.toString("latin1").matchAll(/^Object\.assign\(\$\w+, \$\w+\);\n/gm)].map((m) => m.index + m[0].length);
  report(`${program}, runtime`, gzip(js.subarray(0, ends.at(-1))), limit, "bytes of gzip");
}

// Features that a program does not use are not in it (P8.2).
const features = { router: "popstate", stores: "no `Store[", resources: "__res", requests: "fetch(" };
for (const [program, unused] of [
  ["tests/dom/counter.fg", ["router", "stores", "resources", "requests"]],
  ["examples/todomvc/app.fg", ["router", "stores", "resources", "requests"]],
]) {
  const js = build(program).toString();
  for (const feature of unused) report(`${program}, ${feature}`, js.split(features[feature]).length - 1, 0, "mentions");
}
// The check itself: the notes app uses all of them.
const notes = build("examples/notes/app.fg").toString();
for (const feature of ["router", "stores", "resources", "requests"]) if (!notes.includes(features[feature])) failures.push(`no ${feature} in examples/notes: update the names that are looked for`);

const out = mkdtempSync(join(tmpdir(), "budgets-"));
const times = [];
for (let i = 0; i < 21; i++) {
  const start = performance.now();
  execFileSync(compiler, ["build", "examples/notes/app.fg", "-o", join(out, "app.js")], { cwd: root, stdio: "ignore" });
  times.push(performance.now() - start);
}
rmSync(out, { recursive: true });
report("examples/notes, compiling (median of 21)", Math.round(times.sort((a, b) => a - b)[10]), 100, "ms");

if (failures.length) {
  console.error(`over budget: ${failures.join(", ")}`);
  process.exit(1);
}
