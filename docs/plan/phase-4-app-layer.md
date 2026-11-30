# Phase 4: Application layer

**Needs:** Phase 3. **Size:** M. **Spec sections:** `#routing`, `#fetching`, `#async`, `#stores`, `#forms`, `#styles`, `#modules` (`[npm]`, css imports).

## Goal

A multi-page app with routes, data from an HTTP API, shared session state, validated forms and scoped styles. The spec's notes example runs against a mock API.

## Read first

- Viper `docs/05-standard-library.md`: the `http` client API (`http.get`, `http.fetch`, `http.decode_json`) that Fang must match, and how route parameters are bound (`@http.get`). `@route` mirrors that binding.
- Decisions F3, F8, F12.

## Tasks

### P4.1: Browser `http` client
- `stdlib/http.lang` declares Viper's client types (`ClientResponse`, `ClientError`) and functions (`get`, `fetch`, `decode_json[T]`) and implements them on Fetch through externs into the runtime.
- Add `http.configure(csrf_cookie=..., csrf_header=..., base_url=...)` and `http.mock(...)` for tests.
- A completed response, including non-2xx, is `Ok(ClientResponse)`; network failures are `Err(ClientError)`, never a panic. Higher-level API helpers decide which HTTP statuses to turn into errors (F29).
- **Acceptance:** run tests against a local mock server, and a `tests/shared/` program that uses `http.get` compiles under both Viper and Fang.

### P4.2: `Resource[T, E]`
- The state enum `Loading | Ready(T) | Failed(E)`. Loading starts on mount.
- `reload()` keeps showing stale data while the new data loads.
- A loader that reads fields reloads when those fields change, and drops out-of-order responses.
- **Acceptance:** DOM tests covering each behaviour with `http.mock` and controlled delays.

### P4.3: `Store[T]`, `provide`, `use[T]`
- Store fields are tracked like component state.
- `provide` scopes a store to a subtree, and `use` finds the nearest one. A missing provider panics with the component path in the message.
- **Acceptance:** the spec's `ThemeToggle` example works, and two sibling subtrees with different providers stay independent.

### P4.4 [upstream]: `@route` checking
- `@route("/path/{name}")` on a `@component` struct:
  - path names must be fields (`F0201`)
  - field types must be parseable from text (`int`, `str`, `float`, `bool`, `uuid`, enums with `JsonString`)
  - query fields come from fields with defaults or `T?`
- Share the checking code with Viper's `check/http.rs` where possible; don't duplicate its parameter-binding logic.
- **Acceptance:** UI tests for each rule.

### P4.5: Router runtime
- Implement:
  - history-API navigation
  - `Link`, `router.go`, `router.current`, `router.outlet()`
  - nested layouts by path prefix
  - `*` fallback
  - scroll restoration
  - per-route code splitting (each routed component is a dynamic import)
- Build-time warning for `Link to="..."` literals that match no route.
- **Acceptance:** Playwright tests navigate, go back and forward, deep-link and reload, and lazy-load a route chunk.

### P4.6: Forms
- Struct-bound forms (spec `#forms`): `bind:` on nested struct fields, validation through `Result`-returning methods, `role="alert"` error rendering, and `bind:files` producing `dom.File`.
- **Acceptance:** the spec's `SignUpForm` runs, and the same `check` function compiled from a shared `.vi` file gives the same results in Viper and Fang.

### P4.7: Styles
- `css"""..."""` literals: parse with `lightningcss`, scope selectors with a per-file hash class added to every element that markup in that file creates, and keep `:global(...)` selectors unscoped.
- Extract CSS to one file per route chunk, and add `import "./x.css"` for global stylesheets.
- `style:prop={...}` and `style:--var={...}`.
- **Acceptance:**
  - a CSS syntax error fails the build with a span
  - DOM tests show scoped styles don't leak between files
  - the CSS output is minified

### P4.8: Notes example
- `examples/notes/`: list, detail and edit routes, a session store, a form with validation, and scoped styles, against an `http.mock` backend.
- **Acceptance:** a Playwright test walks through create, edit and delete.

## Exit criteria

- [x] Every task's acceptance line holds.
- [x] The spec sections at the top match the implementation.
- [x] `examples/notes` works end to end.

## Out of scope

Real backends, OpenAPI, server rendering (Phase 5); the dev server (Phase 7). Use `fang build` plus a static server for Playwright until Phase 7 lands.

## Closeout evidence

"Playwright tests" are `tests/dom` cases in the installed Chromium (F25).

| Task | Checked by |
|---|---|
| P4.1 | `tests/run/http_status.fg`, `tests/shared/http_transport_error.vi`, `runtime/test/http.test.js` |
| P4.2, P4.3 | `tests/dom` resource and store cases |
| P4.4 | `tests/ui/route_field.fg`, `route_types.fg`, `route_declaration.fg`; unit tests in Viper's `lang_sema` |
| P4.5 | `tests/dom/router.fg`, `tests/ui/route_dead_link.fg` |
| P4.6 | `tests/dom` sign-up form, `tests/shared/signup_check.vi` |
| P4.7 | `tests/dom/styles.fg`, `tests/ui/css_*.fg` |
| P4.8 | `examples/notes/test.dom` |
