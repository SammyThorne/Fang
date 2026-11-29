# Shared conformance suite (P1.11)

Programs from Viper's `tests/run`, run by `fang run` and checked against the same `# expect:` lines that Viper's own test suite checks. If both compilers pass, they agree on that program's behaviour.

- `cargo test -p fang_cli --test programs shared_programs` runs them, in debug and release builds.
- Viper's expectations are in each file, so Viper doesn't need to be installed to run the suite.
- [EXCLUDED.md](EXCLUDED.md) lists every Viper program that isn't here, and why.

## Refreshing from Viper

After bumping Viper's pinned rev in `Cargo.toml`:

1. Check out Viper at that rev, then run `scripts/refresh-shared.sh <viper checkout> --copy`. It reports every program and copies the passing ones here, with `tests/run/` changed to `tests/shared/` in their `# expect-stderr:` lines.
2. Copy any module folders they import, such as `calc/`.
3. Update `EXCLUDED.md` from the script's FAIL lines.
