// @ts-check
// Compiles Fang programs in Vite (P7.2, P7.3, decision F40), with `fang compile --json`.
//
//   import fang from "vite-plugin-fang";
//   export default { plugins: [fang()] };
//
// Then `import "./src/main.fg"` in a module, or `fang({ entry: "src/main.fg" })`, which adds the
// program to the page.
import { execFile } from "node:child_process";
import { existsSync, statSync } from "node:fs";
import { dirname, isAbsolute, relative, resolve } from "node:path";

const RUNTIME = "virtual:fang-runtime";
const ENTRY = "/@fang-entry.js";
const SOURCE = /\.(fg|vi)$/;
const STYLE = /\.(fg|vi)\.css$/;

/** @typedef {{ severity: string, code: string, message: string, help: string | null, file: string, line: number, column: number, rendered: string }} Diagnostic */
/** @typedef {{ js?: string, css?: string, map?: any, modules?: string[], dependencies: string[], diagnostics: Diagnostic[] }} Compiled */

/** What changes when a file is written. @param {string} file */
const stampOf = (file) => {
  const stat = statSync(file, { throwIfNoEntry: false });
  return stat ? `${stat.mtimeMs} ${stat.size}` : "";
};

/** Paths are compared with `/`, as Vite's are. @param {string} path */
const slashes = (path) => path.replace(/\\/g, "/");

/** The code without the positions in it, which any edit above them changes. @param {string} js */
const withoutPositions = (js) => js.replace(/(\.(?:fg|vi|lang)):\d+:\d+/g, "$1");

