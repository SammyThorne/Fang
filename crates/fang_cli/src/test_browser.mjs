// Runs a file's tests in Chromium with Playwright (P7.7): node test_browser.mjs PACKAGES SCRIPT
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { execFileSync } from "node:child_process";

const [packages, script] = process.argv.slice(2);
const { chromium } = createRequire(join(packages, "x.js"))("playwright-core");

/** The browser: `CHROMIUM`, or one that is installed, or Playwright's own. */
function executable() {
  const given = process.env.CHROMIUM;
  if (given && /[/\\]/.test(given)) return given;
  const names = given ? [given] : ["chromium", "chromium-browser", "google-chrome", "google-chrome-stable"];
  for (const name of names) {
    try {
      return execFileSync(process.platform === "win32" ? "where" : "which", [name], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    } catch {
      // the next one
    }
  }
  return undefined;
}

const server = createServer((req, res) => {
  const js = req.url === "/main.mjs";
  res.writeHead(200, { "content-type": js ? "text/javascript" : "text/html; charset=utf-8" });
  res.end(js ? readFileSync(script) : "<!doctype html><html><head><meta charset=utf-8></head><body></body></html>");
});
await new Promise((r) => server.listen(0, "127.0.0.1", () => r(undefined)));
const browser = await chromium.launch({ executablePath: executable() }).catch((e) => {
  console.error("cannot start Chromium (set CHROMIUM to its path): " + e.message.split("\n")[0]);
  process.exit(1);
});
const page = await browser.newPage();
let failed = false;
page.on("console", (m) => (m.type() === "error" ? process.stderr : process.stdout).write(m.text() + "\n"));
// A test that waits for what never happens must not hold everything up.
let last = Date.now();
let finished = () => {};
const done = new Promise((r) => {
  page.on("console", () => (last = Date.now()));
  setInterval(() => {
    if (Date.now() - last < 60000) return;
    failed = true;
    console.error("nothing happened for a minute");
    r(undefined);
  }, 500).unref();
  page.on("pageerror", (e) => {
    failed = true;
    console.error(e.message);
    r(undefined);
  });
  finished = () => r(undefined);
});
await page.exposeFunction("__tests_done", finished);
await page.goto(`http://127.0.0.1:${/** @type {any} */ (server.address()).port}/`);
await page.addScriptTag({ type: "module", url: "/main.mjs" });
await done;
await page.evaluate(() => 0);
await browser.close();
server.close();
process.exitCode = failed ? 1 : 0;
