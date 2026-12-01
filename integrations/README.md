# Backend helpers

Each reads the `dist/manifest.json` that `fang build` writes, and prints the tags of an entry for pages that the backend renders. They share one behaviour, and `testdata/`.

| Package | For | Test |
|---|---|---|
| `fang-flask` | Flask: the Jinja global `fang_assets(entry)` | `python -m unittest` |
| `django-fang` | Django: the template tag `{% fang_assets "entry" %}` | `python -m unittest` |
| `fang-go` | Go: `Dist.Assets(entry)`, and the `SPA(fs.FS)` handler | `go test ./...` |
| `express` (`@fang/express`) | Express: middleware with `res.locals.fangAssets`, and an `spa` handler | `npm test` |

- The tags are the entry's stylesheets, then its script. With `preload`, also the files of its routes.
- The manifest is read again when the file changes, so a rebuild needs no restart. Go reads it once, as `embed.FS` cannot change.
- An unknown entry is an error that names the ones there are.
- Go's `SPA` and Express's `spa` give prerendered pages, and fall back to `app.html` where there is one.
- The SPA handlers answer unknown paths with `index.html`, except under `/assets/`. Files there have a hash in their name, so they are cached for good, and `index.html` is not.
