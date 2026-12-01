import { readFileSync, statSync } from "node:fs";
import { join, posix, resolve } from "node:path";
import express from "express";

const escapes = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const escape = (/** @type {string} */ text) => text.replace(/[&<>"']/g, (c) => escapes[c]);

/**
 * A function that gives the tags of an entry, as HTML.
 * @param {{ dist?: string, base?: string }} [options] the build folder, and the URL it is served at
 * @returns {(entry: string, options?: { preload?: boolean }) => string}
 */
export function assets({ dist = "dist", base = "/" } = {}) {
  const path = join(dist, "manifest.json");
  const prefix = base.replace(/\/+$/, "") + "/";
  let stamp = -1;
  let manifest = {};
  return (entry, { preload = false } = {}) => {
    const now = statSync(path).mtimeMs;
    if (now !== stamp) {
      manifest = JSON.parse(readFileSync(path, "utf8"));
      stamp = now;
    }
    if (!Object.hasOwn(manifest, entry)) {
      throw new Error(`no entry "${entry}" in the manifest; it has ${Object.keys(manifest).sort().join(", ")}`);
    }
    const built = manifest[entry];
    const url = (file) => escape(prefix + file);
    const tags = built.css.map((css) => `<link rel="stylesheet" href="${url(css)}">`);
    for (const file of preload ? built.preload : []) {
      const kind = file.endsWith(".css") ? 'rel="preload" as="style"' : 'rel="modulepreload"';
      tags.push(`<link ${kind} href="${url(file)}">`);
    }
    tags.push(`<script type="module" src="${url(built.js)}"></script>`);
    return tags.join("\n");
  };
}

/** Middleware that gives templates `fangAssets(entry)`. @param {Parameters<typeof assets>[0]} [options] */
export function fang(options) {
  const fangAssets = assets(options);
  return (req, res, next) => {
    res.locals.fangAssets = fangAssets;
    next();
  };
}

/**
 * Serves a build's files, and index.html for other paths, so that the app's router can handle
 * them. Use it after the API's routes. A file missing from /assets/ is left to what comes next.
 * @param {{ dist?: string }} [options]
 */
export function spa({ dist = "dist" } = {}) {
  const root = resolve(dist);
  const router = express.Router();
  router.use("/assets", express.static(join(root, "assets"), { immutable: true, maxAge: "1y", index: false, redirect: false }));
  router.use(express.static(root, { index: false, redirect: false, setHeaders: noCache }));
  router.use((req, res, next) => {
    if ((req.method !== "GET" && req.method !== "HEAD") || req.path.startsWith("/assets/")) return next();
    noCache(res);
    // A prerendered page, or the page for the other addresses, which is `index.html` unless `/` is prerendered.
    const files = [posix.join(req.path, "index.html"), "app.html", "index.html"];
    const send = (error = null) => {
      if (res.headersSent) return error && next(error);
      const file = files.shift();
      if (file === undefined) next(error);
      else res.sendFile(file, { root, cacheControl: false }, send);
    };
    send();
  });
  return router;
}

function noCache(res) {
  res.setHeader("Cache-Control", "no-cache");
}
