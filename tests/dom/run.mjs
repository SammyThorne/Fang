// DOM tests (P2.5, P3.3-P3.8): each tests/dom/*.fg is compiled, loaded into headless Chromium
// with a `<div id="app">`, and driven by its `# dom:` lines, in order:
//
//   # dom: expect SELECTOR => HTML    the element's innerHTML (after updates have settled)
//   # dom: click SELECTOR             el.click()
//   # dom: dblclick SELECTOR          a bubbling `dblclick`
//   # dom: blur SELECTOR              el.blur()
//   # dom: input SELECTOR TEXT        set .value, then an `input` event (SELECTOR has no spaces here)
//   # dom: change SELECTOR TEXT       set .value, then a `change` event
//   # dom: key SELECTOR KEY           `keydown` with that key
//   # dom: submit SELECTOR            form.requestSubmit()
//   # dom: eval JS => VALUE           JSON.stringify of the expression's value (split at the last ` =>`)
//   # dom: errors                     uncaught errors are expected (otherwise any fails the test)
//   # dom: goto PATH                load that address in the tab, as typed there
//   # dom: reload                   load the page again
//   # dom: back / # dom: forward    move in the tab's history
//   # dom: wait JS                  until the expression is true (for what loads or is animated)
//   # dom: gc                         collect garbage before checking a WeakRef
//
// An address that is no file gives the program's page, as a server for single-page apps does, so
// routes can be loaded directly. A program's `# dom: start PATH` line is where it is loaded first.
//
// `window.$listeners` lists every addEventListener call as [type, tag]; `ids()` gives the
// `data-id`s in the page in order, `focused()` the `data-id` around the focused element, and
// `texts(SELECTOR)` the text of each match, joined with `,`.
//
// An example with a `test.dom` (examples/NAME/test.dom) is tested the same way: its `app.fg` is
// compiled and the `# dom:` and `# expect:` lines are read from `test.dom`.
//
// `npm/` is a project with packages (P6.3), built as one in a copy: it needs npm, and a network or
// a warm npm cache the first time.
//
// `# expect:` lines are the program's printed output, as in tests/run. Chromium is driven over the
// DevTools protocol with Node's built-in WebSocket: no extra packages.
//
// With `SSR=1`, every page is written by the module that `build --ssr` makes, and the program has to
// attach to it (P5.6): no element is made or removed before the page's load event.
//
// With `STATIC=debug` or `STATIC=release`, every page is what `build --static` writes, opened from disk
// (F47). The page names no encoding, so the program's text must arrive right without one.
//
//   node tests/dom/run.mjs COMPILER [FILTER]      (CHROMIUM names the browser; default `chromium`)

