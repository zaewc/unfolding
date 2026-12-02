import assert from "node:assert/strict";
import { test } from "node:test";
import { readAnalysisReview } from "./review.ts";

test("an unconnected result source is not presented as an empty review", async () => {
  const screen = await readAnalysisReview("p1");
  assert.equal(screen.kind, "not-connected");
});
