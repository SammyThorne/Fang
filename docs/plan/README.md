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
| [0](phase-0-foundations.md) | Foundations: workspace, shared front end, test harness | — | S | not started |
| [1](phase-1-core-to-js.md) | Core language to JavaScript (no DOM) | 0 | L | not started |
| [2](phase-2-markup.md) | Markup f-strings and static rendering | 1 | M | not started |
| [3](phase-3-reactivity.md) | Components and fine-grained reactivity | 2 | L | not started |
| [4](phase-4-app-layer.md) | Routing, data, shared state, forms, styles | 3 | M | not started |
| [5](phase-5-backends.md) | Backend interop and server rendering | 4 | M | not started |
| [6](phase-6-js-interop.md) | Calling JavaScript libraries | 1 (3 for DOM-typed externs) | S | not started |
| [7](phase-7-tooling.md) | Dev server, LSP, formatter, test runner | 2 (parts need 3/4) | M | not started |
| [8](phase-8-release.md) | Hardening and 1.0 | 4, 5, 6, 7 | M | not started |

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

_(empty)_
