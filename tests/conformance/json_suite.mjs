// JSONTestSuite against Fang's JSON reader, the counterpart of Viper's
// tests/conformance/json_suite.vi. Not run by CI: the suite is a download.
//
//   git clone https://github.com/nst/JSONTestSuite /tmp/JSONTestSuite
//   node tests/conformance/json_suite.mjs /tmp/JSONTestSuite/test_parsing
//
// Each file is read as UTF-8 (a file that is not valid UTF-8 is rejected, as Viper's
// `io.read_file` rejects it, and a byte-order mark is kept), then parsed as a `json.Value`,
// as `json.parse` does.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { RtJsonReader, rt_json_read, RT_FAIL, RtDict, RT_T } from "../../runtime/src/rt.js";

// `json.Value`'s descriptor, as the compiler generates it for the json module.
const Value = { k: "enum", name: "Value", jsonValue: true, variants: [] };
Value.variants = [
  ["Null", []],
  ["Bool", [["value", RT_T.bool, "value"]]],
  ["Int", [["value", RT_T.int, "value"]]],
  ["Float", [["value", RT_T.float, "value"]]],
  ["Str", [["value", RT_T.str, "value"]]],
  ["Array", [["items", { k: "list", elem: Value }, "items"]]],
  ["Object", [["fields", { k: "dict", key: RT_T.str, val: Value }, "fields"]]],
];
void RtDict;

const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/** Whether `json.parse` accepts the file. */
function accepts(path) {
  let text;
  try {
    text = decoder.decode(readFileSync(path));
  } catch {
    return false;
  }
  const r = new RtJsonReader(text);
  const value = rt_json_read(r, Value);
  return r.finish() && value !== RT_FAIL;
}

const dir = process.argv[2];
if (!dir) {
  console.error("usage: node tests/conformance/json_suite.mjs <JSONTestSuite/test_parsing>");
  process.exit(2);
}
const counts = { y: [0, 0], n: [0, 0], i: [0, 0] }; // [accepted, rejected]
const failures = [];
const acceptedI = [];
for (const name of readdirSync(dir).filter((n) => n.endsWith(".json")).sort()) {
  const kind = name[0];
  if (!(kind in counts)) continue;
  let ok;
  try {
    ok = accepts(join(dir, name));
  } catch (error) {
    failures.push(`CRASH ${name}: ${error}`);
    continue;
  }
  counts[kind][ok ? 0 : 1]++;
  if (kind === "y" && !ok) failures.push(`FAIL ${name}: should have been accepted`);
  if (kind === "n" && ok) failures.push(`FAIL ${name}: should have been rejected`);
  if (kind === "i" && ok) acceptedI.push(name);
}
console.log(`y_: ${counts.y[0]} of ${counts.y[0] + counts.y[1]} accepted`);
console.log(`n_: ${counts.n[1]} of ${counts.n[0] + counts.n[1]} rejected`);
console.log(`i_: ${counts.i[0]} accepted, ${counts.i[1]} rejected`);
for (const name of acceptedI) console.log(`  accepted ${name}`);
for (const line of failures) console.log(line);
process.exitCode = failures.length > 0 ? 1 : 0;
