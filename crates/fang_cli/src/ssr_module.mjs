// What the module that renders pages exports, after the program's code and these constants:
// SHELL (index.html), STYLES, SCRIPT, and `rendered`, which gives the parts of a page.

/** The markup for an address, what goes in the page's head with it, and the response's status.
 * Requests of the program go to `api`. */
export async function render(url, api = "") {
  const { html, data, status, script, errors } = await rendered(url, api);
  return { html, head: STYLES + (script ? data + "\n" + SCRIPT : ""), status, errors };
}

/** The whole page for an address: `index.html` with the markup in it. */
export async function page(url, api = "") {
  if (SHELL === null) throw new Error("there was no index.html when this was built");
  const { html, data, status, script, selector, errors } = await rendered(url, api);
  const head = SHELL.search(/<\/head>/i);
  const tags = STYLES + (script ? data + "\n" + SCRIPT : "");
  const shell = SHELL.slice(0, head) + tags + SHELL.slice(head);
  const id = /^#([\w-]+)$/.exec(selector);
  const open = id && new RegExp(`<([a-z][a-z0-9-]*)(\\s[^>]*)?\\sid\\s*=\\s*["']?${id[1]}["']?(\\s[^>]*)?>`, "i").exec(shell);
  if (!open) throw new Error(`index.html has no element that is ${selector}; a server needs an id`);
  const start = open.index + open[0].length;
  const end = shell.indexOf(`</${open[1]}>`, start);
  if (end < 0) throw new Error(`the element ${selector} of index.html does not end`);
  return { html: shell.slice(0, start) + html + shell.slice(end), status, errors };
}
