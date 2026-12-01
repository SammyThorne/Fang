// Fang against Solid in js-framework-benchmark, keyed (P8.2, docs/performance.md): fails when an
// operation takes more than 1.5 times as long. Operations that do are run once more, and the better
// ratio counts, since a shared machine's numbers jump.
//
//   node bench/keyed.mjs COMPILER CHECKOUT       (CHROMIUM names the browser)
//
// CHECKOUT is a clone of js-framework-benchmark at 0f4e789 whose `server`, `webdriver-ts` and
// `frameworks/keyed/solid` are installed and built (bench/js-framework-benchmark/README.md).
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, readFileSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const LIMIT = 1.5;
const compiler = resolve(process.argv[2]);
const checkout = resolve(process.argv[3]);
const name = process.env.CHROMIUM ?? "chromium";
const chrome = name.includes("/") ? name : execFileSync("which", [name], { encoding: "utf8" }).trim();
const entry = join(checkout, "frameworks/keyed/fang");
rmSync(entry, { recursive: true, force: true });
cpSync(fileURLToPath(new URL("js-framework-benchmark", import.meta.url)), entry, { recursive: true });
execFileSync("npm", ["run", "build-prod"], { cwd: entry, env: { ...process.env, FANG: compiler }, stdio: "inherit" });

const server = spawn("npm", ["start"], { cwd: join(checkout, "server"), stdio: "ignore", detached: true });
const driver = join(checkout, "webdriver-ts");
const run = (args) => execFileSync("npm", ["run", ...args, "--headless", "--chromeBinary", chrome], { cwd: driver, stdio: ["ignore", "ignore", "inherit"] });
/** The nine CPU operations, by the names their results have. */
const operations = ["01_run1k", "02_replace1k", "03_update10th1k_x16", "04_select1k", "05_swap1k", "06_remove-one-1k", "07_create10k", "08_create1k-after1k_x2", "09_clear1k_x8"];
const version = (file, find) => find(JSON.parse(readFileSync(join(checkout, "frameworks/keyed", file), "utf8")));
const frameworks = [
  `fang-v${version("fang/package.json", (p) => p["js-framework-benchmark"].frameworkVersion)}-keyed`,
  `solid-v${version("solid/package-lock.json", (p) => p.packages["node_modules/solid-js"].version)}-keyed`,
];

/** The medians of some operations, for Fang and Solid, in ms of script and paint together. */
function measure(which) {
  const file = (framework, operation) => join(driver, "results", `${framework}_${operation}.json`);
  for (const operation of which) for (const framework of frameworks) rmSync(file(framework, operation), { force: true });
  // The driver sometimes stops at an operation whose trace has no samples. What it had not measured
  // then is measured again, once.
  for (let attempt = 0; ; attempt++) {
    const missing = which.filter((o) => frameworks.some((f) => !existsSync(file(f, o))));
    if (missing.length === 0) break;
    if (attempt === 2) throw new Error(`no results for ${missing.join(", ")}`);
    try {
      run(["bench", "--", "--benchmark", ...missing.map((o) => o.slice(0, 3)), "--framework", "keyed/fang", "keyed/solid"]);
    } catch (e) {
      console.error(`the driver stopped (${e.message.split("\n")[0]}); measuring what it had not again`);
    }
  }
  return new Map(which.map((o) => [o, frameworks.map((f) => JSON.parse(readFileSync(file(f, o), "utf8")).values.total.median)]));
}

let failed = true;
try {
  for (let i = 0; i < 100 && !(await fetch("http://localhost:8080/ls").then((r) => r.ok, () => false)); i++) await new Promise((r) => setTimeout(r, 200));
  run(["isKeyed", "keyed/fang", "--"]);
  const ratio = ([fang, solid]) => fang / solid;
  const best = measure(operations);
  const slow = operations.filter((o) => ratio(best.get(o)) > LIMIT);
  if (slow.length) for (const [o, times] of measure(slow)) if (ratio(times) < ratio(best.get(o))) best.set(o, times);
  for (const [o, times] of best) {
    console.log(`${ratio(times) > LIMIT ? "OVER" : "ok  "} ${o}: ${times.map((t) => t.toFixed(1)).join(" ms, ")} ms, ${ratio(times).toFixed(2)} of ${LIMIT}`);
  }
  failed = [...best.values()].some((times) => ratio(times) > LIMIT);
} finally {
  process.kill(-server.pid);
}
process.exit(failed ? 1 : 0);
