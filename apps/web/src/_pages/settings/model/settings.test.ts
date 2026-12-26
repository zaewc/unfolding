import assert from "node:assert/strict";
import { test } from "node:test";
import { codeConsentView, resultMessage } from "./settings.ts";

test("a success line needs the state read from the API to agree", () => {
  assert.equal(resultMessage("granted", true)?.tone, "status");
  assert.equal(resultMessage("granted", false), null);
  assert.equal(resultMessage("withdrawn", false)?.tone, "status");
  assert.equal(resultMessage("withdrawn", true), null);
});

test("every other result is an alert and unknown values are ignored", () => {
  for (const result of ["unchecked", "grant-refused", "withdraw-refused", "unknown"]) {
    assert.equal(resultMessage(result, false)?.tone, "alert", result);
  }
  for (const result of [undefined, "saved", ["granted"]]) {
    assert.equal(resultMessage(result, true), null);
  }
});

test("a consent can be withdrawn while the switch is off, but not given", () => {
  const base = { usable: false, noticeVersion: 3 };
  assert.equal(codeConsentView({ ...base, granted: true, available: true }), "granted");
  assert.equal(codeConsentView({ ...base, granted: true, available: false }), "granted-off");
  assert.equal(codeConsentView({ ...base, granted: false, available: true }), "open");
  assert.equal(codeConsentView({ ...base, granted: false, available: false }), "unavailable");
});
