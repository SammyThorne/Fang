// The test of every full-stack example: builds its frontend, runs its backend, compares the client
// with one made from the backend's document, then uses the app in Chromium.
//
//   node examples/fullstack-web/test.mjs COMPILER NAME [--write]
//
// NAME is viper, flask, django, go or node. `--write` writes the client instead of comparing it.
// VIPER, PYTHON and GO name those programs, CHROMIUM the browser, and PORT the port.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const env = process.env;
const [compilerArg, name, option] = process.argv.slice(2);
const compiler = resolve(compilerArg);
const here = join(dirname(fileURLToPath(import.meta.url)), `../fullstack-${name}`);
const out = mkdtempSync(join(tmpdir(), "fullstack-"));
const python = env.PYTHON ?? "python3";
const port = env.PORT ?? "8080";
const origin = `http://127.0.0.1:${port}`;

/** How to build a backend, how to run it, and where its document is. */
const backends = {
  viper: { build: [env.VIPER ?? "viper", "build", "server.vi", "-o", join(out, "server")], run: [join(out, "server")], document: "/docs/openapi.json" },
  flask: { run: [python, "server.py"], document: "/openapi.json" },
  django: { run: [python, "manage.py", "runserver", "--noreload", port], document: "/api/openapi.json" },
  go: { build: [env.GO ?? "go", "build", "-o", join(out, "server"), "."], run: [join(out, "server")], document: "/openapi.json" },
  node: { run: ["node", "server.js"], document: "/openapi.json" },
};
const backend = backends[name];
assert.ok(backend, `no example ${name}`);
const sh = ([command, ...args], cwd = here) => execFileSync(command, args, { cwd, stdio: "inherit" });

/** Playwright, in the cache that the compiler's own commands use. */
function playwright() {
  const cache = env.FANG_CACHE || (env.XDG_CACHE_HOME ? join(env.XDG_CACHE_HOME, "fang") : join(env.HOME ?? "", ".cache/fang"));
  const folder = join(cache, "playwright-core@1.65.1");
  if (!existsSync(join(folder, "node_modules/playwright-core"))) {
    mkdirSync(folder, { recursive: true });
    sh(["npm", "install", "--prefix", folder, "--no-save", "--ignore-scripts", "--no-audit", "--no-fund", "playwright-core@1.65.1"], folder);
  }
  return createRequire(join(folder, "x.js"))("playwright-core").chromium;
}

const build = () => sh([compiler, "build", "main.fg", "--release", "--dist", "dist", ...(name === "node" ? ["--ssr"] : [])]);
if (option !== "--write" || name === "node") build();
else mkdirSync(join(here, "dist"), { recursive: true });
if (name === "viper") sh([compiler, "build", "views.fg", "--emit-viper"]);
if (backend.build) sh(backend.build);

const server = spawn(backend.run[0], backend.run.slice(1), { cwd: here, env: { ...env, PORT: port }, stdio: "inherit" });
let exited = false;
server.on("exit", () => (exited = true));
server.on("error", (e) => {
  console.error(e.message);
  exited = true;
});

async function ready() {
  for (let i = 0; i < 300; i++) {
    assert.ok(!exited, "the backend stopped");
    const up = await fetch(`${origin}/api/notes`).then((r) => r.ok, () => false);
    if (up) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail("the backend does not answer");
}

/** The strictest policy a site can have. Every page is used under it, and breaking it fails the test. */
const policy = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; form-action 'self'; base-uri 'none'";

async function underPolicy(page, errors) {
  await page.route("**/*", async (route) => {
    if (route.request().resourceType() !== "document") return route.fallback();
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), "content-security-policy": policy } });
  });
  page.on("console", (m) => m.type() === "error" && m.text().includes("Content Security Policy") && errors.push(m.text()));
}

