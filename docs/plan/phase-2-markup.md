# Phase 2: Markup f-strings and static rendering

**Needs:** Phase 1. **Size:** M. **Spec sections:** `#first-page`, `#markup`, `#components` (function components only), `#children`, `#elements`, `#ui-types`, `#attributes`.

## Goal

Function components that return `StaticHtml` or `Html` (without state or events yet) type-check, render to a string, and render to the DOM once, with identical output. Markup is safe by construction.

## Read first

- The spec sections above. They define the syntax and rules.
- How Viper's lexer turns f-strings into `TokenKind::FString(Vec<FPiece>)`, and the parser into `ExprKind::FString(Vec<FStringPart>)` (`lang_syntax`).
- Decisions F2, F3, F5, F6, F10.

## Tasks

### P2.1 [upstream]: Markup AST
- Under `Dialect::Fang`, keep f-strings as they are in the parser. Add a markup parser that runs on an f-string's literal pieces and holes once the checker knows the expected type. Alternatively, parse eagerly when the f-string starts with `<` and fall back to a plain string. Choose one and record it; the spec requires type-directed behaviour (F6).
- AST nodes:
  - `Element { tag, attrs, children, span }`
  - `ComponentUse { name, props, children }`
  - `Text`
  - `Hole(expr, spec)`
  - `Attr { name, namespace (on/bind/class/style/None), value: Str | Hole }`
- Strict rules: every tag closes, self-closing `/>` is allowed, no implicit closing. Errors: `F0100` and `F0101`.
- **Acceptance:** parser tests for nesting, attributes of every form, nested f-strings inside holes, and error recovery.

### P2.2 [upstream]: Element and attribute data
- Generate a data table of HTML elements, their attributes with types, which attributes are booleans, which hold URLs, and the void elements. Generate it from a pinned copy of MDN browser-compat-data or the HTML spec. Check in the generator script and its output.
- Also generate the event-name → event-type table for Phase 3.
- **Acceptance:** the table covers every element in the HTML Living Standard, and the generator is reproducible.

### P2.3 [upstream]: UI types and markup checking
- Built-in types:
  - `Node` (trait)
  - `Html` and `StaticHtml` (`StaticHtml` assignable to `Html`)
  - `Css`
  - `dom.*` element structs, with their implicit `children: list[Node]`
- Checks:
  - unknown elements or attributes (`F0200`, with did-you-mean)
  - attribute hole types (booleans need `bool`, so `E0317`)
  - component props against the function's parameters (`F0300`)
  - `children` parameter handling
  - text holes need `Display` or `Node`
  - `StaticHtml` purity (`F0302`)
  - `W0901` for markup-looking f-strings typed `str`
- Lowering to HIR:
  - markup becomes a `Markup` HIR node tree
  - capitalised tags resolve to components
  - component uses become calls with named arguments
- **Acceptance:** a UI test for every error code above, and HIR snapshot tests for lowering.

### P2.4: Render to string
- `fang_codegen_js` emits, for each markup node, a function that appends escaped HTML to a builder. Text is escaped for `&`, `<` and `>`; attributes also escape `"`. Booleans render as present or absent.
- URL attributes coming from holes are checked: `javascript:` and `data:` URLs (except images) are replaced with `about:blank`.
- `unsafe_html(s)` passes content through unescaped.
- **Acceptance:** a run test renders `HelloWorld`, `Card` with children, and a list comprehension to strings matching goldens, and an XSS test suite (OWASP-style payloads in every hole position) passes.

### P2.5: Render to DOM once
- The runtime gains `template(html)`, which parses once and clones `.content`, and helpers to find hole positions by path.
- Codegen hoists the static parts of each markup literal into one template and fills holes after cloning.
- `mount(selector, node)` in the `fang` stdlib module.
- **Acceptance:** DOM tests in jsdom or happy-dom (pinned) produce `innerHTML` byte-identical to P2.4's string output for the same inputs.

### P2.6: Struct form of elements
- `dom.Div(class_="x", children=[...])` builds the same nodes as markup, with keyword-clashing attributes spelled with a trailing underscore.
- **Acceptance:** the spec's `Menu`/`Menu2` example renders identically both ways.

## Exit criteria

- [ ] Every spec section listed at the top is implemented, or corrected with a decision.
- [ ] String rendering and DOM rendering agree on the whole markup test corpus.
- [ ] The XSS suite passes.
- [ ] Viper's own test suite still passes with the upstream changes (Viper dialect unaffected).

## Out of scope

State, events, bindings, `@component` structs (Phase 3), CSS (Phase 4), server rendering integration (Phase 5).
