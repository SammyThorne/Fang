// The dev server (P7.2, P5.4, decision F40): `dev` writes this file and the plugin next to Vite in
// the compiler's cache and runs it with its settings, as JSON.
import { createServer } from "vite";
import { relative } from "node:path";

const { root, entry, port, proxy, cache, compiler, plugin: pluginFile } = JSON.parse(process.argv[2]);
const { default: plugin } = await import(pluginFile);

const server = await createServer({
  root,
  configFile: false,
  envFile: false,
  cacheDir: cache,
  logLevel: "warn",
  clearScreen: false,
  plugins: [plugin({ compiler, entry })],
  server: {
    port,
    // The address is in bookmarks and in backends' settings: another one would be a surprise.
    strictPort: true,
    // Cookies and CSRF checks see the address that the browser does, so the host is not changed.
    proxy: Object.fromEntries(
      Object.entries(proxy).map(([path, target]) => [path, { target, ws: target.startsWith("ws"), changeOrigin: false }]),
    ),
  },
  // Pages' own scripts name no packages; those that the program names are found as it loads.
  optimizeDeps: { entries: [] },
});
try {
  await server.listen();
} catch (e) {
  console.error(`error: ${/** @type {Error} */ (e).message}`);
  process.exit(1);
}
const folder = relative(root, entry).split(/[\\/]/).slice(0, -1);
console.log(`  ready  ${server.resolvedUrls?.local[0]?.replace(/\/$/, "") ?? `http://localhost:${port}`}`);
console.log(`  watch  ${[...folder, "**", "*" + entry.slice(entry.lastIndexOf("."))].join("/")}`);
