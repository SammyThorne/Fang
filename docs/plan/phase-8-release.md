# Phase 8: Hardening and 1.0

**Needs:** Phases 4, 5, 6 and 7. **Size:** M. **Spec sections:** all; `#status` is rewritten at the end.

## Goal

Fang 1.0: safe by default, fast and small, accessible markup by default, documented, with the spec frozen at v1 and a process for keeping it in step with Viper.

## Tasks

### P8.1: Security review
- Audit escaping and URL sanitising in every hole position.
- Check CSP compatibility: no `eval`, no inline scripts or styles in output, and a strict-CSP Playwright test.
- Lint for `unsafe_html` use.
- Fuzz the markup parser and the CSS scoper (`cargo-fuzz`, "never panics").
- **Acceptance:** findings are fixed or recorded with reasons, and the fuzzers run nightly.

### P8.2: Performance and size budgets
- Set CI budgets: runtime size for counter and TodoMVC, js-framework-benchmark keyed results, and compile time for `examples/notes`.
- Tree-shake runtime features an app doesn't use (router, resources, stores).
- **Acceptance:** budgets are enforced in CI, and the numbers are in `docs/performance.md`.

### P8.3: Accessibility lints
- Warnings (`W09xx`, new codes recorded in F10) for:
  - `img` without `alt`
  - form controls without labels
  - `button` without `type` inside forms
  - click handlers on non-interactive elements without a `role` and keyboard handler
- **Acceptance:** UI tests, and the examples are clean.

### P8.4: Documentation
- Spec page review: every example on it is extracted and compiled by a test (like Viper's `guide.rs`), so the page can't rot.
- Add a "Fang by example" guide, the error reference, and one backend guide per backend with its full-stack example.
- **Acceptance:** the doc-example test passes, and every spec code block is either covered or marked as a fragment.

### P8.5: Viper sync process
- A CI job builds Fang against the latest Viper `main` weekly and opens an issue when it breaks.
- Document in `docs/building.md` how to bump the pinned rev and rerun the differential suite.
- **Acceptance:** the job exists and has run once.

### P8.6: Release
- Freeze spec v1: remove "draft", and update `#status` to describe what is in 1.0 and what isn't.
- Write release notes, an install script, and versioned binaries for Linux x86-64. Add other platforms only if Viper's front end and Node support them.
- **Acceptance:** a fresh machine follows `#install` and builds `examples/notes`.

## Exit criteria

- [x] Every task's acceptance line holds, except that the nightly jobs (fuzzers, keyed budget) exist but had not run yet when 1.0.0 was tagged.
- [x] The spec is frozen at v1.
- [x] The release is tagged.
