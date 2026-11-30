# js-framework-benchmark entry

Fang's implementation of [js-framework-benchmark](https://github.com/krausest/js-framework-benchmark) (keyed): `src/Main.fg`. Results are in [docs/performance.md](../../docs/performance.md).

## Running it

The benchmark lives in its own clone, next to this repository. Link this folder in as `frameworks/keyed/fang`, then build it with the Fang compiler:

```bash
git clone --depth 1 https://github.com/krausest/js-framework-benchmark.git ../js-framework-benchmark
```

```bash
ln -s "$PWD/bench/js-framework-benchmark" ../js-framework-benchmark/frameworks/keyed/fang
```

```bash
(cd bench/js-framework-benchmark && FANG="$PWD/../../target/debug/fang" npm run build-prod)
```

Install the benchmark's server and driver. `--ignore-scripts` skips the browser downloads; the driver uses the Chromium you already have.

```bash
(cd ../js-framework-benchmark/server && npm ci --ignore-scripts)
```

```bash
(cd ../js-framework-benchmark/webdriver-ts && npm ci --ignore-scripts && npm run compile)
```

Build the frameworks to compare with (`npm ci && npm run build-prod` in `frameworks/keyed/solid`), start the server (`npm start` in `server`), and run the CPU benchmarks:

```bash
cd ../js-framework-benchmark/webdriver-ts && npm run bench -- --headless --chromeBinary /usr/bin/chromium --benchmark 01_ 02_ 03_ 04_ 05_ 06_ 07_ 08_ 09_ --framework keyed/fang keyed/solid
```

Each result is in `webdriver-ts/results/<framework>_<benchmark>.json`; the number reported is the median `total` (script and paint, in ms). `npm run isKeyed keyed/fang` checks that the implementation is keyed.

## Notes

- The labels come from a small Park–Miller generator in `Main.fg`, since Fang has no `random` module yet.
- `package-lock.json` is empty: Fang's entry has no npm dependencies, but the benchmark's server only lists frameworks that have one.
