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

Install it on Linux (x86-64), with Node.js 20 or newer, once there is a release:

```bash
curl -fsSL https://github.com/SammyThorne/Fang/releases/latest/download/install.sh | sh
```

```bash
fang new hello && cd hello && fang dev
```

Elsewhere, [build it](docs/building.md). The [examples](examples/README.md) have apps of several sizes, also with five backends.

| Document | What it is |
|---|---|
| [docs/spec/index.html](docs/spec/index.html) | The language reference (v1), and the source of truth for behaviour |
| [docs/guides/](docs/guides/README.md) | Fang by example, and a guide for each backend |
| [docs/errors.md](docs/errors.md) | Every error and warning, with its fix |
| [docs/releases/](docs/releases/) | Release notes, such as [1.0.1](docs/releases/1.0.1.md) |
| [docs/security.md](docs/security.md), [docs/performance.md](docs/performance.md) | What is guarded against, and the size and speed budgets |
| [docs/plan/](docs/plan/README.md) | The phased implementation plan, written for agents to execute |
| [docs/plan/decisions.md](docs/plan/decisions.md) | Decision records |
| [AGENTS.md](AGENTS.md) | How agents work in this repository |
| [docs/research/](docs/research/2026-11-29-initial-research.md) | The original research (historical) |
