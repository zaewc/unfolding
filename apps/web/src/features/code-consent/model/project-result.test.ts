import assert from "node:assert/strict";
import { test } from "node:test";
import { afterProjectWrite } from "./project-result.ts";

test("only a saved write reports success, and a gone project is left to the page", () => {
  assert.equal(afterProjectWrite("p", "grant", "saved"), "/projects/p/consent?result=granted");
  assert.equal(afterProjectWrite("p", "withdraw", "saved"), "/projects/p/consent?result=withdrawn");
  for (const outcome of ["user-consent", "no-access", "unknown"] as const) {
    assert.equal(afterProjectWrite("p", "grant", outcome), `/projects/p/consent?result=${outcome}`);
  }
  assert.equal(afterProjectWrite("p", "withdraw", "no-access"), "/projects/p/consent?result=unknown");
  for (const outcome of ["signed-out", "not-found", "deleting"] as const) {
    assert.equal(afterProjectWrite("p", "withdraw", outcome), "/projects/p/consent");
  }
});
