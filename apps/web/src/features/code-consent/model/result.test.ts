import assert from "node:assert/strict";
import { test } from "node:test";
import { afterWrite, bothChecked } from "./result.ts";

test("needs both boxes and the notice version on the screen", () => {
  assert.equal(bothChecked({ consent: "3", age: "yes" }, 3), true);
  for (const form of [
    { consent: null, age: "yes" },
    { consent: "3", age: null },
    { consent: "2", age: "yes" },
    { consent: "on", age: "yes" },
    { consent: "3", age: "on" },
  ]) {
    assert.equal(bothChecked(form, 3), false, JSON.stringify(form));
  }
});

test("only a saved write reports success", () => {
  assert.equal(afterWrite("grant", "saved"), "/settings?result=granted");
  assert.equal(afterWrite("withdraw", "saved"), "/settings?result=withdrawn");
  assert.equal(afterWrite("grant", "refused"), "/settings?result=grant-refused");
  assert.equal(afterWrite("withdraw", "refused"), "/settings?result=withdraw-refused");
  assert.equal(afterWrite("grant", "unknown"), "/settings?result=unknown");
  assert.equal(afterWrite("withdraw", "signed-out"), "/settings");
});
