# Building and testing

## Requirements

- **Rust**, stable, 1.85 or newer (edition 2024). `rustup` is the easiest way to install it.
- **Node.js 20 or newer.** `fang run` and the tests execute compiled programs with it. Set `FANG_NODE` to use a `node` that isn't on the path. The packages that the compiler's own commands use (F38) are installed in `~/.cache/fang`; `FANG_CACHE` moves them.
- **npm** (it comes with Node.js), for programs that call JavaScript packages and for the DOM test `tests/dom/npm`, which downloads pinned packages the first time. Set `FANG_NPM` to use another.
- **For the browser suite:** use Node.js 22+ and Chromium (or set `CHROMIUM` to a compatible Chrome executable). Without a browser, the local Rust test harness skips DOM tests.
- No LLVM. Fang uses only Viper's front-end crates (decision F3).

## Commands

```bash
cargo build                      # the `fang` compiler, in target/debug
cargo test                       # unit tests, run tests, the shared suite and diagnostics goldens
cargo clippy --all-targets -- -D warnings
cargo fmt --check
(cd runtime && npm test)         # the JavaScript runtime's unit tests
```

```bash
target/debug/fang check app.fg            # type-check
target/debug/fang run app.fg [args...]    # compile and run in Node
target/debug/fang build app.fg -o app.js  # one JavaScript file, runtime included
target/debug/fang build app.fg --emit=js  # print the JavaScript (also tokens, ast, hir)
```

Debug builds check `int` overflow (decision F7). Set `FANG_RELEASE=1` to build without those checks.

The output keeps only the runtime functions the program reaches (`crates/fang_codegen_js/src/shake.rs`), and a release build also drops comments and indentation. Set `FANG_NO_SHAKE=1` to keep the whole runtime when debugging the runtime itself.

## Tests

| Folder | Holds |
|---|---|
| `tests/run/*.fg` | Fang programs with `# expect:` lines (and `# expect-exit:`, `# expect-stderr:`, `# args:`, `# debug-only:`) |
| `tests/shared/*.vi` | Viper's own test programs. Fang must give the same output ([tests/shared/README.md](../tests/shared/README.md)) |
| `tests/ui/*.fg` | Programs that must fail to compile, with their expected `.stderr`. `FANG_BLESS=1 cargo test` rewrites the goldens |
| `tests/dom/*.fg`, `examples/*/test.dom` | Browser behavior, including static render parity and TodoMVC. Run `FANG_RELEASE=1 node tests/dom/run.mjs target/debug/fang` after `cargo build` to exercise release output too. |
| `tests/openapi/*.json` | Real OpenAPI documents, the clients made from them and the warnings (`FANG_BLESS=1` rewrites both). `run.fg` calls the clients. `refresh.sh` makes the documents again from `apps/`; `edge.json` is written by hand |
| `crates/fang_cli/tests/dist.rs` | `fang build` for a server, and `--static`: hashed names, the manifest and the page shell |
| `crates/fang_cli/tests/docs.rs` | The code on the spec page (with `tests/spec/`) and in `docs/guides/` compiles and prints what it says. The file's header has the attributes that a block on the spec page may need |
| `bench/budgets.mjs`, `bench/keyed.mjs` | The budgets ([performance.md](performance.md)), in CI and nightly |
| `crates/fang_cli/tests/emit_viper.rs` | `--emit-viper`: the emitted module renders what Fang does. With `VIPER` set to Viper's command, Viper runs it too |
| `SSR=1 node tests/dom/run.mjs target/debug/fang` | The browser tests again, on pages that Node.js rendered and the program attached to |
| `STATIC=debug node tests/dom/run.mjs target/debug/fang` | The same for pages that `--static` writes, opened from disk (or `STATIC=release`) |
| `integrations/` | Helpers for backends, each tested in its own language ([integrations/README.md](../integrations/README.md)) |
| `examples/fullstack-*/` | The notes app on five backends. `examples/fullstack-web/test.mjs COMPILER NAME` runs one (it needs the backend's tools); CI runs each in a job of its own |
| `runtime/test/*.test.js` | Runtime unit tests |

## Fuzzing

`fuzz/` has targets for the markup parser (`markup`) and the CSS scoper (`css`), which must never panic. They need `cargo install cargo-fuzz@0.13.1 --locked` and a nightly compiler, and CI runs each for ten minutes every night (`.github/workflows/nightly.yml`):

```bash
cargo +nightly fuzz run markup fuzz/corpus/markup tests/run tests/dom tests/ui -- -max_total_time=600 -max_len=16384
```

A crash is written to `fuzz/artifacts`. Add its input to a test when fixing it.

## The Viper dependency

The front-end crates come from [SammyThorne/new_language](https://github.com/SammyThorne/new_language), pinned by `rev` in the root `Cargo.toml`.

Fang takes the shared front end from Viper's `fang-dialect` branch (decision F22). A normal checkout builds with `cargo build --locked`; it does not need a sibling checkout. Use the local patch below only while developing upstream changes. Do not commit a lockfile generated with that patch active.

**To work against a local Viper checkout** (for tasks marked [upstream]): clone it next to this repository as `../new_language`, then add the following to `.cargo/config.toml` (git-ignored), or to the root `Cargo.toml` without committing it:

```toml
[patch."https://github.com/SammyThorne/new_language"]
lang_diag = { path = "../new_language/crates/lang_diag" }
lang_syntax = { path = "../new_language/crates/lang_syntax" }
lang_sema = { path = "../new_language/crates/lang_sema" }
```

**To take a new Viper version:**
1. Run Viper's `make test` and publish the validated commit on `fang-dialect`.
2. With no local patch active, change `rev` in all three `[workspace.dependencies]` entries and the two in `fuzz/Cargo.toml`, run `cargo build` and `(cd fuzz && cargo fetch)` to update both `Cargo.lock`s, and run `cargo test --workspace --locked`.
3. Run the differential suite again: refresh `tests/shared` as [its README](../tests/shared/README.md) describes, and run `cargo test -p fang_cli --test programs shared_programs`. Every program gives what Viper's own tests expect of it, or is in `EXCLUDED.md` with the reason. A program that used to pass and is now excluded is a bug to fix first.
4. Build that Viper and run `VIPER=<its command> cargo test -p fang_cli --test emit_viper`, and the full-stack examples.

**Every week**, `.github/workflows/viper-main.yml` merges Viper's `main` into the pinned revision (`main` does not have the Fang dialect) and runs Fang's tests on the result, which is what the next bump would take. It opens the issue "Fang does not build against Viper's main" when that fails, or comments on the one that is open. A merge conflict counts as a failure: merge `main` into `fang-dialect` and bump.

## Releasing

1. Set `version` in the root `Cargo.toml`, run `cargo build`, and write `docs/releases/<version>.md`.
2. Push to `main` and wait for CI. A push that changes `Cargo.toml` also runs `.github/workflows/release.yml`, which builds the binary and follows the spec's "Installing" on two bare machines, without publishing anything.
3. Tag it: `git tag v<version> && git push origin v<version>`. The same workflow then publishes the release.
