// Dev server tests (P5.4, P7.2, P7.3): `dev` serves a project, whose files are then changed, to a
// page in Chromium. Playwright is the compiler's own, from its cache.
//
//   node tests/dev/run.mjs COMPILER FOLDER      (CHROMIUM names the browser; default `chromium`)
import { spawn, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import assert from "node:assert/strict";

const [compiler, folder] = process.argv.slice(2).map((p) => resolve(p));
const here = dirname(fileURLToPath(import.meta.url));
const env = process.env;
const cache = env.FANG_CACHE || (env.XDG_CACHE_HOME ? join(env.XDG_CACHE_HOME, "fang") : join(env.HOME ?? "", ".cache/fang"));
const { chromium } = createRequire(join(cache, "playwright-core@1.65.1/x.js"))("playwright-core");
const name = env.CHROMIUM || "chromium";
const executablePath = name.includes("/") ? name : execFileSync("which", [name], { encoding: "utf8" }).trim();

// ---- a backend: one cookie, and a WebSocket that says hello
/** @type {string[]} */
const seen = [];
const backend = createServer((req, res) => {
  seen.push(`${req.url} ${req.headers.cookie ?? "-"} ${req.headers.host}`);
  res.setHeader("set-cookie", "session=abc; Path=/; HttpOnly; SameSite=Lax");
  res.end("ok");
});
backend.on("upgrade", (req, socket) => {
  const key = createHash("sha1").update(req.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${key}\r\n\r\n`);
  const text = `hello ${req.url} ${req.headers.cookie ?? "-"}`;
  socket.write(Buffer.concat([Buffer.from([0x81, text.length]), Buffer.from(text)]));
  socket.on("error", () => {});
});
const listen = (/** @type {import("node:http").Server} */ s) =>
  new Promise((r) => s.listen(0, "127.0.0.1", () => r(/** @type {any} */ (s.address()).port)));
const backendPort = await listen(backend);
const spare = createServer();
const port = await listen(spare);
await new Promise((r) => spare.close(r));

// ---- the project
rmSync(folder, { recursive: true, force: true });
cpSync(join(here, "app"), folder, { recursive: true });
writeFileSync(
  join(folder, "fang.toml"),
  `[package]\nname = "app"\n\n[dev]\nport = ${port}\nproxy = { "/api" = "http://127.0.0.1:${backendPort}", "/ws" = "ws://127.0.0.1:${backendPort}" }\n`,
);
const path = (/** @type {string} */ file) => join(folder, "src", file);
/** The watcher takes writes within milliseconds of each other for one, which no editor makes.
 * @param {string} file @param {string} from @param {string} to */
let edited = 0;
const edit = async (file, from, to) => {
  const text = readFileSync(path(file), "utf8");
  assert.ok(text.includes(from), `${file} has no ${from}`);
  await new Promise((r) => setTimeout(r, 150));
  edited = Date.now();
  writeFileSync(path(file), text.replace(from, to));
};

let log = "";
const start = Date.now();
const server = spawn(compiler, ["dev"], { cwd: folder });
for (const out of [server.stdout, server.stderr]) out.on("data", (d) => (log += d));
/** @param {() => any} what @param {string} label */
const until = async (what, label) => {
  for (let i = 0; i < 400; i++) {
    if (await what()) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`waited for ${label}\n${log}`);
};

const browser = await chromium.launch({ executablePath });
let failed = null;
try {
  await until(() => log.includes("watch"), "the server");
  assert.ok(log.includes(`  ready  http://localhost:${port}\n  watch  src/**/*.fg\n`), log);
  const page = await browser.newPage();
  /** @type {string[]} */
  const errors = [];
  page.on("pageerror", (/** @type {Error} */ e) => errors.push(e.stack ?? e.message));
  page.on("console", (/** @type {any} */ m) => (log += `${m.type()}: ${m.text()}\n`));
  await page.goto(`http://localhost:${port}/`);
  const shows = (/** @type {string} */ selector, /** @type {string} */ text) =>
    page.waitForFunction(([s, t]) => document.querySelector(s)?.textContent === t, [selector, text], { timeout: 10000, polling: 5 }).catch(async (/** @type {Error} */ e) => {
      throw new Error(`${selector} is not ${text}: ${await page.content()}\n${errors.join("\n")}\n${log}`, { cause: e });
    });
  /** The page was not loaded again since. */
  const mark = () => page.evaluate("window.marked = true");
  const same = async () => assert.ok(await page.evaluate("window.marked === true"), "the page was loaded again");
  /** @type {Record<string, () => Promise<void>>} */
  const cases = {
    async "shows the program"() {
      await shows("#add", "Hits: 0");
      console.error(`cold start to page: ${Date.now() - start} ms`);
      await mark();
    },

    async "a change to render and to a method keeps the fields"() {
      await page.click("#add");
      await page.click("#add");
      await shows("#add", "Hits: 2");
      await edit("main.fg", "{self.label}: {self.count}", "{self.label} = {self.count}");
      await shows("#add", "Hits = 2");
      console.error(`edit to page: ${Date.now() - edited} ms`);
      await edit("main.fg", "self.count += 1", "self.count += 10");
      await until(async () => {
        await page.click("#add");
        return Number((await page.textContent("#add")).split(" ").pop()) >= 12;
      }, "the method");
      await same();
    },

    async "a changed module"() {
      await page.fill("#name", "Ada");
      await shows("#greeting", "Hello, Ada");
      await edit("parts/greeting.fg", "Hello", "Welcome");
      await shows("#greeting", "Welcome, Ada");
      assert.equal(await page.inputValue("#name"), "Ada");
      await same();
    },

    async "changed fields remount only that component"() {
      const count = await page.textContent("#add");
      await edit("parts/greeting.fg", "    priv name: str = \"\"", "    priv name: str = \"you\"\n    priv mark: str = \"!\"");
      await shows("#greeting", "Welcome, you");
      assert.equal(await page.textContent("#add"), count);
      await same();
      await edit("parts/greeting.fg", "{self.name}</p>", "{self.name}{self.mark}</p>");
      await shows("#greeting", "Welcome, you!");
      assert.equal(await page.textContent("#add"), count);
      await same();
    },

    async "a changed default is for new components"() {
      await page.fill("#name", "Bo");
      await shows("#greeting", "Welcome, Bo!");
    },

    async "a css literal swaps the styles only"() {
      await page.evaluate("window.runs = 0; window.node = document.querySelector('#add')");
      await page.evaluate("window.loads = performance.getEntriesByType('resource').filter(e => e.name.includes('main.fg?')).length");
      await edit("main.fg", "color: rgb(1, 2, 3)", "color: rgb(4, 5, 6)");
      await page.waitForFunction("getComputedStyle(document.querySelector('#add')).color === 'rgb(4, 5, 6)'");
      assert.ok(await page.evaluate("window.node === document.querySelector('#add')"));
      assert.ok(
        await page.evaluate("window.loads === performance.getEntriesByType('resource').filter(e => e.name.includes('main.fg?')).length"),
        "the program ran again",
      );
      // Its rules apply to new markup too: the class is the same.
      await edit("main.fg", "id=\"extra\" hidden", "id=\"extra\"");
      await page.waitForFunction("!document.querySelector('#extra').hidden");
      await same();
    },

    async "a style sheet"() {
      await edit("page.css", "rgb(7, 8, 9)", "rgb(10, 11, 12)");
      await page.waitForFunction("getComputedStyle(document.body).backgroundColor === 'rgb(10, 11, 12)'");
      await same();
    },

    async "an error is shown over the page until it is fixed"() {
      const count = await page.textContent("#add");
      await edit("main.fg", "self.count += 10", "self.count += \"x\"");
      await page.waitForSelector("vite-error-overlay");
      const shown = await page.evaluate("document.querySelector('vite-error-overlay').shadowRoot.textContent");
      assert.match(shown, /\[E\d+\]/);
      assert.match(shown, /main\.fg:\d+:\d+/);
      await edit("main.fg", "self.count += \"x\"", "self.count += 10");
      await page.waitForSelector("vite-error-overlay", { state: "detached" });
      await until(async () => {
        await page.click("#add");
        return (await page.textContent("#add")) !== count;
      }, "the program");
      await same();
    },

    async "a module that was missing"() {
      await edit("main.fg", "from parts.greeting import Greeting", "from parts.greeting import Greeting\nfrom parts.late import late");
      await page.waitForSelector("vite-error-overlay");
      writeFileSync(path("parts/late.fg"), "pub def late() -> str:\n    return \"late\"\n");
      await page.waitForSelector("vite-error-overlay", { state: "detached" });
      await edit("main.fg", "{self.label} =", "{late()} {self.label} =");
      await page.waitForFunction("document.querySelector('#add').textContent.startsWith('late Hits')");
    },

    async "a changed main runs again"() {
      await mark();
      await edit("main.fg", "App(\"Hits\")", "App(\"Clicks\")");
      await shows("#add", "late Clicks = 0");
      await same();
    },

    async "a changed type that is not a component starts again"() {
      await page.click("#add");
      await shows("#add", "late Clicks = 10");
      await edit("main.fg", "    text: str", "    text: str\n    done: bool = False");
      await shows("#add", "late Clicks = 0");
      await same();
    },

    async "a changed page keeps the address"() {
      await page.click("a.about");
      await shows("#page", "About 0");
      await page.click("#page");
      await shows("#page", "About 1");
      await edit("main.fg", "About {self.n}", "All about {self.n}");
      await shows("#page", "All about 1");
      assert.equal(new URL(page.url()).pathname, "/about");
      await same();
      await page.reload();
      await shows("#page", "All about 0");
    },

    async "the proxy"() {
      const get = (/** @type {string} */ p) => page.evaluate((/** @type {string} */ p) => fetch(p).then((r) => r.text()), p);
      assert.equal(await get("/api/one"), "ok");
      assert.equal(await get("/api/two?x=1"), "ok");
      assert.deepEqual(seen, [`/api/one - localhost:${port}`, `/api/two?x=1 session=abc localhost:${port}`]);
      const message = await page.evaluate(
        (/** @type {string} */ url) => new Promise((done, failed) => {
          const ws = new WebSocket(url);
          ws.onmessage = (e) => done(e.data);
          ws.onerror = () => failed(new Error("no WebSocket"));
        }),
        `ws://localhost:${port}/ws/room`,
      );
      assert.equal(message, "hello /ws/room session=abc");
    },

    async "nothing went wrong in the page"() {
      assert.deepEqual(errors, []);
    },

    async "the plugin in a Vite build, with a source map"() {
      const vite = await import(pathToFileURL(createRequire(join(cache, "vite@6.4.3/x.js")).resolve("vite")).href);
      const { default: plugin } = await import("../../vite-plugin-fang/index.js");
      writeFileSync(path("entry.js"), 'import "./main.fg";\n');
      const out = join(folder, "built");
      const build = (/** @type {boolean} */ sourcemap) => vite.build({
        root: folder,
        configFile: false,
        logLevel: "silent",
        plugins: [plugin({ compiler })],
        build: { outDir: out, sourcemap, rollupOptions: { input: path("entry.js"), output: { entryFileNames: "[name].js", assetFileNames: "[name][extname]" } } },
      });
      await build(false);
      writeFileSync(join(out, "index.html"), '<div id="app"></div><script type="module" src="/entry.js"></script>');
      assert.match(readFileSync(join(out, "entry.css"), "utf8"), /#040506/);
      const files = createServer((req, res) => {
        res.setHeader("content-type", req.url === "/entry.js" ? "text/javascript" : "text/html");
        res.end(readFileSync(join(out, req.url === "/entry.js" ? "entry.js" : "index.html")));
      });
      await page.goto(`http://127.0.0.1:${await listen(files)}/`);
      await shows("#add", "late Clicks = 0");
      await page.close();
      files.close();
      await build(true);
      const map = JSON.parse(readFileSync(join(out, "entry.js.map"), "utf8"));
      assert.ok(map.sources.some((/** @type {string} */ s) => s.endsWith("src/main.fg")), map.sources.join());
      await assert.rejects(
        async () => {
          await edit("main.fg", "self.count += 10", "self.count += \"x\"");
          await build(false);
        },
        /\[E\d+\]/,
      );
    },
  };
  for (const [name, run] of Object.entries(cases)) {
    await run();
    console.log(`ok ${name}`);
  }
} catch (e) {
  failed = e;
  console.error(e);
} finally {
  await browser.close();
  server.kill();
  process.exit(failed ? 1 : 0);
}
