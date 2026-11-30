# Phase 3: Components and fine-grained reactivity

**Needs:** Phase 2. **Size:** L. **Highest risk in the plan.** **Spec sections:** `#tour`, `#components`, `#events`, `#state`, `#conditionals`, `#lists`, `#forms` (bindings), `#lifecycle`, `#error-boundaries`, `#from-react` ("Components run once").

## Goal

The TodoMVC app from the spec's tour runs in a browser. Writing a field updates exactly the DOM that reads it. Lists are keyed, events are delegated, and a panic in a subtree is contained.

## Read first

- The spec sections above, especially "State and updates" and its rules for what counts as a change.
- SolidJS's and Svelte 5's compiled output for a counter and a keyed list, for reference. Don't copy their code; the runtime is ours.
- Decisions F2, F5.

## Tasks

### P3.1: Runtime reactive core
- In `runtime/src/reactive.ts`: `signal`, `computed` (cached, lazy), `effect`, `batch`, `untrack`, owner/cleanup scopes, and disposal.
- Keep the API close to the TC39 Signals proposal's shape so it can be swapped later. The proposal was at Stage 1 when this was planned; don't depend on it.
- **Acceptance:** unit tests cover diamond dependencies, glitch freedom, batching, cleanup on disposal, and no leaks after unmount (checked with WeakRef or FinalizationRegistry in tests).

### P3.2 [upstream]: `@component` and `Component`
- Checker rules:
  - `@component` on a struct adds the implicit `children` field and requires `impl` of `render(self) -> Html`
  - `mount` and `unmount` are optional `Component` methods
  - non-`priv` fields are props, `priv` fields are state
  - `F0301` when a `priv` field is set from markup
  - `F0300` for missing or unknown props
- Enforce that `render` and everything it calls neither suspend (`F0303`) nor write fields reachable from `self` or a store (`F0304`). Reuse Phase 1's suspension analysis and add a write-effect analysis.
- **Acceptance:** a UI test for every rule, and the Viper dialect is unaffected.

### P3.3: State tracking codegen
- Every field of a component struct becomes signal-backed. So does every field of every struct, list, dict or set reachable from component state ("state is tracked all the way down").
- Pick an implementation and record it. Either:
  - compile struct classes with signal-backed accessors whenever the type is ever stored in state (whole-program analysis), or
  - wrap values on entry to state.

  Measure both on the benchmark in P3.9 before deciding.
- List, dict and set mutations through state notify readers.
- **Acceptance:** DOM tests in which writes to nested struct fields, `append`, `pop`, `del` and item assignment each update only the dependent text nodes. Assert this by counting DOM mutations with MutationObserver.

### P3.4: Reactivity analysis over `render`
- In `fang_codegen_js` (or a new `fang_reactive` crate):
  - locals in `render` that read state become `computed`
  - holes and attributes that read state become effects bound to one node
  - `if`/`match` expressions that produce markup become branch blocks that mount and unmount subtrees
  - methods called from holes are tracked through their reads
- **Fallback, if this slips:** re-run `render` for one component and patch its subtree when top-level control flow changes. Record the fallback as a decision if you use it.
- **Acceptance:** the spec's `#conditionals` example switches branches and runs `unmount` on the old one, and the counter updates one text node per click.

### P3.5: Props flow
- A parent expression bound to a child prop becomes an effect that writes the child's field.
- Function-component parameters that receive reactive expressions are passed as getters, so the reads inside stay live.
- **Acceptance:** DOM tests in which a parent change updates the child prop and the function-component text without re-creating the child, so the child's own state survives.

### P3.6: Events
- `on:event={f}` with a handler of type `def()` or `def(dom.XEvent)`, checked against the P2.2 event table.
- Delegate from the app root (`mount`'s container), and handle the events that don't bubble (`focus`, `blur`, `mouseenter`, …) directly.
- Writes inside one handler are batched until it returns or first suspends.
- `submit` calls `preventDefault` unless the handler takes the event (spec `#events`).
- **Acceptance:** DOM tests for each rule, and 1,000 rows register one listener.

### P3.7: Lists and keys
- A comprehension in a hole becomes a list block. With `key=` on the top element it becomes keyed reconciliation, which moves nodes using a longest-increasing-subsequence algorithm and carries component state with them. Without a key, items are matched by position.
- `W0902` fires when an unkeyed list is built from state that is sorted or filtered.
- **Acceptance:** DOM tests for insert, remove, move, reverse and swap, where component state and focus stay with keyed items.

### P3.8: Bindings, refs, lifecycle, error boundaries
- `bind:value`, `bind:checked`, `bind:group` and `bind:files`, with the type rules from the spec table (`F0306`). Numeric inputs keep the old value on invalid text.
- `ref={self.field}` sets a `dom.X?` field before `mount`.
- `mount` and `unmount` ordering: children mount before parents, and unmount in reverse.
- `ErrorBoundary` component: a `FangPanic` thrown during render, an effect or a handler unmounts the subtree and renders the fallback.
- **Acceptance:** the spec's form, search and boundary examples run in DOM tests.

### P3.9: TodoMVC and benchmarks
- Port the spec's tour app into `examples/todo/`, then do a full TodoMVC (filters, edit, clear completed) in `examples/todomvc/`.
- Add Fang to a local copy of js-framework-benchmark (keyed).
- **Acceptance:** TodoMVC passes the TodoMVC Cypress/Playwright spec, or an equivalent Playwright test written here. Benchmark results are within 1.5× of SolidJS on the keyed suite, and runtime size is at most 10 KB gzipped for TodoMVC. Record the numbers in `docs/performance.md`.

## Exit criteria

- [x] Every task's acceptance line holds, with the documented TodoMVC exclusions below.
- [x] The spec sections listed at the top match the implementation; deviations are recorded as decisions and the spec is updated.
- [x] The benchmark and size numbers are recorded.

### Closeout evidence

| Tasks | What to run or inspect |
|---|---|
| P3.1 | `cd runtime && npm test`: diamonds, lazy computation, batching, branch changes and disposal. `tests/dom/lifecycle.fg` also checks a weak reference to a node after unmount and browser GC. |
| P3.2 | `tests/ui/component_{no_render,props}.fg` and `tests/ui/render_{waits,writes}.fg` check the component rules. Viper's full `make test` passed on the published pin; see the [handoff](README.md#handoff-log). |
| P3.3–P3.5 | `tests/dom/{tracking,collections,counter,conditionals,branch_bindings,props}.fg` exercise mutation counts, nested containers, the render-and-patch fallback, focus and preserved child state (F23). |
| P3.6–P3.7 | `tests/dom/{events,event_suspension,refs_events,keyed}.fg` cover delegation, batching up to the first wait, direct events and keyed identity/focus. `tests/ui/markup_unkeyed.fg` checks W0902. |
| P3.8 | `tests/dom/{forms,refs_events,lifecycle,root_panic}.fg` cover bindings, search, refs, nested and root boundaries. |
| P3.9 | The Chromium harness runs `tests/dom/tour.fg` and `examples/todomvc/test.dom`; the latter names the persistence and route-loading exclusions. See [performance measurements](../performance.md) for the independent size and speed gates. |

## Out of scope

Routing, `Resource`, `Store`, CSS (Phase 4); HMR (Phase 7).