import { spawn, spawnSync, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname, basename, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

// Node 20 has WebSocket, which talks to the browser, only with this flag.
if (typeof WebSocket === "undefined") {
  const again = spawnSync(process.execPath, ["--experimental-websocket", ...process.argv.slice(1)], { stdio: "inherit" });
  process.exit(again.status ?? 1);
}

const here = dirname(fileURLToPath(import.meta.url));
const [compilerArg, filter] = process.argv.slice(2);
const compiler = compilerArg && resolve(compilerArg);
if (!compiler) {
  console.error("usage: node tests/dom/run.mjs COMPILER [FILTER]");
  process.exit(2);
}
const examples = join(here, "../../examples");
/** Programs that a server cannot render, and why. @type {Record<string, string>} */
const NOT_SSR = {
  resources: "its requests are answered in the page only",
  resource_shared: "a loader panics as soon as the page is there",
  store_missing: "it panics",
  styles: "a server's page has every style sheet from the start",
  stores: "it has a div in a p, which HTML text cannot",
};
/** Programs that a page opened from disk cannot run, and why. @type {Record<string, string>} */
const NOT_STATIC = {
  http_client: "it asks the server that its page came from",
  refs_events: "it expects the address of its page",
};
const ssr = !!process.env.SSR;
const fromDisk = process.env.STATIC ?? "";
if (!["", "debug", "release"].includes(fromDisk)) throw new Error("STATIC is `debug` or `release`");
/** Whether a program has routes, which need a server. @param {{script: string, program: string}} t */
const routed = (t) => /^@route\b/m.test(readFileSync(t.program || t.script, "utf8"));
/** @type {{label: string, name: string, program: string, script: string, project?: string}[]} */
const tests = [
  ...readdirSync(here)
    .filter((f) => f.endsWith(".fg"))
    .sort()
    .map((f) => ({ label: f, name: f.replace(/\.[^.]+$/, ""), program: join(here, f), script: join(here, f) })),
  ...readdirSync(examples, { withFileTypes: true })
    .filter((d) => d.isDirectory() && existsSync(join(examples, d.name, "test.dom")))
    .map((d) => d.name)
    .sort()
    .map((d) => ({ label: `examples/${d}`, name: `example-${d}`, program: join(examples, d, "app.fg"), script: join(examples, d, "test.dom") })),
  { label: "npm", name: "npm", program: "", script: join(here, "npm/src/main.fg"), project: join(here, "npm") },
].filter((t) => (!filter || t.label.includes(filter)) && !(ssr && (t.project || t.name in NOT_SSR)) && !(fromDisk && (t.name in NOT_STATIC || routed(t))));
const work = mkdtempSync(join(tmpdir(), "dom-tests-"));

// ---- a page server: /NAME.html and /NAME.js from the work directory
/** The program being tested: its page answers every address that is not a file. */
let current = "";
const types = /** @type {Record<string, string>} */ ({ js: "text/javascript", css: "text/css" });
// Pages must work under this policy (P8.1): no inline script and no `eval`. Only `style="..."` that a
// program writes needs a permission.
const policy = "default-src 'none'; script-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; font-src 'self'; form-action 'self'; base-uri 'none'; object-src 'none'";
/** What a package that a program uses needs besides. @type {Record<string, string>} */
const extra = { npm: "; worker-src blob:" };
/** The paths asked for, for `requests`. @type {string[]} */
let requests = [];
/** What renders the page of the program being tested. @type {null | ((url: string, api: string) => Promise<any>)} */
let render = null;
const server = createServer(async (req, res) => {
  const path = new URL(req.url ?? "/", "http://x").pathname;
  if (path === "/api/token-check") {
    res.writeHead(404, { "Content-Type": "text/plain" });
    res.end(req.headers["x-test-token"] ?? "no token");
    return;
  }
  if (path === "/requests") {
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify(requests));
    return;
  }
  const name = (basename(path) && existsSync(join(work, basename(path)))) || /\.(js|css)$/.test(path) ? basename(path) : current + ".html";
  requests.push(ssr ? basename(path).replace(/-[0-9a-f]{8}\./, ".") : basename(path));
  if (render && name === current + ".html") {
    try {
      const { html, status } = await render(req.url ?? "/", origin);
      res.writeHead(status === 404 ? 200 : status, { "content-type": "text/html; charset=utf-8", "content-security-policy": policy + (extra[current] ?? "") });
      res.end(html);
    } catch (e) {
      res.writeHead(500);
      res.end(String(/** @type {any} */ (e).message));
    }
    return;
  }
  try {
    const body = readFileSync(join(work, name));
    res.writeHead(200, { "content-type": types[name.split(".").pop() ?? ""] ?? "text/html; charset=utf-8", "content-security-policy": policy + (extra[current] ?? "") });
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end();
  }
});
await new Promise((r) => server.listen(0, "127.0.0.1", () => r(undefined)));
const origin = `http://127.0.0.1:${/** @type {any} */ (server.address()).port}`;

