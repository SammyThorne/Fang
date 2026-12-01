// Writes pages when a program is built: node prerender.mjs MODULE OUTPUT API PATH...
import { writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const [module, output, api, ...paths] = process.argv.slice(2);
const pages = [];
try {
  const { page } = await import(pathToFileURL(module).href);
  for (const path of paths) pages.push({ path, ...(await page(path, api)) });
  writeFileSync(output, JSON.stringify(pages));
} catch (e) {
  process.stderr.write(`${e && e.message ? e.message : e}\n`);
  process.exitCode = 1;
}
