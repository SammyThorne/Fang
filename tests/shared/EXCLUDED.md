# Viper programs not in the shared suite

The shared suite (`tests/shared/*.vi`) was refreshed against Viper's `tests/run` at commit `097264a`. Each program is copied unchanged, except that `tests/run/` in `# expect-stderr:` paths becomes `tests/shared/`. 56 of Viper's 99 programs run under Fang with identical output and exit status. The other 43 are listed below with the reason, grouped by what would bring them in.

Re-check this list whenever Viper's pinned rev is bumped or a Phase 1 task lands. See `README.md` for how.

## Different on purpose: 64-bit integers (decision F7)

| Program | Why |
|---|---|
| `numbers.vi`, `functions.vi`, `const_expressions.vi`, `dict_keys.vi` | Use `9223372036854775807` and 64-bit wrapping. Fang's `int` is exact only to ±(2^53 − 1), and debug builds panic when a result is not exact |
| `json_reader.vi` | Identical except one line, which decodes `9223372036854775807` into an `int`. Fang refuses that with a decode error (decision F19) |

## Server-only: not browser code (decision F3, `docs/stdlib-map.md`)

| Program | Server-only modules |
|---|---|
| `auth_google_flow.vi`, `auth_routes.vi`, `auth_setup.vi` | `auth`, `crypto`, `http` server, `io` |
| `config_env.vi`, `file_stats.vi`, `io_and_os.vi` | `config`, `io`, `os` |
| `crypto_module.vi` | `crypto` |
| `csrf_protection.vi`, `templates.vi`, `template_speed.vi` | `template`, `http` server |
| `http_*.vi` (14 programs), `https.vi`, `openapi_json.vi`, `openapi_unknown_scheme.vi`, `response_cache.vi`, `router_tree.vi`, `routing.vi`, `uuids.vi` | `http` server |
| `jobs_cron.vi`, `jobs_queues.vi`, `metrics_module.vi` | `jobs`, `metrics` |
| `migrations_sqlite.vi`, `sqlite_database.vi` | `sqlite`, `migrate` |
| `json_conformance.vi` | `io` (reads the JSONTestSuite files) |

## Different on purpose: tasks share one stack

| Program | Why |
|---|---|
| `stack_overflow_task.vi` | Fang ends the program with status 101 as Viper does, but its message can't name `VIPER_TASK_STACK`: JS tasks have no stack of their own to size (decision F20) |
