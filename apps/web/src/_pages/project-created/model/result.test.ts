import assert from "node:assert/strict";
import { test } from "node:test";
import { readProjectId, readResult, RESULT_COPY } from "./result.ts";

test("reads only known results and well-formed project ids", () => {
  for (const key of Object.keys(RESULT_COPY)) {
    assert.equal(readResult(key), key);
  }
  for (const bad of [undefined, "", "ready", "toString", ["created"]]) {
    assert.equal(readResult(bad), null, String(bad));
  }
  const id = "11111111-2222-4333-8444-555555555555";
  assert.equal(readProjectId(id), id);
  for (const bad of [undefined, "", "../x", `${id}/analysis`, [id]]) {
    assert.equal(readProjectId(bad), null, String(bad));
  }
});

test("never claims the analysis is ready", () => {
  for (const { title, body } of Object.values(RESULT_COPY)) {
    assert.doesNotMatch(`${title} ${body}`, /분석(이)? (완료|준비)/);
  }
});