// ---- the browser
const browser = spawn(
  process.env.CHROMIUM || "chromium",
  ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${join(work, "profile")}`, "--no-first-run", "--no-default-browser-check", "about:blank"],
  { stdio: ["ignore", "ignore", "pipe"] },
);
const wsUrl = await new Promise((resolve, reject) => {
  let text = "";
  browser.stderr.on("data", (chunk) => {
    text += chunk;
    const m = text.match(/DevTools listening on (ws:\/\/\S+)/);
    if (m) resolve(m[1]);
  });
  browser.on("exit", (code) => reject(new Error(`chromium exited (${code}):\n${text}`)));
});
const ws = new WebSocket(wsUrl);
await new Promise((r, j) => ((ws.onopen = r), (ws.onerror = j)));
let nextId = 0;
/** @type {Map<number, {resolve: Function, reject: Function}>} */
const pending = new Map();
/** @type {Map<string, (method: string, params: any) => void>} */
const listeners = new Map();
ws.onmessage = (event) => {
  const msg = JSON.parse(String(event.data));
  if (msg.id !== undefined) {
    const p = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) p?.reject(new Error(msg.error.message));
    else p?.resolve(msg.result);
  } else if (msg.sessionId) listeners.get(msg.sessionId)?.(msg.method, msg.params);
};
/** @param {string} method @param {any} [params] @param {string} [sessionId] @returns {Promise<any>} */
function send(method, params = {}, sessionId) {
  const id = ++nextId;
  ws.send(JSON.stringify({ id, method, params, sessionId }));
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
}

/** @param {string} source */
function steps(source) {
  return source
    .split("\n")
    .filter((l) => l.startsWith("# dom:"))
    .map((l) => l.slice("# dom:".length).replace(/^ /, ""));
}

/** @param {string} project @param {string} name */
function buildProject(project, name) {
  const copy = join(work, "projects", name);
  cpSync(project, copy, { recursive: true, filter: (f) => !["node_modules", "dist"].includes(basename(f)) });
  execFileSync(compiler, ["build", "--release"], { cwd: copy, stdio: ["ignore", "ignore", "pipe"] });
  for (const file of readdirSync(join(copy, "dist/assets"))) cpSync(join(copy, "dist/assets", file), join(work, file));
  return readFileSync(join(copy, "dist/index.html"), "utf8");
}

/** Build a program, or a project, as a page that opens from disk, and give the page's path.
 * @param {string} program @param {string} name @param {string} [project] */
function buildStatic(program, name, project) {
  const folder = join(work, "a folder", name);
  mkdirSync(folder, { recursive: true });
  if (project) cpSync(project, folder, { recursive: true, filter: (f) => !["node_modules", "dist"].includes(basename(f)) });
  writeFileSync(join(folder, "index.html"), `<!doctype html><html><head></head><body><div id="app"></div></body></html>`);
  const args = ["build", ...(project ? [] : [program]), "--static", ...(fromDisk === "release" ? ["--release"] : [])];
  execFileSync(compiler, args, { cwd: folder, stdio: ["ignore", "ignore", "pipe"] });
  return pathToFileURL(join(folder, "dist/index.html")).href;
}

/** Build a program and the module that renders it. @param {string} program @param {string} name */
async function buildServer(program, name) {
  const folder = join(work, "ssr", name);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "index.html"), `<!doctype html><html><head><meta charset="utf-8"></head><body><div id="app"></div></body></html>`);
  execFileSync(compiler, ["build", program, "--ssr"], { cwd: folder, stdio: ["ignore", "ignore", "pipe"] });
  for (const file of readdirSync(join(folder, "dist/assets"))) cpSync(join(folder, "dist/assets", file), join(work, file));
  const module = readdirSync(join(folder, "dist-server"))[0];
  return (await import(pathToFileURL(join(folder, "dist-server", module)).href)).page;
}

/** @param {{name: string, program: string, script: string, project?: string}} test */
async function runTest({ name, program, script, project }) {
  const source = readFileSync(script, "utf8");
  let page = "";
  let file = "";
  try {
    render = null;
    if (fromDisk) file = buildStatic(program, name, project);
    else if (ssr && !project) render = await buildServer(program, name);
    else if (project) page = buildProject(project, name);
    else execFileSync(compiler, ["build", program, "-o", join(work, name + ".js")], { stdio: ["ignore", "ignore", "pipe"] });
  } catch (e) {
    return [`does not compile:\n${/** @type {any} */ (e).stderr}`];
  }
  current = name;
  requests = [];
  const styles = existsSync(join(work, name + ".css")) ? `<link rel="stylesheet" href="/${name}.css">` : "";
  writeFileSync(
    join(work, name + ".html"),
    page || `<!doctype html><html><head><meta charset="utf-8">${styles}</head><body><div id="app"></div><script src="/${name}.js"></script></body></html>`,
  );
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  /** @type {string[]} */
  const errors = [];
  /** @type {string[]} */
  const printed = [];
  let loaded = () => {};
  /** @param {() => Promise<any>} start */
  const load = (start) => {
    const done = new Promise((r) => (loaded = () => r(undefined)));
    return start().then(() => done);
  };
  listeners.set(sessionId, (method, params) => {
    if (method === "Runtime.exceptionThrown") errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
    else if (method === "Runtime.consoleAPICalled") {
      const text = params.args.map((/** @type {any} */ a) => a.value ?? a.description ?? "").join(" ");
      if (params.type === "error" || text.includes("so it was made again")) errors.push(text);
      else printed.push(text);
    } else if (method === "Page.loadEventFired") loaded();
  });
  await send("Runtime.enable", {}, sessionId);
  await send("Page.enable", {}, sessionId);
  // `$listeners`: every addEventListener call, as [type, tag], so tests can count them.
  await send(
    "Page.addScriptToEvaluateOnNewDocument",
    {
      source: `window.ids = () => [...document.querySelectorAll("[data-id]")].map((e) => e.dataset.id).join();
        window.texts = (sel) => [...document.querySelectorAll(sel)].map((e) => e.textContent.trim()).join();
        window.focused = () => document.activeElement?.closest("[data-id]")?.dataset.id ?? null;
        window.$listeners = []; const add = EventTarget.prototype.addEventListener;
        add.call(document, "securitypolicyviolation", (e) => console.error("blocked by the content security policy: " + e.violatedDirective + " " + e.blockedURI + " " + e.sourceFile + ":" + e.lineNumber));
        EventTarget.prototype.addEventListener = function (type, ...rest) {
          window.$listeners.push([type, this.tagName || String(this)]);
          return add.call(this, type, ...rest);
        };
        // What became of the server's elements until the program had attached to them.
        document.addEventListener("readystatechange", () => {
          const app = document.querySelector("#app");
          if (!${ssr} || document.readyState !== "interactive" || !app) return;
          window.$made = [];
          const look = (list) => list.forEach((m) => [...m.addedNodes, ...m.removedNodes].forEach((n) => n.nodeType === 1 && window.$made.push(n.outerHTML)));
          const observer = new MutationObserver(look);
          observer.observe(app, { childList: true, subtree: true });
          add.call(window, "load", () => (look(observer.takeRecords()), observer.disconnect()));
        });`,
    },
    sessionId,
  );
  const start = steps(source).find((s) => s.startsWith("start "));
  const first = start ? start.slice("start ".length) : `/${name}.html`;
  await load(() => send("Page.navigate", { url: file || origin + first }, sessionId));

  /** @param {string} expression */
  const evaluate = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }, sessionId);
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const settle = () => evaluate("new Promise((r) => setTimeout(() => setTimeout(r, 0), 0))");
  /** Let the program attach to what the server wrote, so that a click is not lost: a route's code
   * may arrive after the page has loaded. A page that listens to nothing is not waited for long. */
  const attached = async () => {
    for (let i = 0; ssr && i < 50 && !(await evaluate("window.$listeners.some((l) => /^[A-Z]/.test(l[1]))")); i++) await new Promise((r) => setTimeout(r, 10));
    await settle();
  };
  /** @param {string} sel */
  const el = (sel) => `(document.querySelector(${JSON.stringify(sel)}) ?? (() => { throw new Error("nothing matches " + ${JSON.stringify(sel)}) })())`;

  /** @type {string[]} */
  const failures = [];
  let allowErrors = false;
  if (render) {
    const made = await evaluate("window.$made");
    if (made === undefined || made.length) failures.push(`elements made or removed while attaching: ${JSON.stringify(made)}`);
  }
  await settle();
  for (const [index, step] of steps(source).entries()) {
    const [verb, ...rest] = step.split(" ");
    const arg = rest.join(" ");
    try {
      if (verb === "errors") {
        allowErrors = true;
        continue;
      }
      if (verb === "start") continue;
      if (verb === "goto") {
        await load(() => send("Page.navigate", { url: origin + arg }, sessionId));
        await attached();
        continue;
      }
      if (verb === "reload") {
        await load(() => send("Page.reload", {}, sessionId));
        await attached();
        continue;
      }
      if (verb === "back" || verb === "forward") {
        await evaluate(`new Promise((r) => { addEventListener("popstate", r, { once: true }); history.${verb}(); })`);
        await settle();
        continue;
      }
      if (verb === "wait") {
        const until = Date.now() + 5000;
        while (!(await evaluate(`!!(${arg})`))) {
          if (Date.now() > until) throw new Error("still not true");
          await new Promise((r) => setTimeout(r, 10));
        }
        await settle();
        continue;
      }
      if (verb === "gc") {
        // Blink retains the previous frame's layout fragments through paint.
        // Collect after a new frame, not just after calculating the new layout.
        await evaluate("new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))");
        await send("HeapProfiler.collectGarbage", {}, sessionId);
        continue;
      }
      if (verb === "expect" || verb === "eval") {
        const at = arg.lastIndexOf(" =>");
        const lhs = arg.slice(0, at);
        const want = arg.slice(at + 3).replace(/^ /, "");
        const got = verb === "expect" ? await evaluate(`${el(lhs)}.innerHTML`) : JSON.stringify(await evaluate(lhs));
        if (got !== want) failures.push(`step ${index + 1}: ${step}\n    got: ${got}`);
        continue;
      }
      const sel = rest[0];
      const text = rest.slice(1).join(" ");
      const actions = {
        click: `${el(arg)}.click()`,
        dblclick: `${el(arg)}.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, detail: 2 }))`,
        blur: `${el(arg)}.blur()`,
        input: `(() => { const e = ${el(sel)}; e.value = ${JSON.stringify(text)}; e.dispatchEvent(new InputEvent("input", { bubbles: true })); })()`,
        change: `(() => { const e = ${el(sel)}; e.value = ${JSON.stringify(text)}; e.dispatchEvent(new Event("change", { bubbles: true })); })()`,
        key: `${el(sel)}.dispatchEvent(new KeyboardEvent("keydown", { key: ${JSON.stringify(text)}, bubbles: true }))`,
        submit: `${el(arg)}.requestSubmit()`,
      };
      const action = /** @type {Record<string, string>} */ (actions)[verb];
      if (!action) {
        failures.push(`unknown step \`${step}\``);
        continue;
      }
      await evaluate(action);
      await settle();
    } catch (e) {
      failures.push(`step ${index + 1}: ${step}\n    ${/** @type {Error} */ (e).message}`);
    }
  }
  await settle();
  const expected = source
    .split("\n")
    .filter((l) => l.startsWith("# expect:"))
    .map((l) => l.slice("# expect:".length).trim());
  const out = printed.join("\n").split("\n").filter((l) => l !== "");
  if (JSON.stringify(out) !== JSON.stringify(expected)) failures.push(`printed:\n${out.join("\n")}\n  expected:\n${expected.join("\n")}`);
  if (!allowErrors && errors.length) failures.push(`uncaught errors:\n${errors.join("\n")}`);
  listeners.delete(sessionId);
  await send("Target.closeTarget", { targetId });
  return failures;
}

let failed = 0;
try {
  for (const test of tests) {
    const failures = await runTest(test);
    if (failures.length) {
      failed++;
      console.log(`FAIL ${test.label}\n  ${failures.join("\n  ")}`);
    } else console.log(`ok   ${test.label}`);
  }
} finally {
  browser.kill();
  server.close();
  ws.close();
  await new Promise((r) => browser.on("exit", r));
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  } catch {
    // Chromium's helper processes may still be writing its profile; the OS cleans tmp.
  }
}
console.log(`${tests.length - failed} of ${tests.length} DOM tests passed`);
process.exit(failed ? 1 : 0);
