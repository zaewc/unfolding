import assert from "node:assert/strict";
import { test } from "node:test";
import { readChanges } from "./changes.ts";

test("an unavailable change source is not presented as no changes", async () => {
  const result = await readChanges();
  assert.equal(result.kind, "not-connected");
  assert.notEqual(result.kind, "empty");
});
