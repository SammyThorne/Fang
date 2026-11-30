# Viper standard library in the browser (P0.4)

Which of Viper's standard library modules browser code can import. It's the list that `F0305` (server-only import, Phase 5) will enforce, and it says which externs the runtime must provide.

Today Fang loads Viper's own `.lang` sources for these modules (through `lang_sema::stdlib`), and `runtime/src/rt.js` implements their `@extern` functions as they are ported. Calling an extern that isn't ported panics with "`lrt_…` is not available in the browser yet".

| Module | Status | Reason |
|---|---|---|
| `json` | browser, ported (F19) | Viper's codec; JSONTestSuite matches Viper's results |
| `re` | browser, ported (F20) | Translated to JS `RegExp`. Not linear-time in the browser: don't compile patterns from users |
| `time` | browser, ported (P1.9) | `sleep` suspends the task; `monotonic` uses `performance.now()` |
| `datetime` | browser, ported (F20) | Time zones from `Intl` instead of TZif files |
| `uuid` | browser, ported (F20) | v4 and v7 with `crypto.getRandomValues` |
| `log` | browser, ported (F20) | Viper's line format, to standard error or the console |
| `http` | client part only (Phase 4) | `get`, `fetch` and `decode_json` map to `fetch`. The server (`Server`, routes, `serve`) is server-only |
| `crypto` | server-only until reviewed | Hashing could map to `crypto.subtle`, but it's asynchronous and some algorithms differ; review before allowing |
| `template` | server-only | Fang has markup f-strings instead (Phase 2) |
| `io`, `os` | server-only | Files, processes and the environment |
| `config` | server-only | Reads environment variables |
| `postgres`, `sqlite`, `redis` | server-only | Databases |
| `migrate`, `jobs` | server-only | Server processes |
| `auth` | server-only | Sessions and OAuth run on the server; the browser reads `/api/me` (spec `#csrf`) |
| `metrics`, `trace` | server-only | Server observability |

Fang's own modules live in `stdlib/` and are found before Viper's:
- **`fang`:** `mount(selector, html)` and `render(html)` (Phase 2); `Resource[T, E]`, `Store[T]`, `provide` and `use` (Phase 4, F30).
- **`fang.dom`:** generated element types and event types used in markup, bindings and refs.
- **`http`:** browser client (F29); status codes do not discard response bodies.
- **`fang.api`:** what generated API clients are made of (F33). `http.Error` is in `http`.
- **`fang.router`:** `outlet()`, `go(path)`, `current()` and `Link` (Phase 4, F32).
- **Still to come:** `fang.testing`.

The markup types (`Html`, `StaticHtml`, `unsafe_html`) are in the Fang prelude, in Viper's `lang_sema/src/prelude_fang.lang`.
