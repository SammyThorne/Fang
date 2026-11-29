# Fang: a Viper-flavoured frontend language — research and implementation plan

> **Historical document.** This is the first research pass from 2026-11-29. The current plan is in [../plan/README.md](../plan/README.md), and binding decisions are in [../plan/decisions.md](../plan/decisions.md). Several points here were later changed:
> - the extension is `.fg`
> - React migration and web-component output are dropped (F9)
> - the Viper front end is reused through a dialect setting rather than forked (F3)

> **Working name:** "Fang" (`.fang` files) is a placeholder. Rename freely.
> **Goal:** a statically typed, Python-syntax language that compiles to HTML + CSS + JavaScript, replaces React in the stack, and shares Viper's syntax and type system so one team can write the whole stack in nearly one language.
> **Research date:** 2026-11-29. Viper facts come from <https://viperlang.dev/> (Viper 1.1.0). That site is a single page and links no public repository.

---

## 1. Research findings

### 1.1 Viper: what we can copy, and where it fights the brief

Viper is a compiled, statically typed language that "reads like Python". It compiles to a native Linux x86-64 executable through LLVM. It has **no JavaScript, WASM or browser target**. The only FFI is `@extern("name")` for C functions. So the frontend compiler will be a new backend (or a new compiler), not a flag on Viper.

**Copy as-is**: this is most of the language.

| Area | Viper | In Fang |
|---|---|---|
| Blocks | Python indentation, `:` headers | same |
| Functions | `def f(p: T, q: U = d) -> R:`, signatures must be annotated | same |
| Locals | `x = 1` (type fixed by the first value), `x: float = 9.5` | same |
| Module constants | `const VAT = 0.2`, no mutable globals | same (this is why app state needs `Store[T]`, §2.6) |
| Primitives | `int`, `float`, `bool`, `str`, `bytes`, `i8`…`u64`, `f32`, `f64` | same names; JS mapping in §2.8 |
| Collections | `list[T]`, `dict[K, V]`, `set[T]`, `tuple[A, B]`, `frozendict` | same |
| Optional | `T?` / `T \| None`, narrowing with `is not None`, `x?` | same; `None` in markup renders nothing |
| Errors | `Result[T, E]`, `Ok`/`Err`, `?`, no exceptions, panics | same; panics go to an error boundary |
| Data / behaviour | `struct`, `impl T:`, `trait`, `impl Trait for T:` | same; components are structs (§2.1) |
| Enums | `enum Shape:` with data-carrying variants | same; used for UI state machines |
| Pattern matching | `match`/`case`, guards, exhaustiveness check (E0326), `match` as an expression | same; the main way to branch in markup |
| Generics | `def f[T: Ord](...)`, `struct Stack[T]`, bounds `Eq`, `Ord`, `Hash`, `Display`, `Number` | same; erased in JS output |
| Derives | `@derive(Eq, Hash, Display, Ord, Copy, Json)`, `@frozen`, `@json(name=...)` | same; `Json` is shared with the backend |
| Strings | `f"Hello, {name}!"` with Python format specs (`{x:.2f}`) | same, plus HTML-typed f-strings (§2.2) |
| Comprehensions | list, dict and set comprehensions. No `.map`/`.filter` | same; comprehensions render lists |
| Strictness | no truthiness (E0317), no implicit numeric conversion (E0321), unused `Result` is an error (E0322) | same, **with the same error codes** |
| Modules | one file = one module, `import a.b`, `from a.b import x`, `pub` / `priv` | same; can import `.vi` files directly (§2.7) |
| Concurrency | `spawn f(x)`, `t.join()`, `Channel[T]`, no `async`/`await` | same surface; compiled to promises (§2.5) |
| Tooling | `viper run/build/check/test/fmt/lsp/explain`, `--emit=tokens\|ast\|hir\|llvm-ir` | `fang run/build/check/test/fmt/lsp/explain`, `--emit=tokens\|ast\|hir\|js` |

**Three conflicts with the brief that need a decision:**

