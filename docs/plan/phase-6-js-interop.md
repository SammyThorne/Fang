# Phase 6: Calling JavaScript libraries

**Needs:** Phase 1. DOM-typed externs (taking `dom.Canvas` and similar) need Phase 3. **Size:** S. **Spec sections:** `#extern`, `#modules` (`[npm]`).

## Goal

Fang code can call npm packages and browser APIs that the standard library doesn't cover, with declared types, exceptions turned into values, and no hand-written JS glue.

Migration support for React or other frameworks is **not** part of this phase (F9).

## Read first

- How Viper handles `@extern("name")` on body-less `def`s (`lang_sema` items checking, `lang_codegen`).
- Decision F9.

## Tasks

### P6.1 [upstream]: `@extern` for JS
- Under `Dialect::Fang`, accept:
  - `@extern(module="pkg", name="export")` on a body-less `def`
  - `@extern(..., new=True)` for constructors
  - `@extern(module=..., name=...)` on a `struct` with body-less methods (an opaque JS class)
- `F0307` for bad declarations: a body present, or an unsupported parameter type such as a generic.
- **Acceptance:** UI tests.

### P6.2: Codegen and marshalling
- Emit ES imports for extern modules.
- Marshal values:
  - structs ↔ plain objects, `snake_case` ↔ `camelCase` unless `@json(name=...)` is given
  - lists ↔ arrays
  - `T?` ↔ `null` or `undefined`
  - function values ↔ JS callbacks; a callback that suspends becomes a Promise-returning callback
- A JS exception becomes `Err` when the return type is `Result`, and a panic otherwise.
- Debug builds check returned values against the declared type and panic with the path of the first mismatch.
- **Acceptance:** run tests against a local fixture package covering each marshalling rule.

### P6.3: npm dependencies
- `fang.toml` `[npm]` table → a generated `package.json` dependency section → resolution through Vite (F12).
- **Acceptance:** the spec's `canvas-confetti` and `chart.js` examples build and run in a Playwright test.

### P6.4: `fang bind <package>`
- Read the package's `.d.ts` files with the TypeScript compiler API (a small Node script under `tools/bind/`).
- Draft `@extern` declarations for exported functions, classes and interfaces with simple types, and mark everything it skips with a `# TODO` comment explaining why.
- **Acceptance:** run on `canvas-confetti` and `dayjs`, the output compiles after at most trivial edits, and those edits are documented.

## Exit criteria

- [x] Every task's acceptance line holds.
- [x] The spec's `#extern` section matches, and its "(planned)" marker is removed for `fang bind`.

## Out of scope

Web components output, React islands, any framework adapters (F9).
