# Performance

## Budgets that CI enforces (P8.2)

`node bench/budgets.mjs target/release/fang` runs in CI's `budgets` job on every push, and `node bench/keyed.mjs` in the nightly workflow (F46).

| Budget | Limit | 1 December 2026 |
|---|---:|---:|
| Runtime of `tests/dom/counter.fg`, gzip | 7,500 bytes | 7,310 |
| Runtime of `examples/todomvc/app.fg`, gzip | 10,000 bytes | 9,985 |
| Router, store, resource and request code in either | none | none |
| Compiling `examples/notes`, release compiler, median of 21 | 100 ms | 18 ms |
| Any keyed operation, Fang's time over Solid's | 1.50 | see below |

TodoMVC's runtime is 15 bytes under its limit, so a change to the runtime that it uses will need something else made smaller.

**Keyed, for 1.0.** Two local runs of `bench/keyed.mjs` were stopped before the end. The one that measured both frameworks got through four operations: create 1k 75.4 against 63.1 ms (1.19), replace 1k 84.7 against 71.8 (1.18), update every tenth row 46.8 against 45.4 (1.03), select 9.8 against 9.8 (1.00). The other five were last compared at the end of Phase 3, below, and the nightly job compares all nine. Both frameworks took longer than in the table below, measured on another day; the ratios are what the budget compares.


## Output size

The sizes at the end of Phase 4. Measured on 2026-11-30 with `FANG_RELEASE=1` (tree shaking and short names on),
at the end of Phase 4, using the published Viper dialect at `a1eaa93`. Sizes are bytes, not KiB.

| Program | Runtime JS | Runtime gzip | Whole JS | Whole gzip |
|---|---:|---:|---:|---:|
| `tests/dom/counter.fg` | 22,891 | 7,307 | 25,758 | 8,131 |
| `examples/todomvc/app.fg` | 31,431 | 9,987 | 57,524 | 15,618 |

The 10,000-byte TodoMVC limit applies to the **shipped runtime**, not the whole
app (F28). Compress each part independently; do not subtract two gzip sizes.
The runtime is the prefix of the release file through its final extern-table
registration (`Object.assign(RT_EXTERNS, RT_MARKUP_EXTERNS)` before renaming).
To reproduce with Python 3:

```python
import gzip, os, re, subprocess

for app in ("tests/dom/counter.fg", "examples/todomvc/app.fg"):
    js = subprocess.check_output(
        ["target/debug/fang", "build", app, "--emit=js"],
        env={**os.environ, "FANG_RELEASE": "1"},
    )
    registrations = list(re.finditer(rb"^Object\.assign\(\$\w+, \$\w+\);\n", js, re.M))
    runtime = js[:registrations[-1].end()]
    print(app, *(n for part in (runtime, js)
                 for n in (len(part), len(gzip.compress(part, compresslevel=9, mtime=0)))))
```

## Keyed benchmark

Use the [benchmark entry's instructions](../bench/js-framework-benchmark/README.md).
Compare the median `values.total` (script and paint together) for the nine
keyed CPU operations on the same machine. A ratio above 1.50 on any operation
misses the Phase 3 target; an average is not a substitute.

The entry uses keyed `TableRow` components. The table owns row order and each
component binds its own cells and handlers. The driver's `isKeyed` check
verified node identity for create/replace, remove and swap in Chromium.

Closeout measurements including the final branch-binding patch, in milliseconds
(15 samples per operation, `js-framework-benchmark` `0f4e789`, SolidJS 1.9.3,
Chromium 156.0.8078.79, Node 22.23.5, AMD Ryzen 7 9800X3D):

| Operation | Fang | Solid | Fang/Solid |
|---|---:|---:|---:|
| Create 1k | 49.8 | 42.1 | 1.18 |
| Replace 1k | 53.4 | 44.6 | 1.20 |
| Update every tenth row | 16.4 | 19.6 | 0.84 |
| Select | 5.6 | 5.7 | 0.98 |
| Swap | 23.2 | 23.3 | 1.00 |
| Remove one | 20.9 | 19.2 | 1.09 |
| Create 10k | 552.5 | 471.2 | 1.17 |
| Append 1k | 57.7 | 46.1 | 1.25 |
| Clear | 21.2 | 16.2 | 1.31 |

## Dev server

`node bench/dev.mjs COMPILER` starts `fang dev` on a copy of `examples/notes` with
Vite's cache emptied, and edits the sign-in button's text. Release compiler,
Node 22.23.5, Chromium 156, AMD Ryzen 7 9800X3D, medians of 5 starts and 25
edits. Installing Vite, which happens once per machine, is not counted.

| | Target | Median | Worst |
|---|---:|---:|---:|
| Cold start until `ready` | | 79 ms | 84 ms |
| Cold start until the page shows its data | 2,000 ms | 206 ms | 213 ms |
| Saved edit until the page shows it | 300 ms | 18 ms | 36 ms |
