# Examples

| Folder | What it shows |
|---|---|
| [todo](todo/) | The spec's tour app: a form with a binding, a keyed list and a derived count. |
| [todomvc](todomvc/) | A full [TodoMVC](https://todomvc.com): filters, editing, clear completed. Its `test.dom` is run with the DOM tests. |
| [notes](notes/) | Pages, an HTTP API (mocked), a session store, a checked form and scoped styles. Its `test.dom` is run too. |
| `fullstack-{viper,flask,django,go,node}` | The notes app on a real backend: an API with an OpenAPI document, the client generated from it, and CSRF protection. The frontend is the same in all five, in [fullstack-web](fullstack-web/), which the others link to. |

Build one and open its `index.html`:

```bash
FANG_RELEASE=1 target/debug/fang build examples/todomvc/app.fg -o examples/todomvc/app.js
```

`notes` has several addresses and loads its pages' code as they are visited, so serve its folder over HTTP, with a server that answers every unknown path with `index.html`.

## The full-stack examples

In an example's folder:

| Backend | Install | Run |
|---|---|---|
| Viper | | `fang build views.fg --emit-viper`, then `viper run server.vi` |
| Flask | `pip install -r requirements.txt` | `python server.py` |
| Django | `pip install -r requirements.txt` | `python manage.py runserver 8080` |
| Go | | `go run .` |
| Node.js | `npm ci` | `npm start` |

First build the frontend with `fang build main.fg --release --dist dist`, then open <http://localhost:8080>. For Node.js, add `--ssr`: its server renders the pages. `/about` is prerendered, and the Viper server makes `/print` itself. `api.fg` is generated: after changing the API, run the command at its top. `fang dev main.fg` needs a `fang.toml` with `[dev]` and `proxy = { "/api" = "http://localhost:8080" }`.

`node examples/fullstack-web/test.mjs target/debug/fang NAME` builds and runs one, and uses it in Chromium. Each has a CI job. The folders link to the shared files with symbolic links; to copy an example elsewhere, use `cp -rL`.
