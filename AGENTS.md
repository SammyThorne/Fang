# Working on Fang (for agents)

Fang is a statically typed, Python-syntax frontend language that compiles to HTML, CSS and JavaScript. It shares its syntax, type system and front-end crates with Viper ([SammyThorne/new_language](https://github.com/SammyThorne/new_language)).

## Start here

1. **[docs/plan/README.md](docs/plan/README.md)** has the phase table, its status, and how to execute a phase.
2. **[docs/plan/decisions.md](docs/plan/decisions.md)** has the decisions you must follow (F1–F13 so far).
3. **[docs/spec/index.html](docs/spec/index.html)** describes how the language behaves. It is the source of truth (F11).
4. The phase file you were asked to execute, read in full before writing code.

If you weren't told which phase to work on, take the lowest-numbered phase whose "Needs" are all `done` and whose status is `not started`. If none qualifies, report that and stop.

## Rules

- **Follow the decisions.** If a task seems to need reversing one, stop and write the conflict in the plan's handoff log for the user to decide.
- **Spec and code move together.** A behaviour change updates `docs/spec/index.html` and adds a test, both in the same commit.
- **No invented scope.** Do what the phase file says. Note ideas for later in the handoff log instead of building them. No migration tooling for other frameworks (F9).
- **Commits:**
  - one or more per task, with the message starting with the task id, e.g. `P2.3: check unknown attributes`
  - don't rewrite history on `main`
  - don't push unless the user asked you to
- **Names:** don't spell "Fang" or ".fg" in Rust sources outside the names crate (F1).
- **Pinned tools:** pin every npm and Cargo dependency to an exact version. Record new heavyweight dependencies as decisions.

## Upstream changes (tasks marked [upstream])

Fang's parser and type checker live in the Viper repository (F3). For a task marked **[upstream]**:

1. Clone or update `new_language` next to this repo (`../new_language`). Make the change there behind the `Fang` dialect so Viper's behaviour is unchanged.
2. Run Viper's full test suite there (`make test`). It must pass.
3. Commit there with a message naming the Fang task (`Fang P2.1: markup AST behind Dialect::Fang`). Push or open a PR only if the user has asked you to; otherwise tell them the commit is waiting.
4. While the change is local, develop against it with the `[patch]` override in `.cargo/config.toml` (git-ignored; see `docs/building.md`).
   - Upstream work goes on Viper's `fang-dialect` branch.
   - Once the user has had it pushed, bump the pinned `rev` in Fang's `Cargo.toml` and remove the override.
5. If Viper's own docs describe something you changed (Viper `docs/01`, `02`, `03`, `errors.md`), update them in the same Viper commit.

## Parallel work

Phases 6 and 7 can run in their own sessions alongside 3–5. Each phase file names its files. Two sessions must never edit the same files. Upstream work in `new_language` is serialised: only one session at a time changes the shared front end.

## Finishing a phase

Check every exit criterion in the phase file, then:
- update the spec page
- set the phase status to `done (<commit>)` in `docs/plan/README.md`
- add a handoff-log entry: what was done, what deviated, what the next phase needs to know
