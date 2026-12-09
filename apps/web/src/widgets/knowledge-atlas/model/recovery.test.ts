import assert from "node:assert/strict";
import { test } from "node:test";
import { missingNotice } from "./recovery.ts";

test("a missing focus returns to the full feature scope", () => {
  assert.equal(missingNotice(true, true), "요청한 대상이 이 snapshot에 없어 전체 기능 범위로 돌아왔습니다.");
});

test("a missing selection inside a valid focus only clears the selection", () => {
  assert.equal(missingNotice(true, false), "요청한 선택 대상이 이 snapshot에 없어 선택을 해제했습니다.");
});

test("nothing missing says nothing", () => {
  assert.equal(missingNotice(false, false), "");
});
