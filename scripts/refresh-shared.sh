#!/usr/bin/env bash
# Run every Viper test program through fang and report which ones match Viper's expectations.
#
#   scripts/refresh-shared.sh <viper checkout> [--copy]
#
# Programs that import server-only modules (docs/stdlib-map.md) or need `# args:` are skipped;
# `# env:` lines are set for the run. With --copy, passing programs are copied into tests/shared/ (with `tests/run/` in their
# stderr expectations changed to `tests/shared/`); copy any module folders they import by hand.
set -u
viper=${1:?usage: scripts/refresh-shared.sh <viper checkout> [--copy]}
copy=${2:-}
here=$(cd "$(dirname "$0")/.." && pwd)
fang="$here/target/debug/fang"
(cd "$here" && cargo build -q) || exit 1
server='^(import|from) (http|postgres|sqlite|redis|os|io|jobs|migrate|auth|config|metrics|trace|template|crypto)\b'
err=$(mktemp)
pass=0; fail=0; skip=0
cd "$viper" || exit 1
for path in tests/run/*.vi; do
  f=$(basename "$path")
  if grep -qE "$server" "$path" || grep -q '^# args:' "$path"; then skip=$((skip + 1)); continue; fi
  envs=$(grep '^# env:' "$path" | sed 's/^# env: *//' | tr '\n' ' ')
  expected=$(grep '^# expect:' "$path" | sed 's/^# expect: \{0,1\}//')
  code=$(grep '^# expect-exit:' "$path" | sed 's/# expect-exit: *//'); code=${code:-0}
  actual=$(env $envs timeout 20 "$fang" run "$path" 2>"$err"); status=$?
  missing=0
  while IFS= read -r line; do grep -qF -- "$line" "$err" || missing=1; done \
    < <(grep '^# expect-stderr:' "$path" | sed 's/^# expect-stderr: \{0,1\}//')
  if [ "$actual" == "$expected" ] && [ "$status" == "$code" ] && [ $missing == 0 ]; then
    pass=$((pass + 1)); echo "pass  $f"
    if [ "$copy" == "--copy" ]; then sed 's#tests/run/#tests/shared/#g' "$path" > "$here/tests/shared/$f"; fi
  else
    fail=$((fail + 1)); echo "FAIL  $f (exit $status, expected $code): $(head -c 160 "$err" | tr '\n' ' ')"
  fi
done
rm -f "$err"
echo "passed $pass, failed $fail, skipped $skip (server-only or needs args)"
