# Phase 5: Backend interop and server rendering

**Needs:** Phase 4 (and Phase 7's `fang dev` for P5.4, or do P5.4 as part of Phase 7). **Size:** M. **Spec sections:** `#shared-types`, `#api-clients`, `#serving`, `#dev-proxy`, `#csrf`, `#ssr`.

## Goal

The notes frontend from Phase 4 runs unchanged against five real backends: Viper, Flask, Django, Go and Node.js. Pages typed `StaticHtml` can be prerendered, and rendered per request in Node and natively in Viper.

## Read first

- Viper `docs/12-openapi-docs-plan.md`: how `server.docs` produces OpenAPI 3.1 from route types. Fang's importer must round-trip it.
- Viper `docs/05-standard-library.md`: the `http.csrf()` and `auth` sections.
- Decisions F3, F7, F9.

## Tasks

### P5.1: Shared `.vi` modules in browser builds
- Importing a server-only module into browser code (directly or through a chain) is `F0305`, with the import chain shown. The browser/server list comes from `docs/stdlib-map.md` (P0.4).
- **Acceptance:** `examples/fullstack-viper/shared/models.vi` is used by both the server and the web app, and UI tests cover a direct and an indirect server-only import.

### P5.2: `fang api import`
- Read an OpenAPI 3.0 or 3.1 document from a file or URL. Generate a `.fg` module with:
  - structs (`@derive(Json)`)
  - enums for string enums and `oneOf` with a discriminator
  - one function per operation returning `Result[T, http.Error]`
- Handle path, query, header and JSON body parameters, and `nullable`/`T?`. Make the output deterministic.
- `--watch` regenerates when the document changes.
- Golden tests use real documents from:
  - Viper `server.docs`
  - FastAPI
  - django-ninja
  - DRF + drf-spectacular
  - APIFlask
  - huma (Go)
  - Fastify + @fastify/swagger

  Check the documents in under `tests/openapi/`, with a script that regenerates them.
- **Acceptance:** each golden compiles, and unsupported schema features produce a clear warning naming the schema path.

### P5.3: Build manifest and backend helpers
- `fang build` writes `dist/manifest.json` (entry → JS, CSS and preload lists).
- Write small helper packages in `integrations/`:
  - `fang-flask`: Jinja global `fang_assets(entry)`
  - `django-fang`: template tag `{% fang_assets "entry" %}`
  - `fang-go`: `fang.Assets(entry)` plus an `SPA(fs.FS)` handler
  - `@fang/express`: middleware and a helper
- Viper needs no helper (`server.static(..., fallback="index.html")`); add a Viper example that does manifest-based tags only if the user asks for it later.
- **Acceptance:** each helper has its own unit test in its own language.

### P5.4: Dev proxy
- `fang.toml` `[dev] proxy` entries for HTTP and WebSocket, so cookies and CSRF behave the same as in production.
- **Acceptance:** an integration test in which the dev server proxies to a stub backend, and a cookie set by the backend is sent on the next proxied request.

### P5.5: Reference full-stack examples
- `examples/fullstack-{viper,flask,django,go,node}/`. Each has a notes API (list, get, create, update, delete) with CSRF on, an OpenAPI document, and the Phase 4 notes frontend switched from `http.mock` to the generated client.
- One CI job per example runs the backend, builds the frontend, and runs the same Playwright test.
- **Acceptance:** all five jobs are green.

### P5.6: Server rendering
1. **Prerender:** `@route(..., prerender=True)` on routes whose page is `StaticHtml`, or whose `Resource`s can be loaded at build time from a configured URL, writes `dist/<path>/index.html`.
2. **Node SSR:** `fang build --ssr` emits `render(url) -> {html, head, status}`. The client attaches to the server-rendered markup (hydration), and only `Html` islands ship JS.
3. **Viper-native SSR [upstream-adjacent]:** `fang build --emit-viper` writes `.vi` render functions for `StaticHtml` components, compiled by Viper into the server.
   - Possible because `StaticHtml` functions are pure Viper code plus markup (F2, F3).
   - Needs `Dialect::Viper` to accept the markup and `@component` parts used by `StaticHtml`, so coordinate this upstream and record the decision.
- **Acceptance:**
  - prerendered pages match client-rendered DOM
  - hydration attaches without re-creating nodes (counted with MutationObserver)
  - the Viper example serves a natively rendered page

## Exit criteria

- [ ] All five full-stack CI jobs are green.
- [ ] The OpenAPI goldens compile.
- [ ] The three SSR modes work on the notes example.
- [ ] The spec sections at the top match, and the spec's "(planned)" marker is removed from `#ssr`.

## Out of scope

Authentication flows beyond reading `/api/me` and CSRF; migration tooling (F9).
