import assert from "node:assert/strict";
import { once } from "node:events";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import express from "express";
import { assets, fang, spa } from "./index.js";

const dist = fileURLToPath(new URL("../testdata", import.meta.url));

test("tags", () => {
  assert.equal(
    assets({ dist })("main"),
    '<link rel="stylesheet" href="/assets/main-a07e4411.css">\n' +
      '<script type="module" src="/assets/main-3f9a1c02.js"></script>',
  );
});

test("preload, base and escapes", () => {
  const tags = assets({ dist, base: "/static" });
  const html = tags("main", { preload: true });
  assert.ok(html.includes('<link rel="modulepreload" href="/static/assets/main.notes-5d.js">'));
  assert.ok(html.includes('<link rel="preload" as="style" href="/static/assets/main.notes-6e.css">'));
  assert.ok(tags("odd").includes('src="/static/assets/&quot;&lt;&amp;.js"'));
});

test("prerendered pages", async () => {
  const root = mkdtempSync(join(tmpdir(), "spa-"));
  mkdirSync(join(root, "about"));
  for (const [file, text] of [["index.html", "home"], ["app.html", "shell"], ["about/index.html", "about"]]) writeFileSync(join(root, file), text);
  const app = express();
  app.use(spa({ dist: root }));
  const server = app.listen(0, "127.0.0.1");
  await once(server, "listening");
  try {
    for (const [path, body] of [["/", "home"], ["/about", "about"], ["/about/", "about"], ["/notes/7", "shell"], ["/..%2fx", "shell"]]) {
      const reply = await fetch(`http://127.0.0.1:${server.address().port}${path}`);
      assert.deepEqual([reply.status, await reply.text(), reply.headers.get("cache-control")], [200, body, "no-cache"], path);
    }
  } finally {
    server.close();
    rmSync(root, { recursive: true });
  }
});

test("an unknown entry", () => {
  assert.throws(() => assets({ dist })("x"), /no entry "x".*main, odd/);
  assert.throws(() => assets({ dist })("constructor"), /no entry/);
});

test("a new build", () => {
  const work = mkdtempSync(join(tmpdir(), "express-"));
  try {
    const path = join(work, "manifest.json");
    copyFileSync(join(dist, "manifest.json"), path);
    const tags = assets({ dist: work });
    tags("main");
    writeFileSync(path, '{"main": {"js": "assets/new.js", "css": [], "preload": []}}');
    utimesSync(path, 1, 1);
    assert.ok(tags("main").includes("new.js"));
  } finally {
    rmSync(work, { recursive: true });
  }
});

test("serving", async () => {
  const app = express();
  app.use(fang({ dist }));
  app.get("/page", (req, res) => res.send(res.locals.fangAssets("main")));
  app.use(spa({ dist }));
  const server = app.listen(0, "127.0.0.1");
  await once(server, "listening");
  const at = `http://127.0.0.1:${server.address().port}`;
  try {
    for (const [method, path, status, body, cache] of [
      ["GET", "/page", 200, "main-3f9a1c02.js", null],
      ["GET", "/", 200, "shell", "no-cache"],
      ["GET", "/index.html", 200, "shell", "no-cache"],
      ["GET", "/notes/7", 200, "shell", "no-cache"],
      ["GET", "/assets", 200, "shell", "no-cache"],
      ["GET", "/assets/main-3f9a1c02.js", 200, "main();", "public, max-age=31536000, immutable"],
      ["GET", "/assets/main-old.js", 404, "", null],
      ["GET", "/..%2f..%2fetc/passwd", null, null, null],
      ["POST", "/notes", 404, "", null],
    ]) {
      const reply = await fetch(at + path, { method });
      const text = await reply.text();
      if (status === null) {
        assert.ok(!text.includes("root:"), path);
        continue;
      }
      assert.equal(reply.status, status, path);
      assert.ok(text.includes(body), `${path}: ${text}`);
      if (status === 200) assert.equal(reply.headers.get("cache-control"), cache, path);
    }
  } finally {
    server.close();
  }
});
