import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../docs/site.js", import.meta.url), "utf8");
const calc = source.slice(source.indexOf("function fmtNum"), source.indexOf("const qi ="));
const evaluate = runInNewContext(calc + "\nevalExpr");
assert.equal(evaluate("-2-3").value, "-5");
assert.equal(evaluate("0xff + 1").value, "256");
assert.equal(evaluate("0x8000000000000000"), null);
assert.equal(evaluate("0b" + "1".repeat(64)), null);
assert.equal(evaluate("1/0"), null);
assert.equal(evaluate("0.0078125 m to m").value, "0.007813 m");
assert.equal(evaluate("-0.0078125 m to m").value, "-0.007813 m");
assert.ok(!evaluate("1e305 m to m").value.includes("Infinity"));
