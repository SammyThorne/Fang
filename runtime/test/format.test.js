// Runtime unit tests: `npm test` in runtime/ (node --test). Expected values are what CPython
// and Viper print.
import { test } from "node:test";
import assert from "node:assert/strict";
import { rt_float_repr, rt_fmt_float, rt_fmt_int, rt_fmt_str, rt_slen, rt_sslice, rt_str_repr } from "../src/rt.js";

test("float repr matches Python", () => {
  const cases = [
    [0.1, "0.1"], [1.0, "1.0"], [-0.0, "-0.0"], [1e16, "1e+16"], [1e15, "1000000000000000.0"],
    [0.0001, "0.0001"], [0.00001, "1e-05"], [1.5e-7, "1.5e-07"], [123.456, "123.456"],
    [Infinity, "inf"], [-Infinity, "-inf"], [NaN, "nan"], [2.5e300, "2.5e+300"], [1 / 3, "0.3333333333333333"],
  ];
  for (const [x, text] of cases) assert.equal(rt_float_repr(x), text, String(x));
});

test("fixed and scientific round half to even on the exact value", () => {
  assert.equal(rt_fmt_float(0.125, ".2f"), "0.12");
  assert.equal(rt_fmt_float(0.375, ".2f"), "0.38");
  assert.equal(rt_fmt_float(2.675, ".2f"), "2.67"); // 2.675 is slightly below in binary
  assert.equal(rt_fmt_float(1234.5, ",.2f"), "1,234.50");
  assert.equal(rt_fmt_float(7, ".3e"), "7.000e+00");
  assert.equal(rt_fmt_float(0.5, ".0f"), "0");
  assert.equal(rt_fmt_float(1.5, ".0f"), "2");
  assert.equal(rt_fmt_float(0.25, "%"), "25.000000%");
  assert.equal(rt_fmt_float(1234567.0, "g"), "1.23457e+06");
  assert.equal(rt_fmt_float(0.0001234, ".3"), "0.000123");
});

test("integer and string specs", () => {
  assert.equal(rt_fmt_int(1234567, ","), "1,234,567");
  assert.equal(rt_fmt_int(255, "#x"), "0xff");
  assert.equal(rt_fmt_int(-42, "+06d"), "-00042");
  assert.equal(rt_fmt_int(5, "*^7"), "***5***");
  assert.equal(rt_fmt_str("ab", ">4"), "  ab");
  assert.equal(rt_fmt_str("abcdef", ".3"), "abc");
});

test("strings use UTF-8 byte offsets", () => {
  assert.equal(rt_slen("café"), 5);
  assert.equal(rt_sslice("café", 0, 3), "caf");
  assert.equal(rt_sslice("café", 3, 5), "é");
  assert.equal(rt_str_repr("it's"), '"it\'s"');
  assert.equal(rt_str_repr("a\nb"), "'a\\nb'");
});
