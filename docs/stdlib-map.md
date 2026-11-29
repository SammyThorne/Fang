# Viper standard library in the browser (P0.4)

Which of Viper's standard library modules browser code can import. It's the list that `F0305` (server-only import, Phase 5) will enforce, and it says which externs the runtime must provide.

Today Fang loads Viper's own `.lang` sources for these modules (through `lang_sema::stdlib`), and `runtime/src/rt.js` implements their `@extern` functions as they are ported. Calling an extern that isn't ported panics with "`lrt_…` is not available in the browser yet".

| Module | Status | Reason |
|---|---|---|
| `json` | browser, port in progress (P1.10) | Pure data. Encode and decode run on the runtime's type descriptors |
| `re` | browser, externs to port | Maps to JS `RegExp`, with care for Viper's syntax |
| `time` | browser, externs to port | `monotonic` and `now` map to `performance.now()` and `Date.now()`; `sleep` suspends (P1.9) |
| `datetime` | browser, externs to port | Pure computation plus the local time zone from `Intl` |
| `uuid` | browser, externs to port | `crypto.randomUUID()` and `crypto.getRandomValues` |
| `log` | browser, externs to port | Writes to `console` |
| `http` | client part only (Phase 4) | `get`, `fetch` and `decode_json` map to `fetch`. The server (`Server`, routes, `serve`) is server-only |
| `crypto` | server-only until reviewed | Hashing could map to `crypto.subtle`, but it's asynchronous and some algorithms differ; review before allowing |
| `template` | server-only | Fang has markup f-strings instead (Phase 2) |
| `io`, `os` | server-only | Files, processes and the environment |
| `config` | server-only | Reads environment variables |
| `postgres`, `sqlite`, `redis` | server-only | Databases |
| `migrate`, `jobs` | server-only | Server processes |
| `auth` | server-only | Sessions and OAuth run on the server; the browser reads `/api/me` (spec `#csrf`) |
| `metrics`, `trace` | server-only | Server observability |

Fang's own modules (`fang`, `fang.dom`, `fang.router`, `fang.testing`, browser `http`) start in Phase 2. P0.4's `stdlib/` skeleton is deferred to then (decision F16).
