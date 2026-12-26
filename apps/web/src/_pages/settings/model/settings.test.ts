import assert from "node:assert/strict";
import { test } from "node:test";
import { codeConsentView, resultMessage } from "./settings.ts";

test("a success line needs the state read from the API to agree", () => {
  assert.equal(resultMessage("granted", true)?.tone, "status");
  assert.equal(resultMessage("granted", false), null);
  assert.equal(resultMessage("withdrawn", false)?.tone, "status");
  assert.equal(resultMessage("withdrawn", true), null);
  // Not read: no success either way, and no "state below" to compare with.
  assert.equal(resultMessage("granted", null), null);
  assert.equal(resultMessage("withdrawn", null), null);
  assert.ok(!resultMessage("unknown", null)?.text.includes("아래 상태"));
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
  const base = { noticeVersion: 3 };
  assert.equal(codeConsentView({ ...base, granted: true, available: true }), "granted");
  assert.equal(codeConsentView({ ...base, granted: true, available: false }), "granted-off");
  assert.equal(codeConsentView({ ...base, granted: false, available: true }), "open");
  assert.equal(codeConsentView({ ...base, granted: false, available: false }), "unavailable");
});
