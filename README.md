# Fang

A statically typed frontend language with Python's syntax. It compiles to HTML, CSS and JavaScript and shares its syntax, types and front end with [Viper](https://github.com/SammyThorne/new_language), so a full-stack app is written in one language family.

```python
@component
struct Counter:
    label: str
    priv count: int = 0

impl Counter:
    def bump(self):
        self.count += 1

    def render(self) -> Html:
        return f"<button on:click={self.bump}>{self.label}: {self.count}</button>"
```

**Status:** the compiler checks, builds and runs programs. Typed markup and reactive components power the [TodoMVC example](examples/todomvc/). See the [phase handoff](docs/plan/README.md) for validation status and remaining work, and [building instructions](docs/building.md) to try it.

| Document | What it is |
|---|---|
| [docs/spec/index.html](docs/spec/index.html) | The language reference (draft v0), and the source of truth for behaviour |
| [docs/plan/](docs/plan/README.md) | The phased implementation plan, written for agents to execute |
| [docs/plan/decisions.md](docs/plan/decisions.md) | Decision records |
| [AGENTS.md](AGENTS.md) | How agents work in this repository |
| [docs/research/](docs/research/2026-11-29-initial-research.md) | The original research (historical) |
