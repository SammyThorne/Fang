# Examples

| Folder | What it shows |
|---|---|
| [todo](todo/) | The spec's tour app: a form with a binding, a keyed list and a derived count. |
| [todomvc](todomvc/) | A full [TodoMVC](https://todomvc.com): filters, editing, clear completed. Its `test.dom` is run with the DOM tests. |
| [notes](notes/) | Pages, an HTTP API (mocked), a session store, a checked form and scoped styles. Its `test.dom` is run too. |

Build one and open its `index.html`:

```bash
FANG_RELEASE=1 target/debug/fang build examples/todomvc/app.fg -o examples/todomvc/app.js
```

`notes` has several addresses and loads its pages' code as they are visited, so serve its folder over HTTP, with a server that answers every unknown path with `index.html`.
