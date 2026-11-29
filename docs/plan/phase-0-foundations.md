# Phase 0: Foundations

**Needs:** nothing. **Size:** S. **Spec sections:** none (infrastructure).

## Goal

An empty but working pipeline: `fang check hello.fg` parses and type-checks a Fang file with Viper's front end in the Fang dialect, and `fang run hello.fg` prints "not implemented" from a stub backend. The test harnesses and CI run green on that.

## Read first

- `docs/03-compiler-architecture.md` in the Viper repo: pipeline, crate boundaries, "Renaming the language".
- `docs/07-testing-and-performance.md` in the Viper repo: test layers, `# expect:` headers, `.stderr` goldens.
- `crates/lang_names/src/lib.rs` in the Viper repo, and every place that reads it.
- `crates/lang_sema/src/lib.rs`: the public entry points (`check_modules`, `check_program`, `analyze`, `ModuleInput`).
- Decisions F1, F3, F10, F12, F13.

## Tasks

### P0.1: Fang Cargo workspace
- Create `Cargo.toml` (workspace, edition 2024, `rust-version` matching Viper) and these crates:
  - `crates/fang_names`: the Fang constants from F1
  - `crates/fang_cli`: binary `fang`
  - `crates/fang_codegen_js`: empty library
- Depend on `lang_diag`, `lang_format`, `lang_syntax` and `lang_sema` as git dependencies pinned with `rev = "<sha>"`. Document the `[patch."https://github.com/SammyThorne/new_language"]` override for a local checkout at `../new_language` in `docs/building.md`, but don't commit it active.
- **Acceptance:** `cargo build --workspace` succeeds on a clean machine with no LLVM installed.

### P0.2 [upstream]: Dialect setting in the shared front end
- In the Viper repo, add `lang_syntax::Dialect { Viper, Fang }`, or an equivalent `FrontendConfig`. It carries:
  - the source extension
  - the standard library root
  - which dialect-only features are on
- Thread it through the lexer, parser, module loader and `lang_sema` entry points. Viper's own CLI passes `Dialect::Viper`, and its behaviour must not change.
- Make `lang_sema`'s standard-library lookup take the root from that config, so Fang can supply its own `stdlib/`.
- Move anything in the front-end crates that reads `lang_names` for the extension or stdlib path to read the config instead.
- **Acceptance:** Viper's full test suite passes unchanged (`make test` in the Viper repo). A new unit test shows `.fg` imports resolving under `Dialect::Fang`.

### P0.3: `fang check`
- `fang check <file.fg>` loads the module graph with `Dialect::Fang`, runs `check_modules`, and prints diagnostics with `lang_diag`'s renderer. Exit codes match `viper check`.
- `.vi` files are importable from `.fg` files (needed for shared types later). The loader accepts both extensions under the Fang dialect.
- **Acceptance:** a `hello.fg` identical to a Viper hello-world checks cleanly. A file with `if items:` reports `E0317` with Viper's wording.

### P0.4: Browser standard library skeleton
- Create `stdlib/` with a `prelude` override if needed, plus an empty `fang.lang` and a `dom.lang`. They only have to make the loader happy.
- Write down which Viper stdlib modules are browser-safe (F3 and the spec's shared-types section): `json`, `re`, `time`, `datetime`, `uuid`, `log`, `http` (client part). Server-only: `postgres`, `sqlite`, `redis`, `os`, `io`, `jobs`, `migrate`, `auth`, `config`, `metrics`, `trace`, `template`, `crypto` (unless reviewed).
- **Acceptance:** `docs/stdlib-map.md` lists every Viper stdlib module with "browser", "server-only" or "Fang replacement", and one line of reason each.

### P0.5: Test harnesses
- `crates/fang_cli/tests/programs.rs`: runs every `tests/run/*.fg`, compares stdout to the `# expect:` lines. Same header format as Viper.
- `crates/fang_cli/tests/ui.rs`: runs `fang check` on every `tests/ui/*.fg` and compares stderr to the `.stderr` golden. `FANG_BLESS=1` rewrites the goldens.
- `tests/shared/`: a placeholder README describing the differential suite (filled in Phase 1).
- **Acceptance:** the UI harness passes with two goldens (`E0317`, and `E0100` for `class`). The run harness is wired up but its tests are marked ignored until Phase 1.

### P0.6: Runtime package skeleton
- `runtime/` holds a TypeScript package `@fang/runtime` with `package.json`, `tsconfig.json`, a build to `runtime/dist/` (plain `tsc` or esbuild, pinned version) and a test runner (`node --test` or vitest, pinned).
- **Acceptance:** `npm ci && npm run build && npm test` passes in `runtime/` with one trivial test.

### P0.7: CI
- A workflow running:
  - `cargo fmt --check`
  - `cargo clippy -- -D warnings`
  - `cargo test --workspace`
  - the runtime's `npm ci && npm test`
- Copy Viper's name-spelling check: no Rust file outside `fang_names` contains "Fang" or ".fg".
- **Acceptance:** CI is green on the phase's final commit.

## Exit criteria

- [ ] `cargo build --workspace` and `cargo test --workspace` pass with no LLVM on the machine.
- [ ] `fang check` works on `.fg` files and reports Viper's codes for shared rules.
- [ ] The upstream Dialect change is merged in the Viper repo, Viper's tests pass, and Fang pins that commit.
- [ ] `docs/stdlib-map.md` exists.
- [ ] CI is green.
- [ ] `docs/building.md` explains how to build, test, and develop against a local Viper checkout.

## Out of scope

Code generation, markup, any runtime behaviour beyond the skeleton.
