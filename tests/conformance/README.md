# Conformance suites

Public suites run by hand. They're downloads, so they aren't vendored and CI doesn't run them.

## JSONTestSuite

```bash
git clone https://github.com/nst/JSONTestSuite /tmp/JSONTestSuite
node tests/conformance/json_suite.mjs /tmp/JSONTestSuite/test_parsing
```

The script reads each file as UTF-8 and parses it as a `json.Value`, the same way Viper's `tests/conformance/json_suite.vi` does. A file that isn't valid UTF-8 is rejected, and a byte-order mark is kept. It prints the accepted and rejected counts for `y_` (must accept), `n_` (must reject) and `i_` (either), and a `FAIL` line for each wrong answer.

### Results

2026-11-29, JSONTestSuite commit `1ef36fa`, the same commit as Viper's run in its `docs/07`:

| Files | Fang | Viper |
|---|---|---|
| `y_` (95) | 95 accepted | 95 accepted |
| `n_` (188) | 188 rejected | 188 rejected |
| `i_` (35) | 6 accepted, 29 rejected | 6 accepted, 29 rejected |

The six accepted `i_` files are the out-of-range numbers (`i_number_double_huge_neg_exp`, `i_number_real_underflow`, `i_number_too_big_neg_int`, `i_number_too_big_pos_int`, `i_number_very_big_negative_int`) and `i_structure_500_nested_arrays`. Viper accepts the same kinds.
