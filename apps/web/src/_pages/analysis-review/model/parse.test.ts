import assert from "node:assert/strict";
import { test } from "node:test";
import { parseOverride } from "./parse.ts";

const base = { targetId: "f-1", seenName: "로그인" };

test("every command kind keeps only its own fields", () => {
  assert.deepEqual(parseOverride({ ...base, kind: "accept", extra: 1 }), { ...base, kind: "accept" });
  assert.deepEqual(parseOverride({ ...base, kind: "rename", name: "인증" }), { ...base, kind: "rename", name: "인증" });
  assert.deepEqual(parseOverride({ ...base, kind: "merge", intoId: "f-2" }), { ...base, kind: "merge", intoId: "f-2" });
  assert.deepEqual(parseOverride({ ...base, kind: "wrong", note: "안 씀" }), { ...base, kind: "wrong", note: "안 씀" });
});

test("a missing or mistyped field, an unknown kind or a non-object is refused", () => {
  for (const input of [null, "x", 1, [], {}, { ...base, kind: "rename" }, { ...base, kind: "rename", name: 3 },
    { ...base, kind: "merge" }, { ...base, kind: "wrong", note: null }, { ...base, kind: "delete" },
    { targetId: 1, seenName: "a", kind: "accept" }, { targetId: "a", kind: "accept" }]) {
    assert.equal(parseOverride(input), null);
  }
});
