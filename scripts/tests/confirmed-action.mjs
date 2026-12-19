import assert from "node:assert/strict";
import { runConfirmedAction } from "../../src/confirmed-action.ts";

let armed = null;
const calls = [];
const invoke = async (...args) => { calls.push(args); };
const setArmed = (key) => { armed = key; };
const enter = (repeat = false) => runConfirmedAction(
  "bin:b1", armed, repeat, setArmed, () => invoke("purge_bin", { id: "b1", confirmed: true }),
);
await enter();
await enter(true);
assert.equal(calls.length, 0);
setArmed(null); // Escape closes the menu.
await enter();
assert.equal(calls.length, 0);
await enter();
assert.deepEqual(calls, [["purge_bin", { id: "b1", confirmed: true }]]);
assert.equal(armed, null);