/** @param {{ compiler?: string, entry?: string }} [options] */
export default function fang(options = {}) {
  const compiler = options.compiler ?? process.env.FANG ?? "fang";
  let root = process.cwd();
  let serve = false;
  let sourcemap = true;
  let entry = "";
  /** The newest result for each program. @type {Map<string, Compiled>} */
  const programs = new Map();
  /** Programs that the page has been given. @type {Set<string>} */
  const loaded = new Set();

  /** @param {string[]} args @returns {Promise<string>} */
  const run = (args) =>
    new Promise((done, failed) => {
      execFile(compiler, args, { cwd: root, maxBuffer: 1 << 28 }, (error, stdout, stderr) => {
        if (!error) return done(stdout);
        const missing = /** @type {any} */ (error).code === "ENOENT";
        failed(new Error(missing ? `cannot start the compiler \`${compiler}\`` : stderr.trim() || error.message));
      });
    });

  /** @param {string} file @returns {Promise<Compiled>} */
  const compile = async (file) => {
    const path = relative(root, file);
    /** @type {Compiled} */
    const out = JSON.parse(await run(["compile", "--json", serve ? "--hot" : sourcemap ? "--debug" : "--release", path.startsWith("..") ? file : path]));
    out.dependencies = out.dependencies.map(slashes);
    if (out.map) out.map.sources = out.map.sources.map((/** @type {string} */ s) => (s.startsWith("<") || isAbsolute(s) ? s : resolve(root, s)));
    programs.set(file, out);
    return out;
  };

  /** What Vite's overlay shows. @param {Compiled} out */
  const error = (out) => {
    const first = out.diagnostics.find((d) => d.severity === "error");
    if (!first) return null;
    const errors = out.diagnostics.filter((d) => d.severity === "error");
    return {
      message: `${first.message} [${first.code}]`,
      id: slashes(first.file),
      loc: { file: slashes(first.file), line: first.line, column: first.column },
      frame: errors.map((d) => d.rendered).join("\n\n"),
      stack: "",
      plugin: "vite-plugin-fang",
    };
  };

  /** @param {Compiled} out @param {(text: string) => void} warn */
  const warnings = (out, warn) => {
    for (const d of out.diagnostics) if (d.severity !== "error") warn(d.rendered);
  };

  return {
    name: "vite-plugin-fang",
    enforce: /** @type {const} */ ("pre"),

    /** @param {any} config */
    configResolved(config) {
      root = config.root;
      serve = config.command === "serve";
      sourcemap = !!config.build.sourcemap;
      entry = options.entry ? slashes(resolve(root, options.entry)) : "";
    },

    /** @param {string} id @param {string | undefined} importer */
    resolveId(id, importer) {
      if (id === RUNTIME) return "\0" + RUNTIME;
      if (id === ENTRY) return ENTRY;
      const path = id.split("?")[0];
      // A file that is not there is a style sheet that a program's module imports.
      if (STYLE.test(path) && !existsSync(path)) {
        const full = path.startsWith("/@fs/") ? path.slice(4) : path;
        const inRoot = slashes(root) + full;
        return programs.has(full.slice(0, -4)) ? full : programs.has(inRoot.slice(0, -4)) ? inRoot : null;
      }
      return null;
    },

    /** @this {any} @param {string} id */
    async load(id) {
      if (id === "\0" + RUNTIME) return (await run(["compile", "--runtime"])) + "if (import.meta.hot) import.meta.hot.accept();\n";
      if (id === ENTRY) return `import ${JSON.stringify(entry)};\n`;
      const path = id.split("?")[0];
      if (STYLE.test(path)) {
        const out = programs.get(path.slice(0, -4));
        return out ? (out.css ?? "") : null;
      }
      if (!SOURCE.test(path)) return null;
      // An update has compiled it already.
      const kept = serve ? programs.get(path) : undefined;
      const out = kept && kept.js !== undefined && loaded.has(path) ? kept : await compile(path);
      if (!serve) for (const file of out.dependencies) this.addWatchFile(file);
      const wrong = error(out);
      if (wrong) this.error(wrong);
      warnings(out, (text) => this.warn(text));
      loaded.add(path);
      const style = out.css || serve ? `import ${JSON.stringify(path + ".css")};\n` : "";
      const hot = serve ? "\nimport.meta.hot.accept();\n" : "";
      // The style sheet's import goes on the code's first line, so that the map's lines stay.
      return { code: style.replace("\n", " ") + out.js + hot, map: out.map && (serve || sourcemap) ? out.map : null };
    },

    transformIndexHtml() {
      if (!entry) return [];
      const src = ENTRY;
      return [{ tag: "script", attrs: { type: "module", src }, injectTo: /** @type {const} */ ("body") }];
    },

    /** @param {any} server */
    configureServer(server) {
      const watch = () => {
        for (const out of programs.values()) server.watcher.add(out.dependencies.filter((f) => !f.startsWith(slashes(root) + "/")));
      };
      server.httpServer?.on("listening", () => {
        // Compiled before the page asks for it.
        if (entry && !programs.has(entry)) compile(entry).then(watch, () => {});
      });
      // A module that was missing.
      server.watcher.on("add", async (/** @type {string} */ file) => {
        if (![...programs.values()].some((p) => p.js === undefined)) return;
        for (const module of await update(slashes(file), server, true)) await server.reloadModule(module);
      });
    },

    /** @param {any} context */
    async handleHotUpdate({ file, modules, server }) {
      if (SOURCE.test(file) || [...programs.values()].some((p) => p.dependencies.includes(file))) {
        return update(file, server, false);
      }
      return modules;
    },
  };

  /** Compile the programs that a file is part of; the modules that changed.
   * @param {string} file @param {any} server @param {boolean} failed only programs with errors */
  async function update(file, server, failed) {
    const changed = [];
    // Saving empties a file and then writes it, and the watcher says nothing of a change within
    // 50 ms of another. Wait for the text, and look again later: it may have been half of it.
    for (let i = 0; i < 10 && stampOf(file).endsWith(" 0"); i++) await new Promise((r) => setTimeout(r, 10));
    const stamp = stampOf(file);
    setTimeout(() => {
      if (stampOf(file) !== stamp) server.watcher.emit("change", file);
    }, 100).unref();
    for (const [program, old] of [...programs]) {
      if (failed ? old.js !== undefined : !old.dependencies.includes(file)) continue;
      let out;
      try {
        out = await compile(program);
      } catch (e) {
        server.ws.send({ type: "error", err: { message: /** @type {Error} */ (e).message, stack: "" } });
        continue;
      }
      server.watcher.add(out.dependencies.filter((f) => !f.startsWith(slashes(root) + "/")));
      const wrong = error(out);
      if (wrong) {
        // What the page runs is kept, to compare the next code with.
        programs.set(program, Object.assign(out, { kept: /** @type {any} */ (old).kept ?? old }));
        server.config.logger.error(wrong.frame);
        server.ws.send({ type: "error", err: wrong });
        continue;
      }
      warnings(out, (text) => server.config.logger.warn(text));
      if (!loaded.has(program)) {
        const module = server.moduleGraph.getModuleById(program);
        if (module) server.moduleGraph.invalidateModule(module);
        server.ws.send({ type: "full-reload" });
        continue;
      }
      const before = /** @type {any} */ (old).kept ?? old;
      const found = [];
      if (withoutPositions(before.js ?? "") !== withoutPositions(out.js ?? "")) found.push(program);
      if (before.css !== out.css) found.push(program + ".css");
      for (const id of found) {
        const module = server.moduleGraph.getModuleById(id);
        if (module) changed.push(module);
      }
      // An update clears the overlay.
      if (!found.length && old.js === undefined) server.ws.send({ type: "update", updates: [] });
    }
    return changed;
  }
}