/** The client's code, without the comment that says where it came from. */
const code = (file) => readFileSync(file, "utf8").replace(/^(#.*\n)+/, "");

async function client() {
  if (option === "--write") return sh([compiler, "api", "import", `${origin}${backend.document}`]);
  sh([compiler, "api", "import", `${origin}${backend.document}`], out);
  assert.equal(code(join(here, "api.fg")), code(join(out, "api.fg")), "api.fg is out of date: run this with --write");
}

async function crossSite() {
  const send = (method, path) =>
    fetch(`${origin}${path}`, {
      method,
      headers: { "Content-Type": "application/json", "Origin": "https://evil.example", "Sec-Fetch-Site": "cross-site" },
      body: JSON.stringify({ title: "Forged", body: "" }),
    });
  for (const [method, path] of [["POST", "/api/notes"], ["PUT", "/api/notes/1"], ["DELETE", "/api/notes/1"]]) {
    const reply = await send(method, path);
    // Flask-WTF answers 400, the others 403.
    assert.ok(reply.status === 403 || reply.status === 400, `${method} from another site: ${reply.status}`);
  }
}

/** The HTML that pages come with: what the build wrote, and what the Viper and Node.js servers make. */
async function rendered(browser) {
  const html = async (path) => {
    const reply = await fetch(origin + path);
    assert.equal(reply.status, 200, path);
    return reply.text();
  };
  const about = readFileSync(join(here, "dist/about/index.html"), "utf8");
  assert.match(about, /<section id="about">.*Notes are kept in memory/s);
  // These servers give the page as it is. The others give the app, which makes it.
  if (name === "flask" || name === "go") assert.equal(await html("/about"), about);
  if (name === "viper") {
    const page = await html("/print");
    assert.match(page, /^<!doctype html><html lang="en">.*<h1>2 notes<\/h1><article><h2>Shopping<\/h2>/);
    assert.doesNotMatch(page, /<script/);
  }
  if (name === "node") {
    assert.match(await html("/"), /<div id="app"><div.*<li[^>]*><a href="\/notes\/1">Shopping<\/a><\/li>/s);
    assert.match(await html("/notes/2"), /<h2[^>]*>Ideas<\/h2>/);
    assert.equal((await fetch(`${origin}/nothing/here`)).status, 404);
    // What arrives is kept: no node is made again when the app attaches.
    const page = await browser.newPage();
    const errors = [];
    page.on("console", (m) => m.type() === "warning" && errors.push(m.text()));
    page.on("pageerror", (e) => errors.push(e.message));
    await underPolicy(page, errors);
    await page.route("**/*.js", async (route) => {
      await page.evaluate(() => (window.first = [...document.querySelectorAll("#app *")]));
      await route.continue();
    });
    await page.goto(`${origin}/`, { waitUntil: "networkidle" });
    assert.ok(await page.evaluate(() => window.first.length > 8 && window.first.every((n) => n.isConnected)));
    await page.click("#sign-in");
    await page.waitForSelector("a.button");
    assert.deepEqual(errors, []);
    await page.close();
  }
}

async function use(page) {
  const texts = (selector) => page.locator(selector).allTextContents();
  const path = () => new URL(page.url()).pathname;
  const go = (to) => page.goto(origin + to);

  await go("/");
  await page.waitForSelector("#list li");
  assert.deepEqual(await texts("#list li"), ["Shopping", "Ideas"]);

  // The form is checked by the rules in shared/models.vi.
  await page.click("#sign-in");
  await page.click("a.button");
  await page.click("#new [type=submit]");
  await page.getByText("Give the note a title").waitFor();
  await page.fill("[name=title]", "x".repeat(61));
  await page.click("#new [type=submit]");
  await page.getByText("Keep the title under 60 characters").waitFor();

  // Create.
  await page.fill("[name=title]", "  Holiday ");
  await page.fill("[name=body]", "Somewhere <b>warm</b> ☀");
  await page.click("#new [type=submit]");
  await page.waitForSelector("#detail article");
  assert.equal(path(), "/notes/3");
  assert.deepEqual(await texts("#detail h2"), ["Holiday"]);
  assert.deepEqual(await texts("#detail .body"), ["Somewhere <b>warm</b> ☀"]);

  // Update.
  await page.click("#detail a.button");
  await page.waitForSelector("#edit form");
  assert.equal(await page.inputValue("[name=title]"), "Holiday");
  await page.fill("[name=title]", "Summer holiday");
  await page.click("#edit [type=submit]");
  await page.waitForSelector("#detail article");
  assert.deepEqual(await texts("#detail h2"), ["Summer holiday"]);
  await page.click("h1 a");
  await page.waitForSelector("#list li");
  assert.deepEqual(await texts("#list li"), ["Shopping", "Ideas", "Summer holiday"]);

  // Delete. The note is gone from the server too.
  await page.goBack();
  await page.click("#delete");
  await page.waitForSelector("#list li");
  assert.deepEqual(await texts("#list li"), ["Shopping", "Ideas"]);
  await go("/notes/3");
  await page.getByText("HTTP 404").waitFor();

  // Deep links, and the router's own page for what is not there.
  await go("/notes/2");
  await page.waitForSelector("#detail article");
  assert.deepEqual(await texts("#detail h2"), ["Ideas"]);
  await go("/nothing/here");
  await page.waitForSelector("#missing");
  await go("/about");
  await page.waitForSelector("#about");
  await page.click("#about a");
  await page.waitForSelector("#list li");
}

let browser;
try {
  await ready();
  await client();
  if (option !== "--write") {
    await crossSite();
    const command = env.CHROMIUM || "chromium";
    const executablePath = command.includes("/") ? command : execFileSync("which", [command], { encoding: "utf8" }).trim();
    browser = await playwright().launch({ executablePath, args: ["--no-sandbox"] });
    await rendered(browser);
    const page = await browser.newPage();
    page.setDefaultTimeout(10_000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await underPolicy(page, errors);
    await use(page);
    assert.deepEqual(errors, []);
    // The policy is in force: an inline script does not run.
    await page.evaluate(() => document.body.append(Object.assign(document.createElement("script"), { text: "window.ran = 1" })));
    assert.equal(await page.evaluate(() => window.ran), undefined, "the policy is not in force");
    console.log(`ok ${name}`);
  }
} catch (e) {
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close();
  if (!exited) {
    server.kill();
    await new Promise((r) => server.on("exit", r));
  }
  rmSync(out, { recursive: true, force: true });
}
