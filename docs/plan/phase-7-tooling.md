# Phase 7: Developer tooling

**Needs:** Phase 2 to start. HMR needs Phase 3, and route-aware features need Phase 4. It can run alongside Phases 3–5 in its own session, touching only `crates/fang_cli/src/{dev,lsp,fmt,test}*`, `vite-plugin-fang/` and `editors/`. **Size:** M. **Spec sections:** `#install`, `#cli`, `#compiler-errors`, `#testing`.

## Goal

The everyday loop is comfortable:
- `fang new`, `fang dev` with hot reload, and `fang build`
- editor diagnostics, hover and completion, including inside markup
- `fang fmt`, `fang test` and `fang explain`

## Read first

- Viper's `crates/lang_cli/src/{lsp,fmt}.rs` and its `editors/` folder (VS Code, Zed, tree-sitter grammar). Reuse them; don't rewrite them.
- Decisions F11, F12, F13.

## Tasks

### P7.1: `fang new`
- Scaffolds `fang.toml`, `index.html`, `src/main.fg`, `.gitignore`, and a sample test.
- **Acceptance:** `fang new x && cd x && fang build` succeeds.

### P7.2: `vite-plugin-fang` and `fang dev` / `fang build`
- The plugin transforms `.fg` (and imported `.vi`) by calling `fang compile --json`, which returns JS, CSS, source maps, dependencies and diagnostics. Diagnostics appear in Vite's error overlay.
- `fang dev` and `fang build` run a pinned Vite with the plugin, the `[dev]` settings and `[npm]` dependencies from `fang.toml`. Vite stays an implementation detail: the user never writes a Vite config.
- **Acceptance:** a cold `fang dev` start on `examples/notes` takes under 2 s, and an edit shows up in the browser in under 300 ms. Record both numbers.

### P7.3: Hot module replacement
- Changing a component's `render` or methods swaps them in place and keeps field values.
- Changing a component struct's fields remounts that component.
- Changing a `css"""` literal swaps the styles only.
- **Acceptance:** Playwright tests for each case.

### P7.4: Language server
- `fang lsp` reuses `lang_sema::analyze` for:
  - diagnostics
  - hover types
  - go-to-definition across `.fg` and `.vi` files
  - completion
- Add markup-aware completion:
  - tag names, including components in scope
  - attributes for the element
  - props for components
  - `on:` events
  - `bind:` targets
- **Acceptance:** LSP protocol tests in the style of Viper's `tooling.rs`.

### P7.5: Editor support
- Extend the tree-sitter grammar (upstream, under the Fang dialect) or inject HTML highlighting into markup f-strings.
- VS Code and Zed extensions that associate `.fg` and start `fang lsp`.
- **Acceptance:** a screenshot or recording of highlighting and completion in VS Code, committed under `editors/README.md`.

### P7.6: `fang fmt`
- Use Viper's formatter for Fang code. Markup inside f-strings is formatted with one element per line once it exceeds the line width, with attributes wrapped consistently.
- **Acceptance:** formatting is idempotent on the whole test corpus, and `--check` works.

### P7.7: `fang test`
- `@test` functions (Viper style) run in Node with happy-dom (pinned). Provide `fang.testing.{render, click, type_text, find}` and `http.mock`. Writes and pending tasks settle before each assertion.
- `--browser` runs the same tests in Playwright Chromium.
- **Acceptance:** the spec's `#testing` examples pass, and so does a failing-test case with a readable message.

### P7.8: `fang explain`
- The error reference at `docs/errors.md` covers every `F` and `W09xx` code with an example and a fix. `fang explain F0303` prints the entry.
- **Acceptance:** every code in decision F10 has an entry, enforced by a test.

## Exit criteria

- [ ] Every task's acceptance line holds.
- [ ] The spec's `#install`, `#cli`, `#compiler-errors` and `#testing` sections match the tools.
- [ ] The timing numbers from P7.2 are recorded in `docs/performance.md`.

## Out of scope

A browser playground (WASM build of the compiler) and devtools extensions. They are candidates for after 1.0.
