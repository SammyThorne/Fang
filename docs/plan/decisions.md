# Decision records

Each decision has an id, a date, the decision itself, why it was made, and what it rules out. **Agents:** do not reverse a decision on your own. If a task cannot be done without changing one, stop and write the conflict in the phase's handoff log (see [README](README.md#handoff-log)) for the user to decide. New decisions made while you execute a phase go at the bottom of this file with the next free id.

The Viper compiler keeps its own records in `docs/08-decisions-and-risks.md` in [SammyThorne/new_language](https://github.com/SammyThorne/new_language). Ids here start with `F` so the two sets never collide.

---

### F1: Name, extension, commands (2026-11-29)
- The language is **Fang**. Source files use **`.fg`**. The CLI is `fang`. The manifest is `fang.toml`, the lock file `fang.lock`, and the environment prefix `FANG_`.
- Like Viper, every name-dependent constant lives in one place (Fang's equivalent of `lang_names`). No other source file spells "Fang" or "fg".

### F2: Components are `@component struct` + `impl` (2026-11-29)
- A stateful component is a `struct` annotated `@component`, with its behaviour in `impl` blocks. It implements the `Component` trait (`render`, and optionally `mount` and `unmount`). A stateless component is a `def` that returns `Html` or `StaticHtml`.
- Every component and every built-in element has an implicit `children: list[Node]` field.
- Fields without `priv` are props. `priv` fields are internal state.
- **This model is the same in Viper and Fang.** There is no `class` keyword in either language (Viper's E0100 applies).
- **Rules out:** classes, inheritance, hooks.

### F3: One shared front end with Viper (2026-11-29)
- Fang reuses Viper's front-end crates (`lang_diag`, `lang_format`, `lang_syntax`, `lang_sema`) from [SammyThorne/new_language](https://github.com/SammyThorne/new_language) as git dependencies pinned to a commit. They have no LLVM dependency (Viper `docs/03`).
- Fang-specific syntax and checks are added **upstream** in those crates behind a `Dialect` setting (`Viper` or `Fang`), not in a fork. This covers markup f-strings, `css"""` literals, `@component`, `@route`, the `Html`/`StaticHtml`/`Node` types, and the render and purity rules.
- Viper rejects Fang-only constructs with a clear error until it chooses to support them. The shared parts (`@component`, `StaticHtml` rendering) may later be enabled in Viper for server-side rendering.
- Fang's own repository holds what is browser-specific:
  - the JS code generator
  - reactivity and suspension analysis
  - the CSS pipeline
  - the JS runtime
  - the browser standard library
  - the CLI and dev tooling
- **Rules out:** copying the crates into this repository, or a separate Fang parser.
- **Why:** syntax and type rules can't drift apart, and every Viper fix reaches Fang with a rev bump.

### F4: Implementation stack (2026-11-29)
- The compiler is written in Rust (edition 2024, matching Viper's workspace).
- It emits ES2022 modules with source maps.
- The runtime is a TypeScript package (`runtime/`), built to ESM. Budget: 10 KB gzipped for counter-sized apps.
- CSS is parsed, scoped and minified with `lightningcss`.

### F5: Rendering model (2026-11-29)
- No virtual DOM.
- Markup compiles to `<template>` cloning plus fine-grained bindings: signals for state, effects for holes, keyed reconciliation for lists.
- `render` runs once.

### F6: Markup f-strings are type-directed (2026-11-29)
- An f-string whose expected type is `Html` or `StaticHtml` is parsed as markup at compile time.
- Holes are escaped. Raw HTML only goes through `unsafe_html`.
- Markup is strict: every tag closes.

### F7: Number and string semantics in JS (2026-11-29)
- `int` maps to JS `number`. Viper's `int` wraps at 64 bits; Fang's is exact up to ±2^53−1.
- **Refined (Phase 1 close):** debug builds panic when an `int` result is *not exact*, rather than whenever it leaves ±2^53−1. Results inside the range are always exact. Larger ones are compared with the exact BigInt answer, so a one-year `datetime.Duration` (3.15×10^16 ns, stored exactly) works, and 2^53 + 1 panics. Release builds don't check.
- **Correction (P1.10):** the original plan said `i64`/`u64` map to `BigInt`. Viper's source shows that `i64` is another name for `int`, so it can't. All integer types are JS numbers. JSON decoding refuses integers it can't hold exactly (F19).
- `str` maps to JS `string`, but `len` and slicing use UTF-8 byte offsets like Viper, with an ASCII fast path. Shared validation code then gives the same answers on both sides.
- The differential conformance suite (Phase 1) avoids overflow cases and documents this gap.

### F8: Colourless async (2026-11-29)
- No `async` or `await` in the language.
- The compiler infers which functions suspend and emits them as `async` functions, with `await` at their call sites.
- `spawn` and `join` map to promises.
- `render`, and anything `render` calls, may not suspend.

### F9: No migration tooling (2026-11-29)
- There is no plan to migrate existing React (or other framework) apps. Fang does not build web components for embedding in other frameworks, and does not wrap React components.
- Calling plain npm JavaScript libraries through `@extern` stays in scope (Phase 6).

### F10: Error codes (2026-11-29)
- A rule shared with Viper reports Viper's code (`E0317`, `E0321`, `E0322`, `E0326`, …).
- Fang-only rules use an `F` prefix with Viper's ranges: `F01xx` syntax, `F02xx` names, `F03xx` types and rules. Fang-only warnings use `W09xx`.
- The codes are defined upstream in `lang_diag/src/codes.rs`, because the checks live there (F3).

| Code | Rule |
|---|---|
| `F0100` | Markup syntax: tag not closed, closed in the wrong place, bad nesting |
| `F0101` | Bad attribute syntax (unquoted string, stray brace, duplicate attribute) |
| `F0200` | Unknown element or attribute |
| `F0201` | Route path names a field that does not exist |
| `F0300` | Missing, unknown or mistyped prop |
| `F0301` | `priv` field passed as a prop |
| `F0302` | Handler, binding or state read inside `StaticHtml` |
| `F0303` | `render` (or something it calls) suspends |
| `F0304` | `render` writes state |
| `F0305` | Server-only module imported into browser code |
| `F0306` | `bind:` target has the wrong type or is not a mutable field |
| `F0307` | Bad `@extern` declaration |
| `W0901` | F-string looks like markup but is typed `str` |
| `W0902` | List built from reordered state without `key=` |

### F11: The spec page is the source of truth (2026-11-29)
- `docs/spec/index.html` describes how Fang behaves.
- A change in behaviour updates the spec in the same commit, along with a test that shows the behaviour.
- If the spec and the compiler disagree, the compiler is wrong, unless a decision record here changes the spec.

### F12: Dev server and bundling via Vite (2026-11-29)
- `fang dev` and `fang build` drive Vite, through `vite-plugin-fang` in this repository, for npm resolution, HMR and production bundling.
- The plugin calls the compiler as a subprocess (`fang compile --json`). A napi-rs binding is an optimisation for later, only if subprocess cost shows up in measurements.
- Node.js 20+ is required for development and builds, not for serving `dist/`.

### F13: Tests mirror Viper's layout (2026-11-29)

| Folder | Holds |
|---|---|
| `tests/run/*.fg` | `# expect:` header lines, run in Node |
| `tests/ui/*.fg` | Each with a `.stderr` golden, blessed with `FANG_BLESS=1` |
| `tests/dom/*.fg` | DOM behaviour tests (Phase 3+) |
| `tests/shared/*.vi` | Run by both `viper run` and `fang run`, outputs compared |

### F14: One JavaScript file per program (2026-11-29, Phase 1)
- `lang_sema` merges every module of a program into one HIR program, so `fang build` writes one JS file: the runtime, inlined, followed by the program.
- This replaces P1.1's "one ES module per Fang module". Splitting per route chunk returns with Phase 4's code splitting, done by Vite (F12) over the single module or by grouping HIR functions per source module.

### F15: The runtime is JavaScript checked by TypeScript, for now (2026-11-29, Phase 1)
- `runtime/src/rt.js` is plain ES2022 with `// @ts-check` and JSDoc types. It has no npm dependencies and no build step, and the compiler inlines it with `include_str!`.
- This defers F4's "TypeScript package". Moving to `.ts` source with a build step is fine once the runtime grows DOM code (Phase 3), as long as the compiler still inlines a single built file.

### F16: The Viper dialect switch waits for Phase 2 (2026-11-29, Phase 0; done in Phase 2, see F22)
- P0.2, the upstream `Dialect` setting, is deferred.
- Phase 1 needs no upstream change. Fang's own loader (`crates/fang_cli/src/loader.rs`) finds `.fg` and `.vi` files and passes them to `lang_sema::check_program`, which never looks at extensions. The standard library comes from `lang_sema::stdlib`.
- The dialect switch lands with the first Fang-only syntax, the markup f-strings (P2.1). The Fang `stdlib/` skeleton (P0.4) moves with it.

### F17: Tasks run to completion until suspension inference lands (2026-11-29, Phase 1; superseded by F18)
- Until P1.9, `spawn` runs the task's function immediately and keeps its result, and channels are plain queues.
- Programs whose tasks must interleave (a receive that waits for a later send) panic with a message saying so. Three Viper programs are excluded for this reason (`tests/shared/EXCLUDED.md`).

### F18: How suspension inference works (2026-11-29, P1.9)
- **Which functions are `async`.** A function is emitted `async function` when it can reach a waiting operation:
  - `join` or `join_timeout`
  - a channel `send` or `recv`, or `for x in channel`
  - `mutex.lock()`
  - an extern in the waiting list: today only `lrt_time_sleep`
  - a direct call, iterator `next`, or `with` exit that suspends

  Its call sites `await` it. A program with no tasks has no `async` or `await`, which a test checks.
- **Calls through values and traits.** Calls through function values aren't traced to their targets: if any function used as a value suspends, every such call `await`s, and those calling functions become `async`. Calls through trait objects `await` when any implementation of that method suspends.
- **Tasks and channels.** A task is a promise, started on the next microtask turn, so `spawn` returns at once and tasks interleave at their waits.
  - A task panic prints `panic in task N: …` and ends only that task. Joining it panics, as in Viper.
  - Channels and mutexes keep queues of waiting promises. An unbuffered channel (capacity 0) makes a send wait for its receiver.
  - When `main` is still waiting and Node has nothing left to run, the program panics with a deadlock message and exits with status 101.
- **Not covered.** A sort key, or a user `Display`/`Eq`/`Ord` method, that suspends: the runtime calls these synchronously. Viper programs rarely do this. Fixing it needs async versions of those runtime helpers.

### F19: JSON follows Viper's codec, except for inexact integers (2026-11-29, P1.10)
- **Ported from Viper.** The encoder and the streaming decoder in `runtime/src/rt.js` are ported from Viper's `lang_rt/src/json.rs` and `lang_codegen/src/json.rs`: the same compact output, strict RFC 8259 reading, and error messages and paths word for word. They cover:
  - `@json(name=...)` and `@json(strict)`
  - field defaults and optional fields
  - tagged enums, with all-fieldless enums written as plain strings
  - sets as arrays
  - `JsonString` types
  - `json.Value`
- **Typed decoding.** Decoding an integer outside ±(2^53 − 1) into an `int` field is a decode error naming the limit, instead of rounding silently. IDs that size should be strings in the API.
- **`json.Value`.** `json.parse` keeps such an integer as the nearest `Float`, so parsing arbitrary JSON still works.
- **JSONTestSuite** (commit `1ef36fa`) gives the same result as Viper: 95/95 `y_` accepted, 188/188 `n_` rejected, and 6 of 35 `i_` accepted. `tests/conformance/README.md` says how to run it.

### F20: Standard library modules in the browser (2026-11-29, Phase 1 close)
These are the `@extern` functions of Viper's `re`, `bytes`, `uuid`, `log`, `datetime` and `time` modules, ported in `runtime/src/rt.js`. Viper's own `.lang` sources are reused unchanged.
- **`re`.** Patterns are translated from Viper's (Rust's) syntax to a JS `RegExp` with the `u` flag:
  - `(?P<name>…)` becomes `(?<name>…)`; `\d` and `\w` stay Unicode-aware; `(?i)`-style flags work at the start
  - look-around and backreferences stay errors, as in Viper
  - positions are UTF-8 byte offsets

  **Difference:** Viper guarantees linear-time matching, which makes patterns from users safe. A JS `RegExp` backtracks, so a hostile pattern can take exponential time. The spec says so: don't compile patterns from users in the browser.
- **`bytes`.** Data kept in a `str` may be invalid UTF-8. A byte that isn't part of valid UTF-8 is held as the lone code unit U+DC80 + byte, like Python's "surrogateescape". `len`, slicing, equality and `decode()` treat it as one byte.
- **`datetime`.**
  - Calendar maths, the RFC 3339, date and duration parsers, and the formatter are ported, with Viper's messages word for word.
  - Time zones come from the browser's `Intl` data instead of TZif files, so `TZDIR` has no effect. Where `Intl` has no abbreviation, the numeric form a TZif file uses (`+1030`) is given.
  - Viper's `dates_and_times.vi` (214 lines, run with `TZ=Europe/London`) matches exactly.
- **`uuid`.** v4 and v7 (same counter scheme as Viper) use `crypto.getRandomValues`; parse error messages match.
- **`log`.** Same line format, levels and JSON mode as Viper, written to standard error (the console in a browser). The level comes from `FANG_LOG`. Request and trace ids don't apply in the browser.
- **Task stack overflow.** As in Viper, it ends the whole program with status 101. The message doesn't name a stack-size variable, since JS tasks share one stack.

### F21: `Html` instead of a separate `Node` type (2026-11-29, Phase 2)
- The spec had a `Node` trait for "anything renderable". The type that markup and components produce is now just `Html`: a trait in the Fang prelude, which `StaticHtml` implements. Children are `children: list[Html]`.
- **Why:**
  - Viper doesn't let a program redefine a prelude name, and programs often define their own `Node` (linked lists, trees). Three of Viper's shared test programs broke.
  - `Node` added nothing over `Html`: text goes into holes through `Display` either way.
- `StaticHtml` may contain only text and other `StaticHtml`. A value or component of type `Html` inside it is `F0302`, since it may not be static.
- A component that takes children therefore returns `Html`, as the spec's `Card` already did.

### F22: How markup f-strings are built (2026-11-29, Phase 2)
- **Upstream.** In the Viper repo (branch `fang-dialect`, commit `06ad2a7`, pushed to GitHub and pinned in `Cargo.toml`), `lang_sema::Dialect::Fang` appends `prelude_fang.lang` (`Html`, `StaticHtml`, `unsafe_html` and the `__h_` builder functions) and turns on markup f-strings. Viper's checking is unchanged: its front-end tests pass, and all 85 `tests/ui` goldens give the same diagnostics through the changed checker. Viper's end-to-end suite wasn't run, because this machine lacks LLVM 19's development files.
- **Markup is rewritten, not added to HIR.** An f-string expected as `StaticHtml` or `Html` is parsed (`lang_syntax::markup`) and rewritten into ordinary calls: `__h_el(tag, [name, value, ...], [children])`, `__h_text(...)`, `__h_frag(...)`. A component tag becomes `Card(prop=..., children=[...])`. The rewritten code is checked as usual, so props get normal argument checks. HIR, Viper's code generator and Fang's code generator are untouched; the runtime implements the `__h_` functions.
- **Holes.** Each hole's type, learnt by checking it quietly first, decides how it goes in: text, markup, or a list or option of either. F-strings inside a hole's lists, comprehensions or conditionals are markup too.
- **Escaping and rendering.** The runtime builds a small tree and escapes text and attribute values when rendering. A URL attribute from a hole is sanitised: `javascript:`, `vbscript:` and non-image `data:` URLs become `about:blank`. Boolean attributes are present or omitted; their text representation follows browser serialization (F24).
- **Not yet built:**
  - per-element attribute checking (P2.2 data); only element names are checked
  - `W0901`
  - the `dom.*` element structs (P2.6)
  - DOM rendering tests (P2.5). The DOM code exists (`rt_h_dom`, `mount` in a browser) but hasn't been run; it needs a DOM in tests (happy-dom or a browser), which means a download.
- **Merging into Viper's `main`** is the Viper maintainer's call. Until then, Fang pins the branch commit, and later upstream tasks go on the same branch.

### F23: How components update the page (2026-11-29, Phase 3)
- **Signals behind fields (P3.3).** In a program with a component of its own, every struct class keeps field `i` in `this.$i` behind a getter and setter. Reading a field inside an effect records it as a dependency, and writing a different value notifies the readers. A list or dict read through a field is tracked too, and the runtime's list and dict helpers (`append`, `pop`, item assignment, `del`, ...) notify the readers of its items. This is the "compile struct classes with accessors" option, applied to every struct of such a program rather than only those reachable from state: no whole-program reachability analysis, and programs without components keep plain classes. Whether to narrow it is for the P3.9 benchmark to show.
- **The reactive core (P3.1)** is push-pull with three states (clean, check, dirty), like Reactively and SolidJS 2: glitch-free and lazy. Its API is shaped like the TC39 Signals proposal's. Effects run when the outermost batch ends; handlers, mounting and every effect run in a batch.
- **Holes and attributes are thunks.** The checker wraps every hole or attribute value that is not a literal, a name, a lambda, or an operator or f-string of those in `lambda: ...` (`__h_dyn`, `__h_attr`, `__h_class`, `__h_style`). The runtime runs each one in its own effect bound to one text node, attribute or subtree.
- **The P3.4 fallback is in use.** There is no static analysis over `render`: `render` itself runs in an effect. Its direct reads (a local computed from a field, a `match` on a field) are its dependencies; when one changes, `render` runs again and the new description is patched against the mounted one. Elements of the same tag are kept and their attributes updated, components of the same type are kept and their props written, and keyed lists are reconciled. So switching a branch unmounts only the old branch's subtree, and focus and child state survive.
- **Markup builds descriptions, not templates (deviates from P2.5).** Markup produces a small tree of descriptors which the runtime turns into DOM nodes once (`rt_b_make`) and then updates in place; there is no `<template>` cloning. Cloning could still be added as an optimisation if the benchmark asks for it.
- **Closures in markup copy what they capture.** A lambda passed to a markup builder (a handler, a hole) captures the values of its variables when the markup is made, not the variables (`rt_cl`), so a handler made in a loop sees its own item. The function and the captured values are kept, so a re-run of `render` can tell that a hole is unchanged and skip it.
- **Events** are delegated to `mount`'s container, one listener per event type; events that don't bubble are attached to their element. A handler's writes are batched. `submit` calls `preventDefault` unless the handler takes the event.
- **Lists.** A comprehension in a hole becomes a list block; with `key=` on each item's top element it is reconciled by key, moving nodes along a longest increasing subsequence; without keys, by position.
- **Render purity (F0303, F0304)** is checked in `fang_codegen_js::purity` after type checking, on the HIR, reusing the suspension analysis. Writes are followed with a small alias analysis (see that file). Handlers and the setters of `bind:` and `ref=` are excluded.

### F24: HTML data and output escaping (2026-11-29, P2.2)
- **The element, attribute and event tables come from the HTML Living Standard's indices,** hand-encoded in Viper's `crates/lang_sema/src/check/html_data.txt`, not from MDN's browser-compat-data: one small text file, no npm package in the compiler, and the standard is what browsers converge on. `scripts/check-html-data.mjs` checks every element and attribute against Chromium.
- **Byte-for-byte browser parity (confirmed 2026-11-30).** Text escapes `&`, `<`, `>` and U+00A0. Attribute values are always double-quoted and also escape `"`. Present boolean attributes serialize with empty values (`checked=""`). The Chromium corpus comparison, not just equivalence after parsing, checks these rules.

### F25: DOM tests run in the installed Chromium (2026-11-29, P2.5)
- `tests/dom/run.mjs` drives headless Chromium over the DevTools protocol with Node 22's built-in `WebSocket`. No Playwright, Puppeteer, jsdom or happy-dom: nothing to download or pin, and the tests see a real browser's DOM. `cargo test` runs them when `chromium` (or `CHROMIUM`) is available and skips them with a message otherwise.

### F26: Two Fang-only relaxations in the shared checker (2026-11-29, Phase 3)
- In the Fang dialect, a function value returning nothing binds a generic result type to `None` (so `on:click={lambda: self.save()}` infers `__h_on0[None]`), and a conditional's branches may convert to a trait object (`banner: Html? = f"<p>..</p>" if c else None`). Both are behind `Dialect::Fang` to keep Viper unchanged, though both look like fixes Viper could take.
- `lang_syntax::lex_with_lambda_holes` lets an f-string hole start with `lambda` without parentheses. Fang's loader lexes with it; Viper's lexer is unchanged.

### F27: Phase 3 behaviour the spec left open (2026-11-29, Phase 3)
- **`Err("text")` is an `Error` in Fang.** The spec writes it throughout, and Viper asks for a type implementing `Error`. In the Fang dialect a `str` given to `Err` where the error type is `Error` becomes the prelude's `__TextError`, whose `message()` is the text.
- **A `str` used as `Html` is a text node**, as in a markup hole, so the struct form takes text children (`Li(children=[text])`).
- **Fields do not narrow** (Viper's D37). The spec's lifecycle example now copies `self.box` to a local before checking it. Narrowing `self.field` in Fang would reverse D37; it is left for the user to decide.
- **The app root is a boundary.** A panic no `ErrorBoundary` catches replaces the app with `<p role="alert" class="fang-panic">Something went wrong.</p>`. Every caught panic is logged as `main` would print it.
- **Refs** are set before `mount`, still set in `unmount`, and `None` once the element is gone.
- **Moves keep focus:** keyed moves use `moveBefore` where the browser has it, and otherwise focus the moved element again.
- **`fang.dom` is generated** by `scripts/gen-dom.mjs` from the compiler's HTML data. `<html>` is `HtmlElement`, since `Html` is the trait.

### F28: What the output file contains (2026-11-29, P3.9)
- **Only what the program reaches.** `fang_codegen_js::shake` drops the runtime's and the program's top-level declarations that the entry can't reach, working on lines (the runtime is written so that this is safe; see that file). An optional part of the runtime (boundaries, typed handlers, bindings, `Result` mains) is reachable only through the extern or argument that uses it. `FANG_NO_SHAKE=1` keeps everything.
- **Release builds are minified by the compiler:** no comments, blank lines or indentation, and short top-level names (`$a`, `$b`, ...). Locals keep their names. This is what `fang build` gives until it drives Vite (F12, Phase 7), which may minify further.
- **The output runs inside a function** (`(() => { ... })();`), so it declares no globals on the page.
- **Structs with more than 8 fields** get their tracked accessors from the runtime (`rt_fields`) when the program loads, instead of written out; the `fang.dom` element structs have 30 to 70 fields each.
- **Size.** P3.9's target is for the runtime part: TodoMVC's runtime is 9.6 KB gzipped, and the whole file 15.0 KB. A counter's whole file is 7.7 KB, inside F4's 10 KB budget (`docs/performance.md`).

### F29: HTTP responses and transport errors (P4.1)
- Match Viper's raw client. A completed response, including 404 or 500, is `Ok(http.ClientResponse)`. `?` propagates transport failures, not status codes. A caller can still read an unsuccessful response's headers and body. This supersedes P4.1's original non-2xx rule.
- Status-to-error conversion belongs in higher-level API helpers (including the planned generated clients), not the transport. No change to native Viper.

### F30: Resources and stores (P4.2, P4.3)
- `Resource`, `ResourceState`, `Store`, `provide` and `use` are ordinary generic code in `stdlib/fang.lang`, imported from `fang`, over a few runtime externs. No front-end change.
- **Loaders that read fields.** The spec wrote `Resource(lambda: api.note(self.id))` as a field default, but defaults cannot name `self` (Viper's rule). Such a resource is `Resource()` and gets its loader in `mount` with `start(load)`. Allowing `self` in component defaults would be an upstream change, left for the user to decide.
- **Dependencies** are what the loader reads before it first waits. A resource is started by the first mounted component that has it as a field, and stopped when the last such component goes.
- **One owner chain.** Components, providers and error boundaries form a single chain at run time (`RT_BOUNDARY`). In a program that calls `use`, waits restore the chain, so `use` means the same before and after one.
- **`use` in the purity check.** What `use[T]()` gives is state, so writing it in `render` is F0304. Closures in markup have their own locals in the alias analysis; sharing them with `render` gave false F0304s.
- A mock handler (`http.mock`) answers on a later microtask. Its panics are not turned into `ClientError`.

### F31: Styles (P4.7)
- **lightningcss `=1.0.0-alpha.71`**, without its default features and with `visitor`, parses, checks and minifies CSS inside the compiler. `parcel_selectors` is pinned to `=0.28.2` beside it: 0.28.3 takes another `cssparser`, and lightningcss does not compile with it. Heavyweight, but a CSS parser is needed and P4.7 names this one.
- **Scoping is a class**, `s-` and six hex digits of a hash of the file's name and CSS. It is added to every element that the file's markup makes, and to each selector's last compound that is not in `:global`. Only the last: the file's markup owns the element being styled, and what is around it may come from elsewhere.
- Elements of other files' components and of the struct form get no scope class; `:global` reaches them.
- **Files.** CSS of a file that exactly one route chunk uses goes with that chunk; everything else, and imported stylesheets, in the main `.css`. `@import` is an error (F0102), since the imported file would not be checked or bundled.
- `fang run` and `--emit=js` give one JS file and no CSS.
- **Upstream:** Viper's front end gained `css` literals, `import "./x.css"` and `@route`, in the Fang dialect only; the user approved the change on 2026-11-30.

### F32: Router and route chunks (P4.4, P4.5; refines F12 and F14)
- **Checking.** A route's fields bind as `@http` parameters do, by the same code (`path_binding`, `query_binding` in Viper's `check/http.rs`). A public field that a URL cannot give is state, provided it has a default.
- **`Link` is imported** from `fang.router`, like any component. The spec had it in scope everywhere.
- **Layouts** are found by the compiler: a routed component whose `render`, followed through the functions and components it uses, calls `router.outlet()`.
- **The same page at another address is not remounted;** its address-bound fields are written. Remounting would lose state, and fields are signals already.
- **Chunks.** F14's one file becomes one file and a chunk for each routed component, written by the compiler next to it and loaded with `import()`. A chunk holds what only that route reaches. Anything two routes share, and everything of the runtime, is in the main file. Vite (F12, Phase 7) is not needed for this.
- **Tree shaking** leaves the router out of programs that do not import it (F28's budget).
- **False W0004s.** The shared checker does not count component tags, or modules imported only for their routes, as uses of an import. Fang's CLI drops those warnings.

### F33: OpenAPI clients (P5.2)
- **`serde_json =1.0.145`**, with `preserve_order`, reads the documents. YAML documents are not read; every backend in the spec also serves JSON.
- **URLs are fetched by Node**, which `run` needs anyway, so the compiler has no HTTP or TLS stack of its own. `--watch` asks again each second.
- **The generator** is `crates/fang_openapi`: text in, text and warnings out. Generated code is small because what it shares is in `stdlib/fang/api.lang`.
- **Discriminators.** `@derive(Json)` writes an enum's variant name in a member `type`. A `oneOf` like that is such an enum. Another discriminator cannot be (no attribute names the member or the variants), so the value stays `json.Value`, with a generated enum and conversions beside it.
- **Missing is not null.** A derived encoder writes `None` as `null`, which an API may refuse. The call names the members to leave out. Only the top level of a body is handled.
- **`http.Error`** has the status, and 0 when there was no usable answer. `http.ClientError` stays what `http.get` and `fetch` give (F29).
- `multipart` and form bodies, and cookie parameters, are out: warned about, and left out.

### F34: `dist/` and its manifest (P5.3)
- **The compiler writes `dist/`**, as it writes chunks (F32); Vite (F12, Phase 7) may take this over, keeping the manifest's shape. Without `fang.toml` (Phase 7), the entry is `src/main.fg` and the page shell `index.html`, both in the current folder.
- **Manifest.** `{entry: {js, css: [], preload: []}}`, with paths under `dist/`. `preload` is the files of the entry's routes, styles included. Helpers print it only when asked: fetching every route ahead would undo the splitting.
- **Names** have eight hex digits of an FNV-1a hash of the file's final text, so a file is named after what it loads too. The hash is for caching, not integrity.
- **Old files** are deleted if the previous manifest lists them, and only plain names directly in `dist/assets/`.
- **`serde_json`** (F33) writes the manifest.
- **Helpers** have no shared code, as they have no shared language. They share a manifest and the expected tags in `integrations/testdata`. Go's is a value with a method, `dist.Assets(entry)`, since a package-level function would need global state.

### F35: How JavaScript declarations work (P6.1, P6.2)
- **In the front end** an `@extern` struct's body-less methods become an ordinary `impl` whose functions carry the JavaScript name, so calls, traits and diagnostics need nothing new. HIR has `extern_js` on functions and structs, and `json_named` on fields (a name given with `@json(name=...)` is not camel-cased, even when it equals the field's). All of it is in the Fang dialect only; the user approved the change on 2026-11-30.
- **Conversion tables.** Each type that crosses gets a table (`runtime/src/extern.js` describes them), which shaking drops when no reachable declaration uses it. Programs without declarations do not grow.
- **Values are copied,** except functions, `@extern` structs and elements. A proxy that shares them would make JavaScript's writes part of reactivity.
- **`None` is `undefined`** towards JavaScript, since optional parameters and properties mean that.
- **Namespace imports** (`import * as js$0$ from "pkg"`): an `@extern` struct can name a type that is not a value, for which a named import would fail. Output with declarations is an ES module.
- **Exceptions.** A panic of the program inside a callback goes through JavaScript and is not turned into `Err`.
- **Checks** are on what JavaScript gives: results, and the arguments of callbacks. `int` needs a safe integer. An `@extern` struct needs `instanceof` if the module exports that class.
- **Not supported:** functions that return promises, and browser globals that no module exports. The spec has no syntax for either.

### F36: npm packages and Vite (P6.3; refines F12 and F34)
- **Vite `6.4.3`** is added to the project's `devDependencies`, pinned by the compiler; it is not a dependency of the compiler. 6.x is the last that runs on every Node.js 20.
- **Vite runs only for programs with JavaScript declarations.** Others are written by the compiler alone, as in F34, without Node.js. The compiler stages its output in `node_modules/`, a script there bundles it without a config file, and the compiler writes `dist/`. Phase 7's plugin can use the same step.
- **Manifest.** As in F34, with names by Rollup (hexadecimal hashes too). `css` starts with the packages' style sheet, so the program's styles win. `files` lists anything that is neither code nor styles, so the next build can delete it.
- **`package.json`** gets `[npm]` into `dependencies`. The member `//npm` lists those names, so that a package removed from `[npm]` is removed there and the user's own entries stay. npm reads the file as usual. Installing happens again when `package.json` or the lock file changed.
- **Packages' install scripts do not run** (`--ignore-scripts`): they can do anything, and bundling needs none. A package that must build native code is for servers.
- **`toml =0.9.8`** reads the project file. `chart.js = "4.4.1"` is a dotted key to TOML; nested tables are joined again.
- **`FANG_NPM`** names npm, as `FANG_NODE` names Node.js.
- **The Playwright test** of P6.3 is `tests/dom/npm/`, run by the DOM runner in Chromium as the others are.

### F37: `bind` (P6.4)
- **The script** is `tools/bind/bind.mjs`, inside the compiler. **TypeScript `5.9.3`** reads the types. It, and an `@types` package where needed, are installed with `--no-save`: tools, not the project's packages. The script only reads `.d.ts` files; no package code runs.
- **What is drafted.** Interfaces with only properties are structs; classes, and interfaces with methods, are `@extern` structs. Members of `export =` are `default.name`, since Node.js gives CommonJS packages no other reliable name. The first overload that can be declared is taken, and of a union in an argument the first member; a union in a result is left out. A function that gives a promise is declared without a result.
- **Edits needed** for canvas-confetti 1.9.4 and dayjs 1.11.18: none to compile, which `crates/fang_cli/tests/bind.rs` checks. To use more of them, by hand:
  - canvas-confetti: `particle_count: int?` and `ticks: int?`; `shapes: list[str]?` for the named shapes; `create`, whose result is a function with members, as an `@extern` struct with the methods wanted.
  - dayjs: `int` results of `year()`, `month()` and the like; their setters as `def set_year(self, value: int) -> Dayjs` with `@extern(name="year")`; `dayjs` from a number as a second `def`.

### F38: the compiler's own JavaScript tools, and `test` (P7.7)

- Packages that only the compiler's commands use are not a project's dependencies. `tools.rs` installs each, pinned, with `npm install --ignore-scripts` in a folder named after it in the user's cache (`FANG_CACHE`, else the platform's cache folder). Pinned: `happy-dom` 20.14.6 and `playwright-core` 1.65.1, which drives an installed Chromium and downloads none.
- A file's tests are one program. The entry is generated source added to the end of the file, because names are looked up by the file they are written in; places in it, and in the standard library, are left out of what is printed. Each test is a task: a panic ends only that test.
- The `assert`s of a `@test` function's own body are rewritten before checking: wait until nothing can happen without time passing, and say what was found. Helpers' asserts and nested functions' are left alone.
- `fang.testing`'s part of the runtime is added only to programs that use it.
- Programs that do not use `fang.testing` run in plain Node.

### F39: `fmt` (P7.6)

- `fmt.rs` is a copy of Viper's, because Viper's is in its compiler's binary, which needs LLVM. Fang's copy adds `css` literals and the markup pass. A change to Viper's style is copied by hand.
- Types are not known when formatting, and the whitespace of a `str` is its value. So only an f-string in a place that takes markup is laid out: after `return` in a function whose result mentions `Html` or `StaticHtml`, and as the first argument of `mount` or `render`. Other f-strings are left as written, and so is code in holes, except for its indentation.
- The line width for markup is 100. Code lines are not wrapped, as in Viper.
- Besides Viper's check that the tokens are the same, the parsed markup of each f-string and its holes' code must be the same.

### F40: `dev`, `compile --json` and `vite-plugin-fang` (P7.2, P5.4; refines F12 and F36)

- `fang dev` is Vite 6.4.3 from the compiler's cache (F38) with the plugin in this repository, which is inside the compiler; on Unix, Node.js takes the place of the compiler's process. The user has no Vite settings, and a project without `[npm]` has no `node_modules/`.
- **`fang build` stays as in F34 and F36:** it runs Vite only for programs that use JavaScript modules, and then without the plugin. Its splitting by route and its manifest are the compiler's own, so the plugin would add nothing but Node.js.
- `fang compile --json` has `js`, `css`, `map`, `modules`, `dependencies` and `diagnostics`. It succeeds when there are errors in the program, and lists the dependencies then too, so that tools know what to watch. `--hot`, `--debug` and `--release` choose the code; `--runtime` prints the module that `--hot` code imports.
- **Source maps** map lines: each generated line to the start of the statement it comes from. Statements carry their place in a comment line until after shaking. Only debug code has them, and the standard library and generated code are left unmapped.
- The proxy does not change `Host`, so that a backend that compares it with `Origin` accepts the browser's requests.
- In the JavaScript that the plugin compares, positions (`file:line:col`) do not count. After an edit that only moves code, a panic in the page may report the old line.

### F41: hot replacement (P7.3)

- **In dev the runtime is a module of its own** that stays loaded; the program's module accepts its own updates and runs again whole. There is no shaking and there are no chunks. `runtime/src/hot.js` is only in this runtime: builds do not grow.
- **Identity is by key.** Type descriptors, vtables and struct classes are looked up by the type's name with its fields' names and types, recursively, and are filled again by the new code. The runtime already compares a component's vtable when it updates, so a component with the same fields gets the new methods, and one with other fields is a new type to its parent.
- **`main` runs again** when its own code changed, when a struct or enum that is not a component changed (values of it may be anywhere), or when a boundary shows its fallback.
- **Scope classes** are named after the file only, so that a changed style does not change the code.
- Components are kept where they are in the tree, but whatever captured old functions keeps them: a `Resource`'s loader, and a callback that was stored in a field.

### F42: the language server (P7.4)

- `lsp.rs` is copied from Viper's `lang_cli` and adapted: its types are private to Viper's command. It calls `lang_sema::analyze_in` with the Fang dialect, and `lang_sema::html_names` for elements, attributes, events and bindings, so that completion offers what the checker accepts.
- **What the compiler checks after the types** (`render`'s rules, links, styles) is reported too, for a document that has `main`.
- Places in markup are found in the text, not in the syntax tree (`lsp_markup.rs`): what is being typed seldom parses.
- A method that is not called has no definition in the index. It is found by its receiver's type and name.

### F43: editor support (P7.5)

- **VS Code** has a TextMate grammar derived from Viper's, with markup's tags, directives and holes written out instead of including VS Code's HTML grammar: that grammar does not know where an f-string or a hole ends. The language client is `vscode-languageclient` 9.0.1.
- **Zed** uses Viper's Tree-sitter grammar unchanged, with HTML and CSS injected by queries. So there is no upstream grammar change.
- The Zed extension names its command after its language server's id in `extension.toml` (F1).

### F44: rendering on the server (P5.6)

- **No DOM in Node.** The SSR module is the program with `runtime/src/ssr.js`: rendering to text, which the runtime already did, with resources loaded first. The program's `main` runs again with the data until no component asks for more. Renders run one at a time, because the runtime's state is global.
- **`dist-server/` is beside `dist/`**, which backends serve whole. Besides the plan's `render` it has `page`, which puts the markup in `index.html`.
- **Data crosses as JSON by type descriptors**, keyed by the component's path in the tree. What has no wire form stays loading on both sides.
- **Requests go to `api` and nowhere else on the URL's word.** Only the path and query of `url` are read, so a `Host` header or `//evil` cannot send the server's requests elsewhere. Cookies are not forwarded.
- **Islands are per page** (the user's choice): a page with nothing interactive has no script, and any other loads the app, which attaches to all of it. There is no partial hydration.
- **Attaching replaces what makes nodes** (`rt_b_make`) while the first render walks the nodes that are there. `hydrate.js` is only in builds with `--ssr` or a prerendered route: other builds do not grow. A mismatch is not repaired; the page is made again.
- **`--emit-viper` needs no change to Viper.** Functions are copied as source text, and markup f-strings are rewritten as string concatenation with the hole types that the checker found. Each module carries its own `StaticHtml` and escaping. It handles one file: other `.fg` modules, generic markup and `Html` are refused (F0302).
- **An f-string that is an attribute's value is text in the emitted code**, with the URL filter. The shared checker takes it as markup; see the handoff log.

### F45: safety and accessibility lints (P8.1, P8.3)

- **W0904–W0908 are Fang's own code** (`fang_codegen_js::check_markup`), over the checked program. The codes are reserved in the shared registry; nothing else upstream knows of them.
- **W0904 covers more than `unsafe_html`:** every place where escaping does not make text safe. They are warnings because writing them is sometimes meant.
- **The address filter is the code generator's**, so that it does not depend on the type that the checker gave a hole. The front end's own filter stays, and is not applied twice.
- **Lints see one function's markup**, with the lambdas and nested functions in it. A control given to a component is not checked for a label, because the component may be one.
- **No way to switch a lint off.** `role="presentation"` and `alt=""` say what is meant in the markup itself.
- **The compiler runs in a thread with a 512 MiB stack** (address space, not memory), and CSS nests at most 100 deep.
- **`fuzz/` is a workspace of its own**, with `libfuzzer-sys` 0.4.13, because it needs a nightly compiler.

### F46: budgets, documentation tests and the release (P8.2, P8.4 to P8.6)

- **Budgets in CI** (`bench/budgets.mjs`, the `budgets` job): the shipped runtime of `tests/dom/counter.fg` at most 7,500 bytes of gzip and of TodoMVC 10,000 (F4, F28), no router, store, resource or request code in either, and `examples/notes` compiled in at most 100 ms by a release build. Sizes are measured with the `gzip` command, whose output does not change between Node versions.
- **The keyed benchmark runs nightly**, not on every push: it takes about half an hour. `bench/keyed.mjs` fails when an operation takes more than 1.5 times as long as Solid's, and measures such an operation once more first, since shared runners are noisy.
- **Documentation is tested** (`crates/fang_cli/tests/docs.rs`). Spec blocks are checked in a context file from `tests/spec/` (`data-in`), must fail with the code they show (`data-error`), or are marked `data-fragment` with the reason. The guides' programs are run and their output compared; what they quote from the examples must be in those files.
- **One binary, for Linux on x86-64**, linked statically against musl, from GitHub's releases with a SHA-256 file. Other systems are left out until there is a machine to test them on: the plan adds them only where they work. `scripts/install.sh` puts it in `~/.local/bin`; `FANG_VERSION` and `FANG_BIN` change what and where.
- **A release is a tag `v<version>`** that matches `Cargo.toml`. `.github/workflows/release.yml` installs the build on two bare containers (Debian with Node 20, Alpine with Node 22), as the spec's "Installing" says, and builds `examples/notes`, before it publishes. A push to `main` that changes `Cargo.toml` runs the same check without publishing.
- **Spec v1 is frozen** for 1.x: it changes only where it is wrong, and releases may add to it.
- **The weekly Viper job** (`viper-main.yml`) merges Viper's `main` into the pinned revision rather than building `main` itself, which lacks the Fang dialect.

### F47: `build --static`, a page without a server

Asked for by the user after 1.0. The spec's "Serving the build" has the behaviour. It is an addition, which spec v1 allows.

- **One ordinary script**, because browsers load modules only from a server: `<script defer>`, with addresses relative to the page. A module is strict and UTF-8 whatever the page says, so the script says `"use strict"`, its tag has `charset`, and a style sheet that is not ASCII starts with `@charset`.
- **Release or debug**, as without `--static`. The code is the same; Vite bundles packages as one `iife`.
- **Routes are an error** rather than hash addresses or a script with every page in it. A router without a server would be a second way for addresses to work, and the routes' chunks and prerendered pages are what `--static` cannot have.
- **Tested in Chromium from `file://`**: `STATIC=debug` and `STATIC=release` run the browser tests that way, on a page that names no encoding, in a folder with a space in its name.
