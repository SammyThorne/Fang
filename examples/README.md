# Examples

| Folder | What it shows |
|---|---|
| [todo](todo/) | The spec's tour app: a form with a binding, a keyed list and a derived count. |
| [todomvc](todomvc/) | A full [TodoMVC](https://todomvc.com): filters, editing, clear completed. Its `test.dom` is run with the DOM tests. |

Build one and open its `index.html`:

```bash
FANG_RELEASE=1 target/debug/fang build examples/todomvc/app.fg -o examples/todomvc/app.js
```
