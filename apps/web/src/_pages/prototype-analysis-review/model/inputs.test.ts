import assert from "node:assert/strict";
import { test } from "node:test";
import { mergeTargets, textError } from "./inputs.ts";

test("merge picker keeps same-kind current candidates, without self, hidden or wrong", () => {
  const self = { id: "f-checkout", kind: "feature", status: "candidate" } as const;
  const items = [
    self,
    { id: "f-login", kind: "feature", status: "accepted" },
    { id: "f-admin", kind: "feature", status: "hidden" },
    { id: "f-old", kind: "feature", status: "wrong" },
    { id: "t-pg", kind: "technology", status: "candidate" },
  ] as const;
  assert.deepEqual(mergeTargets(items, self).map((i) => i.id), ["f-login"]);
});

test("text input refuses blank and over-limit text, counting characters not UTF-16 units", () => {
  assert.equal(textError("rename", "  "), "empty-text");
  assert.equal(textError("rename", "가".repeat(120)), null);
  assert.equal(textError("rename", "😀".repeat(120)), null);
  assert.equal(textError("rename", "가".repeat(121)), "too-long");
  assert.equal(textError("wrong", "a".repeat(501)), "too-long");
});

test("surrounding spaces do not count, as on the server", () => {
  assert.equal(textError("rename", ` ${"가".repeat(120)} `), null);
});

test("trims like Rust str::trim: U+0085 is whitespace, U+FEFF is not", () => {
  const nel = "\u0085";
  assert.equal(textError("rename", `${nel}${"a".repeat(120)}${nel}`), null);
  assert.equal(textError("rename", `${nel}${"a".repeat(121)}${nel}`), "too-long");
  assert.equal(textError("wrong", `　${"가".repeat(500)}　`), null);
  assert.equal(textError("wrong", `　${"가".repeat(501)}　`), "too-long");
  assert.equal(textError("rename", `${nel} `), "empty-text");
  assert.equal(textError("rename", "﻿"), null);
});
