import assert from "node:assert/strict";
import { test } from "node:test";
import { projectConsentView, resultMessage } from "./consent.ts";

test("a success line needs the state read from the API to agree", () => {
  assert.equal(resultMessage("granted", true)?.tone, "status");
  assert.equal(resultMessage("granted", false), null);
  assert.equal(resultMessage("withdrawn", false)?.tone, "status");
  assert.equal(resultMessage("withdrawn", true), null);
  // Not read: no success either way, and no "state below" to compare with.
  assert.equal(resultMessage("granted", null), null);
  assert.equal(resultMessage("withdrawn", null), null);
  assert.ok(!resultMessage("unknown", null)?.text.includes("아래 상태"));
  for (const result of ["unchecked", "user-consent", "no-access", "unknown"]) {
    assert.equal(resultMessage(result, false)?.tone, "alert", result);
  }
  for (const result of [undefined, "saved", ["granted"]]) {
    assert.equal(resultMessage(result, true), null);
  }
});

test("a consent stays withdrawable when the user's own consent is gone", () => {
  const view = (granted: boolean, userConsentUsable: boolean) =>
    projectConsentView({ granted, userConsentUsable, noticeVersion: null });
  assert.equal(view(true, true), "granted");
  assert.equal(view(true, false), "granted-blocked");
  assert.equal(view(false, true), "open");
  assert.equal(view(false, false), "needs-user-consent");
});