1. **Viper has no classes, on purpose.** The page shows `error[E0100]: there are no classes` and says data goes in `struct`, behaviour in `impl` blocks and traits, with traits replacing inheritance. The brief asks for "OO where each level of the DOM is an object". **Recommendation:** keep Viper's model. Each DOM level *is* an object: a struct instance with methods, fields and an implicit `children` field. It just isn't a `class` with inheritance. Adding `class` only to the frontend would break the "shared code compiles on both sides" story, and it would be a second OO model for the team to learn. See §2.1.
2. **Viper's `int` is 64-bit and wraps on overflow. JS numbers are 53-bit safe.** See §2.8.
3. **Viper is colourless (`spawn`/`join`, blocking-looking `http.get`). The browser is an event loop.** The compiler has to infer `async` (§2.5).

### 1.2 Prior art: what to borrow

| Project | What it is | Borrow / learn |
|---|---|---|
| **Svelte 5** | Compiler-first framework with runes and scoped CSS | Compile-time reactivity, per-file scoped CSS, no virtual DOM |
| **SolidJS** | Fine-grained signals; components run once; JSX compiled to `<template>` cloning | The runtime model: signals + effects + template cloning |
| **lit-html** | Tagged template literals parsed once into `<template>` plus "holes" | The exact model for HTML f-strings: static parts parsed once, holes bound |
| **Ripple** ([repo](https://github.com/Ripple-TS/ripple)) | Newer compiler-driven UI language. Components and templates are part of the language (`.tsrx`, a TS superset), with fine-grained reactivity and no VDOM. Early-stage. | Evidence that "UI as a language, not a library" is viable. Watch its handling of control flow in templates. |
| **Imba** ([docs](https://imba.io/docs/tags.md)) | Indentation-syntax language that compiles to JS. DOM tags are a first-class language feature; it uses a "memoized DOM" | Closest prior art to "DOM levels are language objects". Lesson: a niche syntax limits adoption, so lean on JS interop. |
| **Elm / Gleam + Lustre** | Typed functional languages that compile to JS, with Result types and no exceptions | Error model matches Viper. Lesson: weak JS interop hurts adoption (Elm 0.19). |
| **Leptos / Dioxus** | Rust → WASM, fine-grained reactivity, SSR + hydration, server functions | Typed full-stack, islands, sharing types across server and client |
| **Transcrypt / Brython / PyScript** | Python in the browser (transpiler / interpreter / Pyodide WASM) | Lesson: don't ship an interpreter or a WASM runtime. Compile to small, idiomatic JS. |
| **Reflex / NiceGUI** | Python full-stack UI, server-driven | Shows demand for "Python for the frontend". Lesson: a server round-trip per interaction doesn't replace React. |
| **TC39 Signals** | Proposal for native JS signals, still at **Stage 1** in 2026 | Don't depend on it. Keep the runtime's signal API close to it so a swap is cheap later. |

---

## 2. Language design (v0 sketch)

Everything below is Viper syntax unless marked **[ext]** (a frontend extension). The extensions are kept small on purpose.

### 2.1 Components are structs; every DOM level is an object

```python
# Function component: a plain def returning markup.
def HelloWorld(name: str) -> StaticHtml:
    return f"<p>Hello, {name}!</p>"

# Stateful component: a struct (data) plus impl (behaviour), Viper-style.
@component                                  # [ext] adds the implicit `children` field and registers the type
struct Counter:
    label: str                              # set by the parent (a prop)
    priv count: int = 0                     # `priv` = internal state; a parent can't set it

impl Counter:
    def increment(self):
        self.count += 1                     # field writes drive DOM updates

    def render(self) -> Html:
        return f"""
        <button class="counter" on:click={self.increment}>
            {self.label}: {self.count}
        </button>
        """
```

- **Implicit `children`.** Every `@component` struct and every built-in element gets `children: list[Node] = []`. Markup nested inside a component tag fills it:

  ```python
  @component
  struct Card:
      title: str

  impl Card:
      def render(self) -> Html:
          return f"""
          <section class="card">
              <h2>{self.title}</h2>
              {self.children}
          </section>
          """

  def Page() -> Html:
      return f"""
      <Card title="Welcome">
          <HelloWorld name="Ada" />
          <Counter label="Clicks" />
      </Card>
      """
  ```

- **Built-in elements are structs too.** The `dom` module defines `dom.Div`, `dom.Button`, `dom.Input` and so on as structs implementing `Node`, with typed attribute fields. Markup is sugar for building them, so `f"<div class='x'>{a}</div>"` type-checks like `dom.Div(class_="x", children=[a])`. You can build trees in code when that is clearer. At runtime, markup compiles to template cloning, not to struct allocation.
- **No inheritance.** Shared behaviour goes in traits with default methods (Viper's way). Lifecycle hooks are default methods on the `Component` trait: `mount(self)`, `unmount(self)`.

### 2.2 HTML f-strings (type-directed) [ext]

- An f-string whose **expected type** is `Html` or `StaticHtml` (from a return annotation, a parameter or an annotated local) is parsed **at compile time** as markup. It never becomes a string that gets assigned to `innerHTML`.
- Holes in text position become escaped text nodes. Any `Display` value works, format specs included (`{price:.2f}`).
- Holes in attribute position are type-checked against the element. Boolean attributes need a real `bool`, because there is no truthiness.
- Namespaced attributes: `on:click={handler}` (`def()` or `def(dom.MouseEvent)`), `bind:value={self.query}` (two-way binding to a mutable `str` field), `class:active={is_on}`, `ref={self.input}`.
- **Branches:** use a ternary or a `match` expression. `None` (from `Html?`) renders nothing.
- **Lists:** use a comprehension. A `key=` attribute turns it into a keyed list:
  `{[f"<TodoItem key={t.id} item={t} />" for t in self.todos]}`
- Markup is **strict**. Every tag is closed or self-closing (`/>`), like JSX. HTML's implicit-close rules don't apply. This keeps the parser simple and the errors clear.
- Raw HTML only goes through an explicit `unsafe_html(s)`.
- A lint warns when an f-string that looks like markup is inferred as `str` (an un-annotated local).

### 2.3 Type hierarchy for the UI

| Type | Meaning |
|---|---|
| `Node` (trait) | Anything renderable: markup, components, `str`/`int`/`float` (as text), `list[Node]`, `Node?` |
| `StaticHtml` | Markup with **no** reactive reads, event handlers or bindings. It can be rendered to a string on any server and ships **zero JS** (islands). The compiler enforces this. |
| `Html` | Markup that can contain reactive holes, events and interactive child components. `StaticHtml` is accepted wherever `Html` is. |
| `Component` (trait) | `def render(self) -> Html`, plus optional `mount` and `unmount` |
| `dom.Element`, `dom.Div`, … | Typed element structs. `dom.MouseEvent`, `dom.InputEvent`, `dom.KeyboardEvent`, `dom.SubmitEvent` |
| `Css` | A scoped stylesheet literal (§2.4) |
| `Store[T]` | Shared reactive state. Viper has no mutable globals, so it is created in `main` and provided through context. |
| `Resource[T, E]` | Async data. Its state is an enum (`Loading`, `Ready(T)`, `Failed(E)`), so you consume it with `match`. |

(The brief's `staticHTMLObject` becomes `StaticHtml`, PascalCase like Viper's `Result` and `Channel`.)

### 2.4 Styles [ext]

```python
const STYLES = css"""
.counter { padding: .5rem 1rem; border-radius: 6px; }
"""
```

Each file is one module (Viper's rule), so CSS declared in a file is **scoped to the markup in that file**. Selectors get a hashed suffix, `:global(...)` escapes the scope, and the CSS is extracted to a `.css` asset at build time.

### 2.5 Async without `async` (Viper-compatible)

Viper has no `async`/`await`; `http.get(url)` looks blocking. Fang keeps that surface:

- The compiler **infers suspension**. Any function that transitively calls a suspending primitive (`http.*`, `t.join()`, `Channel.recv`, `time.sleep`) is emitted as an `async` JS function, and its call sites get `await`. Calls through function values (`def(...) -> T`) are handled conservatively: a suspending function value can only be passed where the parameter type allows it.
- `spawn f(x)` → start a concurrent promise task. `join()` → `await`. `Channel[T]` → a small async queue. `Mutex` and `Atomic` compile to near no-ops, because the main thread is single-threaded.
- `render` **must not suspend** (compile error). Load data with `Resource`, and handle events in suspending methods.

### 2.6 Data, routing and state

```python
@derive(Json)
struct Note:                       # can live in a shared .vi file (§2.7)
    id: int
    title: str

@route("/notes/{id}")              # [ext] mirrors Viper's @http.get("/notes/{id}")
@component
struct NotePage:
    id: int                        # bound from the path and checked at compile time, like Viper's routes
    priv note: Resource[Note, http.Error] = Resource.empty()

impl NotePage:
    def mount(self):
        self.note.load(lambda: api.get_note(self.id))

    def render(self) -> Html:
        return match self.note.state():
            case Loading: f"<Spinner />"
            case Ready(n): f"<article><h1>{n.title}</h1></article>"
            case Failed(e): f"<p class='error'>{e.message()}</p>"

def main():
    app = App(store=Store(Session()))
    app.mount("#app")
```

(The exact `match`-expression form follows whatever Viper accepts. Verify it against Viper's grammar in Phase 0.)

### 2.7 Backend interoperability

1. **Shared Viper modules (Viper backend).** `from shared.models import Note` works on both sides. Fang compiles the pure subset of a `.vi` file (structs, enums, traits, pure functions, `@derive(Json)`) to JS. Importing server-only modules (`postgres`, `sqlite`, `os`, `io`, `redis`, …) from browser code is a compile error. One type definition, checked once, used by both sides.
2. **Typed API clients from OpenAPI (every backend).** `fang api import <url-or-file> --module api` generates structs plus functions that return `Result[T, http.Error]`. Sources:
   - Viper: `server.docs(...)` already serves `/docs/openapi.json`
   - FastAPI: built in
   - Django: drf-spectacular / django-ninja
   - Flask: APIFlask / flask-smorest
   - Go: huma / ogen / swaggo
   - Node: fastify-swagger / NestJS / tsoa

   `--watch` regenerates the client when the spec changes.
3. **Build output any backend can serve.** `dist/` holds `index.html`, hashed JS/CSS and a `manifest.json` (entry → asset list). Each backend gets a thin helper that prints the right `<script>`/`<link>` tags:
   - Jinja2 global for Flask
   - template tag for Django
   - `html/template` func plus `embed.FS` for Go
   - Express/Fastify middleware for Node
   - Viper serves it directly: `server.static("/", "dist", fallback="index.html")`
4. **Dev proxy.** `fang dev --proxy /api=http://localhost:8000` gives same-origin cookies and CSRF in development. The `http` client reads configured CSRF cookie and header names (Django's `csrftoken`/`X-CSRFToken`, Viper's `http.csrf()`).
5. **SSR, in order of effort:**
   - (a) build-time prerender of `StaticHtml` routes (works with any backend)
   - (b) Node SSR with island hydration
   - (c) **native Viper SSR**: `StaticHtml` functions are pure functions over Viper types, so Fang can emit them as `.vi` render functions the Viper server calls directly
   - (d) Python and Go use (a), or a `fang render` sidecar

### 2.8 Semantic mapping to JS

| Viper | JS output | Note |
|---|---|---|
| `int` | `number` | **Diverges:** 53-bit safe range. Debug builds trap on overflow; release builds match JS. |
| `i64`/`u64` | `BigInt` | Use these when exact 64-bit values cross the wire (IDs). `@derive(Json)` encodes them as strings. |
| `float` | `number` | — |
| `str` | `string` | `len` and slicing keep Viper's **UTF-8 byte** semantics (ASCII fast path), so client and server validation agree |
| `struct` | JS class with fields | `@frozen` → `Object.freeze` in debug builds |
| `enum` | tagged objects `{tag, ...fields}` | `match` → `switch` on `tag` |
| `T?` | `value \| null` | — |
| `Result` | `{ok: true, value} \| {ok: false, error}` | `?` → early return |
| traits | prototype methods; operator traits → method calls | — |
| generics | erased | trait-bound calls use normal JS dispatch |
| panic | throw `Panic` | caught by the nearest `ErrorBoundary` component |

### 2.9 JS ecosystem interop and React migration

- **Extern bindings** extend Viper's `@extern`:

  ```python
  @extern(module="canvas-confetti", name="default")
  def confetti(opts: ConfettiOptions)
  ```

  A JS exception thrown across an extern becomes `Err` when the declared return type is `Result`, and a panic otherwise. A `.d.ts` → extern binding generator comes later.
- **Migration from React:**
  - `fang build --target=web-components` emits custom elements, so you can drop Fang screens into an existing React app one page at a time.
  - A `react_island` extern wrapper mounts existing React components inside Fang while you port them.

---

## 3. Compiler architecture

```
.fang / .vi source
   │  lexer: INDENT/DEDENT, f-string mode, markup mode inside Html f-strings
   ▼
tokens ──► parser ──► AST ──► name resolution / modules ──► HIR
                                                           │
                    type checker: Viper rules + markup typing (elements, attrs, events, props)
                                                           │
             reactivity analysis (signals, derived values, branch/list blocks) · suspension inference
                                                           │
              JS codegen (ES2022 modules + source maps) · CSS scoping/extraction
                                                           │
                     vite-plugin-fang / fang build ──► dist/ + manifest.json
```

- **Implementation language: Rust.** Viper's installer builds its compiler with a Rust toolchain, so Viper's compiler is probably Rust (an inference; it isn't stated). If you can get Viper's source, **fork its lexer, parser and type checker** and add a JS backend plus the markup extensions. That's the fastest way to get exact syntax compatibility. Rust also compiles to WASM (in-browser playground) and to a Node addon via napi-rs (Vite plugin).
- **Crates:** `fang_lexer`, `fang_parser`, `fang_hir`, `fang_typeck`, `fang_markup`, `fang_reactive`, `fang_codegen_js`, `fang_css`, `fang_cli`, `fang_lsp`.
- **Reuse:**
  - `oxc` for JS AST, codegen and minification
  - `lightningcss` for CSS parsing, scoping and minification
  - a hand-written markup parser, because holes interleave with tags
- **Runtime:** `@fang/runtime`, written in TypeScript, under 10 KB gzipped. It contains signals and effects, template cloning, event delegation, keyed list reconciliation, router, `http`, `Result`/`Option` helpers and error boundaries.
- **Error codes:** reuse Viper's code and wording wherever the rule is identical (E0317, E0321, E0322, E0326, …). Frontend-only errors get an `F` prefix. `fang explain F0012` works like `viper explain`.

Roughly what `Counter` compiles to (illustrative):

```js
const _t0 = template(`<button class="counter f-3ac1"> : </button>`);
export class Counter {
  constructor(p) { this.label = prop(p.label); this.count = signal(0); this.children = p.children ?? []; }
  increment() { this.count.set(this.count.get() + 1); }
  render() {
    const el = _t0(), [label, count] = textSlots(el);
    effect(() => label.data = this.label.get());
    effect(() => count.data = String(this.count.get()));
    on(el, "click", () => this.increment());
    return el;
  }
}
```

---

## 4. Implementation plan

Sizes are rough, for one experienced compiler developer. Read them as relative effort. Each phase ends with a demo and tests that gate the next phase.

### Phase 0: Foundations and decisions (1–2 weeks)
- Settle the open questions in §5, especially access to Viper's source.
- Write **spec v0**: grammar (Viper + markup extensions), the type rules for `Html`/`StaticHtml`/`Node`, and the JS mapping table (§2.8).
- Build the **acceptance corpus**. Write these apps in Fang syntax *before* the compiler exists:
  - counter
  - TodoMVC
  - CRUD notes app against a Viper API
  - a form-heavy settings page
  - a dashboard that uses an npm chart library
- Set up the repository: Rust workspace, CI, snapshot-testing harness (`insta`), the `--emit=tokens|ast|hir|js` flags.
- **Exit:** spec reviewed, corpus checked in, empty pipeline runs end to end.

### Phase 1: Viper subset → JavaScript, no DOM (6–10 weeks)
- Lexer: indentation, all string kinds, f-strings with nested expressions and format specs.
- Parser and AST for the full Viper surface:
  - `def`, `struct`, `impl`, `trait`, `enum`, `match`
  - comprehensions, lambdas, `with`
  - `const`, `type`, imports, `pub`/`priv`, decorators
- Name resolution and modules (one file = one module, cycle detection).
- Type checker with Viper's rules:
  - inference for locals, annotated signatures
  - no truthiness, no implicit conversion
  - `T?` narrowing, `Result` and `?`
  - generics with bounds
  - exhaustiveness checks
  - `@derive`
- JS codegen following §2.8, plus source maps. Runtime pieces: `Result`/`Option`, `Json` encode/decode, the `print` and `len` built-ins, and so on.
- Suspension inference plus `spawn`/`join`/`Channel` on promises.
- **Differential conformance suite.** Run the same `.vi` programs through `viper run` (native) and `fang run` (Node), and diff the output. This is the main guard against drifting from Viper.
- **Exit:**
  - the conformance suite passes
  - Viper's documented error codes fire for the same inputs
  - shared `.vi` model files compile to JS

### Phase 2: Markup f-strings and static rendering (3–5 weeks)
- Lexer/parser markup mode, triggered by an expected type of `Html`/`StaticHtml`. Strict tag rules, attribute namespaces, holes.
- The `dom` module: typed element structs, attribute types and event types, generated from a data file built from the HTML spec / MDN data.
- Type checking for markup:
  - unknown elements and attributes
  - hole types
  - component props must match struct fields
  - the implicit `children` field
  - the `StaticHtml` purity rules
- Two backends for markup: **render to string** (SSR/prerender) and **render to DOM once** (template cloning).
- Escaping and sanitising: text nodes, attribute escaping, URL-attribute checks (`javascript:`), and `unsafe_html`.
- **Exit:** `HelloWorld` and `Card`/`children` render identically through SSR and the DOM. XSS test suite passes.

### Phase 3: Components and fine-grained reactivity (5–8 weeks). Highest risk.
- `@component` structs, the `Component` trait, and the `mount`/`unmount` lifecycle.
- Runtime: signals, effects, derived values, batching, cleanup.
- **Reactivity analysis over `render`:**
  - field reads become dependencies
  - locals computed from state become derived values
  - `if`/`match` on state becomes branch blocks
  - comprehensions become keyed list blocks
  - `render` must be side-effect-free (compile error otherwise)

  **Fallback** if full analysis slips: re-run a component's `render` and patch only its subtree when top-level control-flow dependencies change.
- Props: parent expressions flow into child fields. `priv` fields can't be set from outside. Function-component parameters get reactive thunks.
- Events (delegated), `bind:value`/`bind:checked`, `class:`, `ref`.
- `ErrorBoundary`, so a panic in a component doesn't kill the whole app.
- **Exit:** TodoMVC from the corpus works. js-framework-benchmark keyed results within ~1.5× of Solid. Runtime under 10 KB gzipped.

### Phase 4: Application layer (4–6 weeks)
- Router: `@route("/path/{param}")` with compile-time parameter binding (mirrors Viper's `@http.get`), nested layouts, links, history API, lazy-loaded route chunks.
- `Store[T]` and context (no mutable globals). `Resource[T, E]` with `Loading`/`Ready`/`Failed` states.
- Browser `http` client that matches Viper's client API (`http.get`, `http.fetch`, `http.decode_json[T]`), with CSRF and credentials configuration.
- Forms: bind a form to a struct, validate with the same pure functions the server uses, submit with `Result` errors mapped to fields.
- Scoped `css"""…"""` per file, extraction, `:global`.
- **Exit:** the CRUD notes app and the settings-form app from the corpus work against a mock API.

### Phase 5: Backend interop and SSR (4–6 weeks)
- `fang api import` (OpenAPI 3.1 → Fang module) with `--watch`. Test it against real specs from Viper `server.docs`, FastAPI, django-ninja, APIFlask and huma.
- `manifest.json` plus small integration helpers: Flask, Django, Go, Express, Viper.
- `fang dev` with proxy and HMR (through the Vite plugin, below).
- SSR: build-time prerender, then Node SSR with island hydration (only `Html` components ship JS), then **emitting Viper `.vi` render functions** for native SSR on Viper.
- **Exit:** the same notes frontend runs against five reference backends (Viper, Flask, Django, Go, Node), each in an `examples/` folder with a CI job.

### Phase 6: JS ecosystem interop and React migration (3–4 weeks)
- `@extern(module=…, name=…)` for functions, structs (JS classes) and callbacks, with exception → `Result` mapping.
- `.d.ts` → extern binding generator (best effort, for common shapes).
- `--target=web-components` output and a `react_island` adapter.
- **Exit:**
  - the dashboard example uses an npm chart library
  - a Fang screen is embedded inside an existing React app
  - a React component is embedded inside Fang

### Phase 7: Developer tooling (runs alongside Phases 2–6, then 4–6 dedicated weeks)
- `vite-plugin-fang`, with the Rust compiler loaded through napi-rs: dev server, HMR that keeps component state, npm resolution, production bundling.
- `fang lsp`:
  - diagnostics
  - hover types
  - go-to-definition across `.fang` and `.vi` files
  - completion *inside* markup f-strings (tags, attributes, props, events)
  - VS Code and Zed extensions (Viper already has editor support for both)
- `fang fmt` (same style as `viper fmt`), `fang explain`.
- `fang test`: `@test` functions (Viper style) run in Node with a DOM shim, plus a Playwright mode for end-to-end tests.
- Browser playground: the compiler built to WASM.

### Phase 8: Hardening and 1.0 (4+ weeks)
- Performance:
  - benchmark suite
  - bundle-size budget enforced in CI
  - dead-code elimination of unused runtime pieces
- Security review:
  - escaping and URL sanitisation
  - CSP compatibility (no `eval`, no inline scripts in the output)
  - `unsafe_html` audit lint
- Accessibility lints in markup (missing `alt`, `label` for inputs, button types).
- Documentation:
  - language tour (mirroring the Viper tour)
  - "Fang for React developers"
  - one backend integration guide per backend
- Freeze spec v1. Track Viper releases and re-run the differential conformance suite against each one.

**Rough total:** 8–12 months to a usable 1.0 for one developer. Phases 1–3 are the critical path. Phases 5–7 can overlap if more people join.

---

## 5. Open questions (your call)

1. **Viper source access.** Can you get the Viper compiler repository? The site links none. Forking its front end saves months and guarantees syntax parity; without it, Phase 1 is a clean-room re-implementation from the docs.
2. **Components as `@component struct` + `impl` (recommended) vs adding a `class` keyword** only to the frontend. The recommendation keeps one model across the stack; `class` matches the brief's wording more literally.
3. **`int` mapping.** Is 53-bit `int` with debug overflow traps acceptable, or must `int` be exact 64-bit everywhere (BigInt, slower)?
4. **SSR priority.** Are build-time prerender plus islands enough for the Python and Go backends, or do you need per-request SSR there (a Node sidecar)?
5. **Migration.** Are there existing React apps to migrate incrementally? If so, move Phase 6 before Phase 5.
6. **Name and file extension.**

---

## 6. Sources

- Viper language site: <https://viperlang.dev/> (single page; Viper 1.1.0)
- Ripple: <https://github.com/Ripple-TS/ripple>, <https://www.infoq.com/news/2025/12/ripple-front-end-framework-open>
- Imba: <https://imba.io/docs/tags.md>, <https://www.freecodecamp.org/news/the-virtual-dom-is-slow-meet-the-memoized-dom-bb19f546cc52/>
- TC39 Signals status: <https://gitnation.com/contents/standardizing-signals-in-tc39>, <https://github.com/tc39/proposal-signals>
