# Building and testing

## Requirements

- **Rust**, stable, 1.85 or newer (edition 2024). `rustup` is the easiest way to install it.
- **Node.js 20 or newer.** `fang run` and the tests execute compiled programs with it. Set `FANG_NODE` to use a `node` that isn't on the path.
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

## Tests

| Folder | Holds |
|---|---|
| `tests/run/*.fg` | Fang programs with `# expect:` lines (and `# expect-exit:`, `# expect-stderr:`, `# args:`, `# debug-only:`) |
| `tests/shared/*.vi` | Viper's own test programs. Fang must give the same output ([tests/shared/README.md](../tests/shared/README.md)) |
| `tests/ui/*.fg` | Programs that must fail to compile, with their expected `.stderr`. `FANG_BLESS=1 cargo test` rewrites the goldens |
| `runtime/test/*.test.js` | Runtime unit tests |

## The Viper dependency

The front-end crates come from [SammyThorne/new_language](https://github.com/SammyThorne/new_language), pinned by `rev` in the root `Cargo.toml`.

**Right now (Phase 2):** Fang needs Viper's `fang-dialect` branch (decision F22), which isn't pushed yet. To build:
1. Check out that branch in `../new_language`.
2. Put the patch below in `.cargo/config.toml`, which is git-ignored.

Once the branch is on GitHub, bump `rev` and drop the patch.

**To work against a local Viper checkout** (for tasks marked [upstream]): clone it next to this repository as `../new_language`, then add the following to `.cargo/config.toml` (git-ignored), or to the root `Cargo.toml` without committing it:

```toml
[patch."https://github.com/SammyThorne/new_language"]
lang_diag = { path = "../new_language/crates/lang_diag" }
lang_syntax = { path = "../new_language/crates/lang_syntax" }
lang_sema = { path = "../new_language/crates/lang_sema" }
```

**To take a new Viper version:**
1. Change `rev` in all three `[workspace.dependencies]` entries.
2. Run `cargo test`.
3. Refresh `tests/shared` as its README describes.
