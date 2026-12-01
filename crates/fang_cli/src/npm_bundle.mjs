// Bundles one entry with Vite (P6.3, decision F36). The compiler writes this file and the entry's
// files to one folder under `node_modules/`, so that packages are found, and runs it there:
//
//   node bundle.mjs ROOT FOLDER RELEASE SCRIPT NAME MODULE...
//
// FOLDER is where modules named by path (./x.js) are. If SCRIPT is `true`, the program is one script
// that is not a module, with what it would load later in it (F47). The bundled files are printed as JSON.
import { build } from "vite";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const [root, folder, release, script, name, ...modules] = process.argv.slice(2);
const stage = dirname(fileURLToPath(import.meta.url));
const result = await build({
  root,
  configFile: false,
  envFile: false,
  publicDir: false,
  logLevel: "error",
  base: "./",
  // A file of the program: its own import of a path means one in the program's folder.
  plugins: [
    {
      name: "program-modules",
      enforce: "pre",
      resolveId: (id, importer) =>
        importer && id.startsWith(".") && dirname(importer.split("?")[0]) === stage && modules.includes(id) ? resolve(folder, id) : null,
    },
  ],
  build: {
    write: false,
    target: "es2022",
    minify: release === "true" ? "esbuild" : false,
    modulePreload: false,
    cssCodeSplit: false,
    assetsInlineLimit: 0,
    rollupOptions: {
      input: { [name]: join(stage, name + ".js") },
      output: {
        ...(script === "true" ? { format: "iife", inlineDynamicImports: true } : {}),
        entryFileNames: "assets/[name]-[hash].js",
        chunkFileNames: "assets/[name]-[hash].js",
        assetFileNames: "assets/[name]-[hash][extname]",
        hashCharacters: "hex",
      },
      // An `@extern` struct may name a type that is not a value.
      onwarn: (warning, show) => warning.code === "MISSING_EXPORT" || show(warning),
    },
  },
}).catch((e) => {
  console.error(e.message);
  process.exit(1);
});

const output = /** @type {any} */ (Array.isArray(result) ? result[0] : result).output;
const files = output.map((/** @type {any} */ o) => ({
  path: o.fileName,
  entry: !!o.isEntry,
  // The one style sheet of the packages, which no code refers to.
  style: o.type === "asset" && o.names.includes("style.css"),
  base64: Buffer.from(o.type === "chunk" ? o.code : o.source).toString("base64"),
}));
process.stdout.write(JSON.stringify(files));
