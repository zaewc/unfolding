import assert from "node:assert/strict";
import { test } from "node:test";
import { returnLabel } from "./lesson.ts";

test("the return label names the destination", () => {
  assert.equal(returnLabel("/projects/p-1/features/f-1?trace=t"), "기능 흐름으로 돌아가기");
  assert.equal(returnLabel("/projects/p-1?focus=f-1"), "프로젝트 지식 지도로 돌아가기");
});
