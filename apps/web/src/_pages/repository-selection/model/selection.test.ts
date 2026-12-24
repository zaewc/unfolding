import assert from "node:assert/strict";
import { test } from "node:test";
import { CONSENT_NOT_SAVED, CREATE_ERRORS, listProblem, readCreateError, readCursor, readIntegration, retryPath } from "./selection.ts";

test("reads only well-formed ids, cursors and error codes", () => {
  assert.equal(readIntegration("0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c"), "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c");
  for (const bad of ["", "123", "../x", "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c/x"]) {
    assert.equal(readIntegration(bad), null, bad);
  }
  assert.equal(readCursor("abc_DEF-1="), "abc_DEF-1=");
  for (const bad of [undefined, "", "a b", "a&b=c", ["abc"], "x".repeat(257)]) {
    assert.equal(readCursor(bad), null, String(bad));
  }
  for (const code of Object.keys(CREATE_ERRORS)) {
    assert.equal(readCreateError(code), code);
  }
  assert.equal(readCreateError("conflict"), null);
  assert.equal(readCreateError("toString"), null);
  assert.equal(readCreateError(["forbidden"]), null);
});

test("a refused consent is not reported as a failed creation or an access problem", () => {
  assert.equal(readCreateError(CONSENT_NOT_SAVED.code), null);
  assert.match(CONSENT_NOT_SAVED.title, /프로젝트는 유지되지만 이번 AI 전송 동의는 저장되지 않았어요/);
  assert.doesNotMatch(CONSENT_NOT_SAVED.body, /GitHub|재인증/);
  assert.match(CREATE_ERRORS.forbidden, /재인증/);
});

test("list failures point to a recovery that can work", () => {
  assert.equal(listProblem({ kind: "unavailable" }).next, "retry");
  assert.equal(listProblem({ kind: "invalid" }).next, "retry");
  assert.equal(listProblem({ kind: "forbidden" }).next, "reconnect");
  assert.equal(listProblem({ kind: "deleting" }).next, "reconnect");
  assert.equal(listProblem({ kind: "not-found" }).next, "reconnect");
  assert.equal(listProblem({ kind: "rate-limited" }).next, "retry");
  assert.equal(listProblem({ kind: "signed-out" }).next, "sign-in");
});

test("retrying a failed list keeps its page and the refused consent", () => {
  assert.equal(retryPath("/here", null, false), "/here");
  assert.equal(retryPath("/here", "abc=", false), "/here?cursor=abc%3D");
  assert.equal(retryPath("/here", null, true), `/here?error=${CONSENT_NOT_SAVED.code}`);
  assert.equal(retryPath("/here", "abc", true), `/here?cursor=abc&error=${CONSENT_NOT_SAVED.code}`);
});
