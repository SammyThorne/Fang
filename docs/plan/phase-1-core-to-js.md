# Phase 1: Core language to JavaScript

**Needs:** Phase 0. **Size:** L. **Spec sections:** `#values` through `#modules`, `#js-mapping`, `#async`, `#from-viper`.

## Goal

Every Viper language feature that doesn't need the DOM compiles to JavaScript and runs in Node with the same output as `viper run`. This is the largest phase. Everything after it builds on the code generator written here.

## Read first

- `crates/lang_sema/src/hir.rs` in the Viper repo: the typed HIR you consume. It has no sugar and fully resolved names.
- `crates/lang_codegen/src/*.rs` in the Viper repo: how each HIR node is lowered to LLVM. Mirror its file split (`expr`, `stmt`, `matching`, `traits`, `json`, `builtins`).
- Viper `docs/01-language-design.md` and `docs/02-type-system-and-traits.md`: the language reference.
- Decisions F4, F7, F8, F13.

## Tasks

### P1.1: Codegen skeleton and output layout
- `fang_codegen_js` takes a `hir::Program` and returns one ES module per Fang module, plus source maps.
- Choose and document the JS name scheme:
  - module path → file path
  - `pub` → `export`
  - mangling for names that clash with JS reserved words
- Pick a JS emission approach: an `oxc` AST plus codegen, or a small hand-written printer with a source-map builder. Record the choice as a decision.
- **Acceptance:** `fang build hello.fg` writes `out/hello.js`, and `node out/hello.js` prints "Hello".

### P1.2: Values, operators, control flow
- Lower `int`, `float`, `bool` and `str` as described in F7, including:
  - debug-build checks for the `int` safe range
  - `/` vs `//` semantics matching Viper
  - `**`
  - comparisons
  - `and`/`or` short-circuiting
  - `if`/`while`/`for`/`break`/`continue`
  - ternaries
- **Acceptance:** run tests for arithmetic, comparisons and loops match Viper's output for the same programs.

### P1.3: Strings and f-strings
- Implement string methods (Viper's prelude list), UTF-8 byte-offset `len` and slicing with an ASCII fast path, raw and triple-quoted strings, and f-strings.
- Reuse the format-spec semantics from `lang_format`. Either port its logic into the runtime as TS, or compile it to WASM if the port is too risky. Decide and record the choice.
- **Acceptance:** a test covering every format spec that Viper's `tests/run` uses gives identical output.

### P1.4: Collections and comprehensions
- `list` → Array, `dict` → Map (insertion order), `set` → Set with structural keys for `Eq + Hash` types, tuples, `frozendict`.
- Implement comprehensions, every built-in function (`len`, `range`, `enumerate`, `zip`, `sorted`, `reversed`, `sum`, `min`, `max`, `any`, `all`, …), and panics on a missing key or bad index.
- **Acceptance:** Viper's collection run tests, copied to `tests/shared/`, match.

### P1.5: Structs, enums, `match`, traits, generics
- Structs become JS classes. Enums become tagged objects, and `match` becomes a `switch` with guards.
- Traits lower to prototype methods. Trait objects use JS dispatch; operator traits become method calls.
- Implement `@derive(Eq, Hash, Display, Ord, Copy)`, and `@frozen` (`Object.freeze` in debug builds).
- Generics are erased, unless the monomorphised HIR is simpler to consume; check what `lang_sema` hands over and record the choice.
- **Acceptance:** Viper's README example and the shapes, enums and generics run tests match.

### P1.6: Errors and panics
- Implement `Result`, `Option`, `?`, `unwrap`, `unwrap_or`, and user error types (`impl Error`).
- A panic throws `FangPanic` with a message and source location; uncaught, it prints Viper's format and exits with status 101 in Node.
- **Acceptance:** panic messages and exit codes match Viper's for the panic run tests.

### P1.7: Closures, lambdas, `with`, iterators
- Lambdas, function values (`def(A) -> R`), `with` calling `exit()` on every path, user iterators (`iter`/`next`).
- **Acceptance:** closure and iterator run tests match.

### P1.8: Modules and imports
- One ES module per source module, with `import` mapped to ES imports.
- `.vi` files compile alongside `.fg` files.
- **Acceptance:** a multi-module project with a shared `.vi` model file builds and runs.

### P1.9: Suspension inference and tasks (F8)
- Over the HIR call graph, mark every function that transitively calls a suspending primitive.
- Emit marked functions as `async` and their call sites with `await`.
- For calls through function values: track "may suspend" in the function type's effect, or treat every indirect call as possibly suspending. Pick one, document it, and test it.
- `spawn` → a promise-backed `Task`, `join` → `await`. `Channel[T]` → an async queue. `Mutex` and `Atomic` → trivial wrappers.
- **Acceptance:** Viper's `channels` and `tasks` run tests produce the same output, where it is deterministic.

### P1.10: JSON
- `@derive(Json)`, `@json(name=...)`, `json.encode`, `json.decode[T]`, `json.parse`/`json.Value`, with codecs generated at compile time like Viper's. `i64` is encoded as a JSON string (F7).
- **Acceptance:** Viper's JSON run tests match, and JSONTestSuite `y_`/`n_` cases behave as they do in Viper.

### P1.11: Differential conformance suite
- `tests/shared/*.vi` programs run under both `viper run` and `fang run`, and CI diffs their output.
- Seed it with every Viper `tests/run/*.vi` program that uses no server-only module and no 64-bit overflow. List the excluded programs and the reason for each in `tests/shared/EXCLUDED.md`.
- If `viper` isn't installed in CI, check in the expected outputs, and keep a script that regenerates them from a Viper build.
- **Acceptance:** the suite passes, and the exclusions list is reviewed.

### P1.12: `fang run`
- `fang run file.fg` compiles to a temporary directory and runs `main` in Node, passing the arguments through.
- **Acceptance:** the run harness from P0.5 is enabled and green.

## Exit criteria

- [ ] Every task's acceptance line holds.
- [ ] The differential suite passes, with exclusions documented.
- [ ] Generated code contains no `eval` or `new Function`.
- [ ] Spec sections `#values`–`#modules`, `#async` and `#js-mapping` match what was built, or the spec is updated and a decision recorded.

## Out of scope

DOM, markup, components, the browser `http` client (stub it so it compiles; it is implemented in Phase 4), bundling.
