import assert from "node:assert/strict";
import { test } from "node:test";
import { readProjectOverview } from "./overview.ts";

test("an unavailable project data source is not presented as an empty analysis", async () => {
  const result = await readProjectOverview();
  assert.equal(result.kind, "not-connected");
  assert.notEqual(result.kind, "empty");
});
