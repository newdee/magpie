import assert from "node:assert/strict";
import { setLang, tf } from "../../src/i18n.ts";

setLang("en");
for (const name of ["report.txt", "{dir}.txt"]) {
  assert.equal(tf("{name} in {dir}", { name, dir: "/tmp" }), name + " in /tmp");
}
