# Fang implementation plan

The multi-phase plan for building the Fang compiler, runtime and tooling. It is written so that any agent can pick up the next phase and execute it without the conversation that produced it.

- **What Fang is:** a statically typed, Python-syntax frontend language that compiles to HTML, CSS and JavaScript. It shares Viper's syntax, type system and front-end crates.
- **How Fang behaves:** [`docs/spec/index.html`](../spec/index.html), the source of truth (F11).
- **Why things are the way they are:** [decisions.md](decisions.md).
- **Background research:** [../research/2026-11-29-initial-research.md](../research/2026-11-29-initial-research.md). It is historical; where it conflicts with the decisions, the decisions win (for example, `.fg` not `.fang`, and no React migration).
- **Viper compiler:** [SammyThorne/new_language](https://github.com/SammyThorne/new_language). Planned against commit `7341c57` (Viper 1.1.0).

## Status

Update this table when you start or finish a phase. A phase may start only when every phase in its "Needs" column is `done`.

| Phase | Title | Needs | Size | Status |
|---|---|---|---|---|
| [0](phase-0-foundations.md) | Foundations: workspace, shared front end, test harness | — | S | done (P0.2 on Viper's `fang-dialect` branch, F22) |
| [1](phase-1-core-to-js.md) | Core language to JavaScript (no DOM) | 0 | L | done (see the handoff log, 2026-11-29) |
| [2](phase-2-markup.md) | Markup f-strings and static rendering | 1 | M | done (`a21cd7e`, upstream pin `79c1dff`) |
| [3](phase-3-reactivity.md) | Components and fine-grained reactivity | 2 | L | done (`79c1dff`) |
| [4](phase-4-app-layer.md) | Routing, data, shared state, forms, styles | 3 | M | done (`d198bcd`, upstream pin `a1eaa93`) |
| [5](phase-5-backends.md) | Backend interop and server rendering | 4 | M | done (`dd0bfa2`, CI fixed in `7117c91`; upstream pin `eed49bd`) |
| [6](phase-6-js-interop.md) | Calling JavaScript libraries | 1 (3 for DOM-typed externs) | S | done (`f9f4937`; upstream pin `7cfdd28`) |
| [7](phase-7-tooling.md) | Dev server, LSP, formatter, test runner | 2 (parts need 3/4) | M | done (`9316066`; upstream pin `e2213f6`) |
| [8](phase-8-release.md) | Hardening and 1.0 | 4, 5, 6, 7 | M | done (`375f004`, tagged `v1.0.0`) |

Status values: `not started`, `in progress (<agent/session>, <date>)`, `blocked (<reason>)`, `done (<commit>)`.

Sizes are relative: S ≈ 1–2 weeks, M ≈ 3–6 weeks, L ≈ 6–10 weeks of focused work.

```
0 ──► 1 ──► 2 ──► 3 ──► 4 ──► 5 ──► 8
       │     │                     ▲
       │     └──► 7 (grows with 3, 4)
       └──► 6 ─────────────────────┘
```

Phases 6 and 7 can run in parallel with 3–5, in separate sessions, provided they touch different crates (see "Parallel work" in [AGENTS.md](../../AGENTS.md)).

## How to execute a phase

1. Read [AGENTS.md](../../AGENTS.md), [decisions.md](decisions.md), and the phase file from top to bottom.
2. Check the "Needs" column above. If a needed phase isn't `done`, stop and report it.
3. Set the phase's status to `in progress (...)` and commit that one-line change.
4. Work through the phase's tasks in order. Task ids look like `P3.4`. Some tasks are marked **[upstream]**: they change the Viper repository, so follow "Upstream changes" in AGENTS.md.
5. A task is done when its acceptance line holds and its tests are committed. Commit at least once per task, starting the message with the task id (`P3.4: keyed list reconciliation`).
6. When every exit criterion in the phase file is checked:
   - update the spec page for any behaviour you added or changed
   - set the status to `done (<commit>)`
   - add an entry to the handoff log below
7. If you hit something the plan didn't foresee, don't guess at a big change. Make the smallest choice that keeps the exit criteria reachable, record it as a new decision in [decisions.md](decisions.md), and mention it in the handoff log.

## Handoff log

Newest first. One entry per finished or paused phase: date, phase, final commit, what was done, what deviated from the plan, what the next phase should know.

### 2026-12-08: `build --static`, released as 1.0.1

**Done** (F47, asked for by the user; not in any phase): `fang build --static`, with or without `--release`, writes a `dist/` that opens from disk and from any folder of a site. `STATIC=debug` and `STATIC=release` run the browser tests on such pages, and `cargo test` runs both. `tests/dom/text.fg` is new: text that is not ASCII, in markup and styles.

**Limits:** programs with routes are refused.

**Released** in 1.0.1 (`docs/releases/1.0.1.md`), as the user asked: a small change in behaviour, and an addition to spec v1.

**Open:** the nightly fuzz jobs fail at `cargo install cargo-fuzz@0.13.1 --locked`, so the fuzzers have not run yet. The keyed benchmark passes every night.

**Ideas for later:** sites in a folder for programs with routes (the router takes addresses from `/`), and `--static` for them.

### 2026-12-01: Phase 8 done, and Fang 1.0.0 released

**Done**
- `v1.0.0` tags `375f004`. Its `ci` and `release` runs pass, and the release has the binary, its checksum and `install.sh`. The published installer was run on a development machine: `fang new`, `test` and `build --release`, and the build of `examples/notes`, pass with its binary.
- **P8.5:** `viper-main` has run once, and passes.
- `375f004` makes the release notes' links absolute, because they are also the text of GitHub's release page.

**Open**
- **`nightly.yml` had not run when 1.0.0 was tagged.** The fuzzers and the keyed budget have therefore not run in CI yet; read the result of its first run. The keyed comparison below is still incomplete. The user chose to leave it for later.
- The release was made from a clone that was shallow at `e58a592`. In such a clone, `git pull --rebase` finds no common history and conflicts in whole files; run `git fetch --unshallow` first. (This one is fixed.)

**Ideas for later**
- A page that opens from disk. Done: see the entry above.
- `fang build --help` and the like, which are unknown options. (This said `fang --help`, which works.)

There is no later phase. Work after 1.0 needs a plan, and spec v1 only takes additions and corrections.

### 2026-12-01: Phase 8, all but the tag

**Done**
- **P8.1, P8.3** (`e58a592`, F45): the review is `docs/security.md`. The two URL holes from Phase 5's log are closed in Fang's code generator, which filters every address from a hole whatever its type; no Viper change was needed. Strict-CSP browser tests, both fuzzers nightly, W0904 to W0908 with UI tests, and the examples are clean.
- **P8.2** (F46): `bench/budgets.mjs` in CI's `budgets` job, `bench/keyed.mjs` nightly. Numbers in `docs/performance.md`.
- **P8.4** (F46): `crates/fang_cli/tests/docs.rs` checks all 47 spec blocks (each is checked in its context from `tests/spec/`, must fail with the code it shows, or is marked as a fragment), and runs `docs/guides/`: Fang by example and one guide per backend, which quote their examples' files. The error reference is `docs/errors.md`.
- **P8.5** (F46): `.github/workflows/viper-main.yml`, and the steps in `docs/building.md`. Viper's `main` is already in the pinned `eed49bd`, so the merge it makes is clean.
- **P8.6** (F46): spec v1 with `#status` rewritten, `docs/releases/1.0.0.md`, `scripts/install.sh`, `.github/workflows/release.yml`, and version 1.0.0.

**Deviations and gaps**
- **The keyed comparison is incomplete for 1.0.** Two local runs were stopped part-way; the one that measured both frameworks covered operations 01 to 04 (ratios 1.19, 1.18, 1.03, 1.00). The other five rely on Phase 3's numbers until the nightly job runs. `bench/keyed.mjs` now measures again what the driver stopped before ("Cannot compute stats on empty array" on 08 once).
- **The musl build has not been made locally** (the target is not installed). `release.yml` makes it in CI.
- TodoMVC's runtime is 15 bytes under its 10,000-byte budget.
- `tests/dom/run.mjs` restarts itself with `--experimental-websocket` on Node 20, which the spec supports, so the suite runs there too.

**Next:** push `main`; check that the `budgets`, `release` (build and install) and `viper-main` runs pass; then tag `v1.0.0`, which publishes the release, and mark Phase 8 done.

### 2026-12-01: Phase 5 done

**Done**
- **P5.5** (`64d0177`): the five examples, each with a CI job.
- **P5.6** (F44): prerendering, `--ssr` with attaching, and `--emit-viper`. The notes examples use all three. The browser tests also run on server-rendered pages, with a MutationObserver that counts made nodes.
- Viper `eed49bd` (`fang-dialect`), pushed and pinned: `prerender` on `@route`, and the codes W0904 to W0908 for Phase 8. `make test` passes. `--emit-viper` needed nothing more.
- `style="..."` with `style:prop` rendered to text without a `;` between them. Fixed.

**Deviations**
- `--ssr` writes `dist-server/`, with `page` besides `render`. `--api` is the configured URL. `dist/app.html` is the shell when `/` is prerendered.
- Islands are per page, not per component.
- `StaticHtml` components with children cannot be emitted, because they cannot exist: a tag's children are `Html`.

**Open: security, needs a Viper change and the user's approval**
- An f-string that is an attribute's value, `href={f"{url}"}`, is checked as markup in `lang_sema`'s `check/markup.rs` (`hole_expr`, used for attributes too). It is escaped twice, and is not a `str`, so `__h_url` is not applied: **`javascript:` URLs get through**.
- A `str?` in a URL attribute is not filtered either: `attr_value` applies `__h_url` only to `str`.
- Emitted Viper code is safe in both cases.

**Noticed**
- `fang fmt` refuses a file with a hole such as `{'a"'}` in a line it must break (it would change its meaning) and leaves it alone.

**Next:** Phase 8. P8.1 should start with the two items above.

### 2026-11-30: Phase 7 done, and P5.4

**Done**
- **P7.1** (`3cca40f`), **P7.2, P7.3 and P5.4** (`26dbdab`, F40, F41), **P7.4** (`05b943c`, F42), **P7.6** (`7fc1e9d`, F39), **P7.7** (`d0ab279`, F38), **P7.8** (`5bfb74a`).
- **P7.5** (`9316066`, F43): the extensions. The VS Code one was run in openvscode-server 1.103.1 (`editors/vscode.png`). The TextMate grammar was checked with VS Code's tokenizer library on all 97 `.fg` files, the Zed queries with tree-sitter, and the Zed extension with `cargo check` (native). The Zed one has not been run in Zed.
- Viper `e2213f6` (`fang-dialect`), pushed and pinned: `analyze_in` and `html_names` for `Dialect::Fang`, and the prop's type for f-strings in props (`<Link to={f"..."}>` works). Viper's `make test` passes.
- The spec's sample diagnostics are the compiler's own now.

**Approved by the user, not done:** the codes W0904 to W0908 in Viper's `lang_diag`, for Phase 8's lints.

**Next:** P5.5 needs nothing from Viper. P5.6 does, and needs an explanation and the user's approval first. Phase 8 waits for both phases.

### 2026-11-30: Phase 6 done (`f9f4937`), and P5.1's check

**Build note.** Viper `7cfdd28` (`fang-dialect`) is pushed and pinned. The commits `24c1d4b` to `fa5ce9c` came before the new pin, so they build only with the local override.

**Done**
- **P6.1** (Viper `7cfdd28`, `24c1d4b`): the declarations and F0307. Viper's full `make test` passes.
- **P5.1's F0305** (`24c1d4b`), in the loader, with the import chain.
- **P6.2** (`06ab98b`): conversion and checks (F35). Programs without declarations do not grow: TodoMVC's runtime stays 9,987 bytes gzipped, a counter's whole file 7,307.
- **P6.3** (`8d1fb7e`): `[npm]` and Vite (F36).
- **P6.4** (`f9f4937`): `fang bind` (F37). The drafts for canvas-confetti and dayjs compile with no edit.

All tests pass in a clean copy with a fresh checkout of Viper `7cfdd28`.

**Deviations**
- The Playwright test is `tests/dom/npm/` in the existing Chromium runner (F36). It and `tests/bind.rs` need npm, and a network the first time.
- The spec's chart.js example now names `chart.js/auto`: the plain module has no chart types registered.
- HIR's `FieldDef` gained `json_named` besides `extern_js`, so that an explicit `@json(name="item_count")` is not camel-cased. Fang only.
- A method's receiver had to be added to the parameters of body-less functions in HIR.

**Not supported** (no syntax in the spec)
- Functions that return promises: `bind` declares them without a result.
- Browser globals that no module exports.

**Next**
- Phase 7's Vite plugin can take over `npm_bundle.mjs`.
- As before: P5.5's examples need nothing from Viper, P5.4 goes with `fang dev`, and P5.6 and the nested f-string bug below need the user's approval.

### 2026-11-30: Phases 5 and 6 started — P5.2 and P5.3 done

**Done**
- **P5.2** (`c8557b7`): `fang api import`, with seven real documents and a hand-written one as goldens (F33). Generated clients use `fang.api` and `http.Error`.
- **P5.3** (`2801c76`): `fang build` writes `dist/` with a manifest (F34), and `integrations/` has the Flask, Django, Go and Express helpers with their tests. CI has a job for them; it has not run yet, as nothing is pushed.

**Deviations**
- A `oneOf` with a discriminator is an enum only if the member is `type` and its names match; otherwise it is a `json.Value` with conversions (F33).
- Go's helper is `dist.Assets(entry)`, not a package function (F34).
- A P4.7 bug was fixed on the way: a file's styles could go to a route's chunk although the main file used them, if every element of it there had other classes too.

**Waiting for the user: changes to Viper's shared front end**
- **P6.1**: `@extern(module=, name=, new=)` on functions, body-less methods in structs, and `F0307`. P6.2, P6.3 and what P6.4 generates cannot be accepted without it. Nothing of Phase 6 is implemented.
- **P5.1**: the `F0305` code. The check itself goes in Fang's `loader.rs`, which has the import chain; codes are Viper's (F10).
- **P5.6**, later: `prerender=True` on `@route`, and Viper's own dialect reading `StaticHtml` markup.

**Next, without Viper changes**
- P5.5: the five examples, with the notes frontend on the generated client, `fang build` and one shared browser test. `examples/notes/index.html` has its own tags, so it cannot be a page shell as it is.
- P5.4 goes with Phase 7's `fang dev`.
- P6.4's `.d.ts` reader can be written, but its output will not compile before P6.1.

**Noticed**
- `<Link to={f"..."}>` is refused (E0300, E0003): a nested f-string in a component's attribute is taken as markup. Bind the address to a name first. Probably a front-end bug; not touched.

### 2026-11-30: Phase 4 done

**Done:** `@route` checking, the router and its chunks, styles and the notes example
(F31, F32). The [acceptance evidence](phase-4-app-layer.md#closeout-evidence) maps each
task to its checks. Without a local override, the locked workspace tests, Clippy and 17
runtime tests pass, as do all 24 DOM cases in debug and release. Viper's full `make test`
passed (274 tests).

**Upstream:** Viper's `fang-dialect` has `css` literals, `import "./x.css"` and `@route`
behind the Fang dialect (`a1eaa93`). `@http` routes and `@route` share their parameter
binding; Viper's error goldens and HTTP tests are unchanged. The manifest and lockfile pin
that commit.

**Deviations**
- `Link` is imported from `fang.router` instead of being in scope everywhere.
- The compiler writes route chunks itself; Vite is not involved (F32).

**What the next agent should know**
- **Budget:** TodoMVC's runtime is 9,987 of 10,000 bytes gzipped. Anything added to the
  runtime must be shaken out of programs that don't use it, or something else must shrink.
- **f-strings in `to=`:** an inline f-string given to a component's `str` field
  (`<Link to={f"/notes/{id}"}>`) is `E0300` (typed `Html`), and with the quotes of the
  f-string around it, `E0003`. Use a local. The first looks like a front-end bug that Phase
  5 or 7 should raise with the user; the approved Viper change did not cover it.
- **The checker's W0004** doesn't know component tags (F32); Fang's CLI filters it. A fix
  upstream would let that filter go.
- `fang run` and `--emit=js` give one file, without chunks or CSS. The dev server (P7) needs
  the split output of `fang build -o`.
- `[npm]` in `#modules` belongs to Phase 6 and is marked planned in the spec.

### 2026-11-30: Phase 4 paused — P4.1, P4.2, P4.3 and P4.6 done

**Done:** the browser HTTP client, resources, stores and forms (F29, F30). The
workspace tests, Clippy and 17 runtime tests pass, as do all 21 DOM cases with
`FANG_RELEASE=1`. `signup_check.vi` prints the same on native Viper. A purity bug
that confused closure locals with the enclosing function's, giving a false `F0304`,
is fixed.

**Budget:** TodoMVC's shipped runtime is 9,987 bytes gzipped, against the 10,000 limit
(F28), up from 9,825. Router and style runtime code must be left out of programs that
don't use it.

**Resolved (see the entry above):** the user approved the Viper change. Three things didn't parse or check at the Viper revision pinned then,
and F3 puts them in the shared front end:
- `css"""` literals: `E0100`
- `import "./x.css"`: `E0100`
- `@route`: `E0330`

The parser changes must be behind `Dialect::Fang`. `style:prop` and `style:--var` already
compile.

### 2026-11-30: Phase 4 started — HTTP client contract

P4.1 has a waiting Fetch transport. It returns each exchange's status, headers
and bytes together, including for non-2xx responses, and distinguishes failures
to receive a complete response. The
loopback-server tests in `runtime/test/http.test.js` exercise concurrent requests,
binary data, disconnects and deadlines.

**Resolved (F29):** the public `http` client matches Viper on HTTP status codes.
Higher-level clients decide which statuses are errors. `tests/run/http_status.fg`
uses `?` and still reads a 404 body, and `tests/shared/http_transport_error.vi`
runs on both compilers. No change to native Viper.

### 2026-11-30: Phases 2–3 closeout

`cargo test --locked --offline -p fang_cli --test dom` at `79b3e96`, with local Viper
`5de4f6b` and Chromium 156, passed 12/13 cases, including TodoMVC. The pending
`static_render.fg` comparison failed: Chromium writes `checked=""` rather than bare
`checked`, and escapes `<` and `>` inside quoted attributes. The string renderer instead
follows the literal rules in F22 and F24. This supersedes the parity claim below.

**Resolved:** keep P2.5's byte-for-byte contract. The serializer, F22/F24, spec and
string goldens now match the browser. The whole 12-case parity test passes unchanged.

**Phase 3:** the compiled DOM suite also covers reads of nested list/set state
through aliases, handler batching up to a channel wait, and collection of a
detached component's node after unmount. The [acceptance evidence](phase-3-reactivity.md#closeout-evidence)
maps each task to its checks; [performance.md](../performance.md) records the budgets.
Switching branches also preserves element identity and focus while replacing attributes,
binding targets, refs and handlers. All 16 DOM cases pass with debug and release output;
the workspace tests, Clippy, formatting and 15 runtime unit tests pass with local Viper.

**Final validation (`79c1dff`):** Viper's full `make test` passed. Its published
`fang-dialect` commit `097264a` keeps the native dialect the default and separates
native and browser diagnostic fixture coverage. Fang's manifest and lockfile pin
that commit. Without a local override, the locked build and workspace tests passed,
as did all 16 DOM cases in both modes. Refreshing the shared corpus changed no fixtures.
The final keyed benchmark ranged from 0.84× to 1.31× SolidJS; TodoMVC's runtime
was 9,825 bytes gzipped. Phase 4 can start with browser HTTP and resources.

### 2026-11-29: Phase 2 done

**Done**
- **P2.2** Attribute and event tables from the HTML standard (F24), with per-element attribute checks (unknown elements and attributes are `F0200`) and `W0901` for markup-looking f-strings typed `str`. Upstream in Viper `a4b5f79`.
- **P2.3** The rest of the checks, including `bind:` types (`F0306`).
- **P2.5** Markup mounts into the page (`mount`). The DOM tests run in the installed Chromium (F25). `tests/dom/static_render.fg` checks that every case of `tests/run/markup.fg`'s corpus has the same HTML mounted as rendered to text.
- **P2.6** `fang.dom`: a struct for every element, generated from the compiler's HTML data by `scripts/gen-dom.mjs`, plus the event structs. A `str` used as `Html` is a text node (Viper `83fb657`).

**Phase 2 exit criteria**
- [x] Every spec section listed is implemented or corrected with a decision (F21, F22, F24, F27).
- [x] String rendering and DOM rendering agree on the markup corpus (`static_render.fg`).
- [x] The XSS suite passes (`tests/run/markup.fg`).
- [x] Viper is unaffected, as far as can be checked here: its front-end crates' tests pass, and its `tests/ui` goldens match when checked with `FANG_DIALECT=viper` (84 of 85; `module_errors.vi` differs only in the loader's message, which is Fang's). Viper's full `make test` needs LLVM, which was not installed.

**Deviations**
- Markup builds descriptor trees rather than cloning `<template>`s (F23). The benchmark (P3.9) didn't call for cloning.
- `data-*` and `aria-*` attributes can be written in markup but are not fields of the `fang.dom` structs.

### 2026-11-29: Phase 2 started (paused part-way through)

**Done**
- **P0.2 upstream.** On Viper's `fang-dialect` branch (commit `06ad2a7`, later pushed to GitHub and pinned in `Cargo.toml`): `Dialect::Fang`, the Fang prelude, the markup parser, the markup rewrite, and the codes `F0100`–`F0302`, documented in Viper's `docs/errors.md` and `docs/03`. Viper's behaviour is unchanged (F22).
- **P2.1** markup parsing: strict tags, attributes, entities, JSX whitespace.
- **P2.3 (most of it):**
  - element names checked (F0200)
  - props checked as call arguments
  - `StaticHtml` purity (F0302)
  - boolean attributes need a `bool`
  - values that can't go in markup (F0300)
- **P2.4** rendering to text, with escaping, a URL check and `unsafe_html`. `tests/run/markup.fg` covers the spec's examples and an XSS set.
- **Fang's stdlib.** A first module, `fang`, with `mount` (which prints outside a browser) and `render`.
- **Fang uses `Dialect::Fang`.** `FANG_DIALECT=viper` checks as Viper does, for comparing against Viper's goldens.

**Deviations**
- `Node` is gone; children are `list[Html]` (F21).
- Markup is rewritten into prelude calls instead of a new HIR node (F22).

**Left in Phase 2**
- P2.2 attribute data and per-element attribute checking.
- `W0901`.
- P2.5: run the DOM rendering, after the user approves downloading happy-dom or a test browser.
- P2.6: `dom.*` element structs.
- Done after this entry: the branch is pushed, and Fang pins it.


### 2026-11-29: Phase 1 done

**Done**
- `re`, `bytes`, `uuid`, `log` and `datetime` are ported (decision F20).
- Four more Viper programs match: `regex.vi`, `raw_strings.vi`, `bytes.vi` and `dates_and_times.vi`, the last with every time-zone case. The shared suite now has 56 of Viper's 99 programs.
- The other 43 are server-only (38), 64-bit integers (4, F7, plus `json_reader.vi` for F19), or a task stack overflow message naming a Viper setting (1). See `tests/shared/EXCLUDED.md`.
- The test harness and `scripts/refresh-shared.sh` now support `# env:` lines.
- `tests/run/stdlib_modules.fg` covers `uuid`, `log`, and `re` on non-ASCII text.
- The debug `int` check now panics only on inexact results (F7, refined).

**Phase 1 exit criteria**
- [x] Every task's acceptance line holds.
- [x] The differential suite passes, with exclusions documented.
- [x] Generated code uses no `eval` or `new Function` (test `no_eval_in_output`).
- [x] The spec matches what was built: `#values`, `#js-mapping` and `#async` were updated as each task landed.

**What Phase 2 should know**
- **Start with P0.2.** It was deferred (F16): the upstream `Dialect` switch in the Viper repo, followed by the markup f-string parser (P2.1). Both change `new_language`, so read "Upstream changes" in AGENTS.md first.
- Type descriptors (`td()` in `crates/fang_codegen_js/src/lib.rs`) are the runtime's view of types. Markup will need its own descriptors or a parallel structure.
- `fang run` executes in Node. DOM tests will need a DOM shim (happy-dom, pinned) or Playwright (Phase 2 decides).


### 2026-11-29: P1.10 JSON

**Done**
- `json.encode`, `json.decode[T]` and `json.parse` are ported from Viper (decision F19), including `json.JsonError` with its path, `json.Value`, `JsonString`, `@json(strict)` and field defaults.
- Three more Viper programs match: `json_dynamic.vi`, `json_roundtrip.vi` and `sets_more.vi`, so the shared suite has 52.
- `tests/run/json_codec.fg` covers the error messages.
- The loader again reports Viper's "this file is named `json`, which hides the standard library module" error, with a UI golden.

**Deviations**
- An integer beyond ±(2^53 − 1) can't decode into an `int` (F19), so `json_reader.vi` stays excluded for that one line.
- F7's `i64 → BigInt` was wrong: `i64` is `int` in Viper.

**JSONTestSuite** (run after this entry, with the user's OK to download it): the same result as Viper, 95/95 `y_` accepted, 188/188 `n_` rejected, 6 of 35 `i_` accepted. See `tests/conformance/README.md`.

**Left in Phase 1**
- Port the `re`, `datetime`, `uuid`, `log` and `bytes` externs (4 programs).
- After that, set the phase to `done`.


### 2026-11-29: P1.9 suspension inference done

**Done**
- `crates/fang_codegen_js/src/suspend.rs` finds the functions that can wait, and the code generator emits exactly those as `async`, with `await` at their call sites (decision F18).
- The runtime's tasks, channels and mutexes are promise-based. `time.sleep`, `time.monotonic` and `time.now` are ported.
- `task_panic.vi`, `worker_pool.vi` and `shared_counter.vi` now match Viper, so the shared suite has 49 programs.
- New Fang tests:
  - `tests/run/tasks.fg`: suspending closures, trait methods, comprehensions, `with` exits, unbuffered channels
  - `tests/run/deadlock.fg`
  - `async_only_where_needed`, and the P1 `no_eval_in_output` check

**What the next agent should know**
- Waiting externs are listed in `suspend::WAITING_EXTERNS`. Add to it when porting any extern that returns a promise.
- Sort keys and user `Display`/`Eq`/`Ord` methods must not suspend (F18).
- **Left in Phase 1:**
  - P1.10, the JSON port
  - the `re`, `datetime`, `uuid`, `log` and `bytes` externs


### 2026-11-29: Phases 0 and 1 (paused part-way through Phase 1)

**Done**
- **Workspace (P0.1).** A Cargo workspace with `fang_names`, `fang_cli` (binary `fang`) and `fang_codegen_js`. It depends on Viper's `lang_diag`, `lang_syntax` and `lang_sema` at `7341c57`, and builds with no LLVM installed.
- **`fang check`, `build` and `run` (P0.3, P1.1, P1.12).**
  - Fang's own loader finds `.fg` files, then `.vi` files, then Viper's standard library.
  - `fang build --emit=tokens|ast|hir|js` prints each stage.
  - `fang run` executes the program with Node.
- **Code generator (P1.1–P1.8).** `crates/fang_codegen_js` turns HIR into one JS file (F14). It covers:
  - every expression and statement kind
  - patterns and `match`
  - trait objects through vtables, like Viper's LLVM layout
  - closures with captured cells
  - `?`, implemented as a thrown `RtReturn` caught at the function boundary
  - `with` as `try`/`finally`
  - all `Builtin` operations, the tasks stub excepted
- **Runtime (P0.6).** `runtime/src/rt.js` (F15) covers:
  - display that matches Viper's text exactly, including Python float repr and the full format-spec language with half-to-even rounding on the exact binary value
  - UTF-8 byte offsets for `str` (F7)
  - structural equality, ordering and hashing through type descriptors
  - dicts with structural keys
  - panics in Viper's format with exit status 101
  - `npm test` runs its unit tests
- **Tests (P0.5, P1.11).**
  - `tests/run`: 3 Fang programs.
  - `tests/ui`: 2 diagnostics goldens.
  - `tests/shared`: 46 of Viper's own programs, identical output in debug and release.
  - `tests/shared/EXCLUDED.md`: the other 53, with reasons.
- **CI (P0.7).** `.github/workflows/ci.yml` runs fmt, clippy, cargo tests and runtime tests, and the name-spelling check is in `fang_names`. CI hasn't run, because the repo has no remote.

**Deviations** (see decisions F14–F17)
- Output is one JS file per program, not one module per source file.
- The runtime is checked JavaScript, not TypeScript.
- The upstream `Dialect` switch (P0.2) and the `stdlib/` skeleton (P0.4) wait for Phase 2.
- Tasks run to completion when spawned until P1.9.

**Left in Phase 1**
- **P1.9:** done in the next entry.
- **P1.10:**
  - build `json.JsonError` values (the program's `json` field in HIR gives its struct id) instead of strings
  - decode `json.Value`
  - port Viper's JSON reader messages from `lang_rt/src/json.rs` so the 4 JSON programs match
- **Externs to port:** `re` (`lrt_re_*`), `time`, `datetime`, `uuid`, `log`, `bytes`.

**Re-running Viper's programs.** `scripts/refresh-shared.sh <viper checkout>` reports which Viper programs match. Add `--copy` to copy the passing ones into `tests/shared/`.
