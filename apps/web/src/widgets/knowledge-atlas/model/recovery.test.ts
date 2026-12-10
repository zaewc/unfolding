import assert from "node:assert/strict";
import { test } from "node:test";
import { missingNotice, recoverFocus } from "./recovery.ts";

test("a missing focus returns to the full feature scope", () => {
  assert.equal(missingNotice(true, true), "요청한 대상이 이 snapshot에 없어 전체 기능 범위로 돌아왔습니다.");
});

test("a missing selection inside a valid focus only clears the selection", () => {
  assert.equal(missingNotice(true, false), "요청한 선택 대상이 이 snapshot에 없어 선택을 해제했습니다.");
});

test("nothing missing says nothing", () => {
  assert.equal(missingNotice(false, false), "");
});

// #441
const has = (id: string) => ["a", "b"].includes(id);

test("a missing focus returns to the last trail entry that still exists", () => {
  assert.deepEqual(recoverFocus("gone", ["a", "b", "gone-too"], has), { focus: "b", trail: ["a"], missing: true });
});

test("a missing focus with no remaining ancestor returns to the full feature scope", () => {
  assert.deepEqual(recoverFocus("gone", ["gone-too"], has), { focus: null, trail: [], missing: true });
  assert.deepEqual(recoverFocus("gone", [], has), { focus: null, trail: [], missing: true });
});

test("a valid or absent focus is kept and only unknown trail entries are dropped", () => {
  assert.deepEqual(recoverFocus("b", ["a", "gone"], has), { focus: "b", trail: ["a"], missing: false });
  assert.deepEqual(recoverFocus(null, ["a"], has), { focus: null, trail: ["a"], missing: false });
});

test("the notice names the parent scope it returned to", () => {
  assert.equal(missingNotice(true, true, "결제"), "요청한 대상이 이 snapshot에 없어 가장 가까운 남은 상위 범위 '결제'로 돌아왔습니다.");
});
