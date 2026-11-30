// Dev server timings (P7.2): a cold `dev` on examples/notes until the page shows its list, and a
// saved edit until the page shows it. Vite and Playwright must be in the compiler's cache (run
// `fang dev` and `fang test --browser` once); Vite's own cache is emptied before each start.
//
//   node bench/dev.mjs COMPILER [RUNS]        (CHROMIUM names the browser)
import { spawn, execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { cpSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const compiler = resolve(process.argv[2]);
const runs = Number(process.argv[3] ?? 5);
const cache = process.env.FANG_CACHE ?? join(process.env.XDG_CACHE_HOME ?? join(process.env.HOME ?? "", ".cache"), "fang");
const { chromium } = createRequire(join(cache, "playwright-core@1.65.1/x.js"))("playwright-core");
const name = process.env.CHROMIUM ?? "chromium";
const executablePath = name.includes("/") ? name : execFileSync("which", [name], { encoding: "utf8" }).trim();
const browser = await chromium.launch({ executablePath });
const median = (/** @type {number[]} */ all) => Math.round(all.sort((a, b) => a - b)[all.length >> 1]);
/** @type {Record<string, number[]>} */
const times = { ready: [], page: [], edit: [] };
const work = mkdtempSync(join(tmpdir(), "dev-bench-"));
for (let i = 0; i < runs; i++) {
  const app = join(work, `notes-${i}`);
  cpSync(join(dirname(fileURLToPath(import.meta.url)), "../examples/notes"), app, { recursive: true });
  const vite = join(cache, "vite@6.4.3");
  for (const dir of readdirSync(vite).filter((d) => d.startsWith("dev-"))) {
    for (const d of readdirSync(join(vite, dir)).filter((d) => d.startsWith("vite-"))) rmSync(join(vite, dir, d), { recursive: true });
  }
  const start = performance.now();
  const server = spawn(compiler, ["dev", "app.fg", "--port", "5198"], { cwd: app, stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((r) => server.stdout.on("data", (d) => String(d).includes("watch") && r(undefined)));
  times.ready.push(performance.now() - start);
  const page = await browser.newPage();
  await page.goto("http://localhost:5198/");
  await page.waitForFunction("document.querySelector('#list li')", null, { polling: 5 });
  times.page.push(performance.now() - start);
  const file = join(app, "app.fg");
  for (let n = 0; n < 5; n++) {
    await page.waitForTimeout(200);
    const text = readFileSync(file, "utf8").replace(/Sign in\d*</, `Sign in${n}<`);
    const from = performance.now();
    writeFileSync(file, text);
    await page.waitForFunction((/** @type {string} */ t) => document.querySelector("#sign-in")?.textContent === t, `Sign in${n}`, { polling: 2 });
    times.edit.push(performance.now() - from);
  }
  await page.close();
  server.kill();
  await new Promise((r) => server.on("exit", r));
}
await browser.close();
rmSync(work, { recursive: true });
console.log(`ready ${median(times.ready)} ms, page ${median(times.page)} ms, edit ${median(times.edit)} ms (medians; worst ${Object.values(times).map((t) => Math.round(Math.max(...t))).join(", ")})`);
