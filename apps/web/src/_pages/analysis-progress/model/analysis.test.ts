import assert from "node:assert/strict";
import { test } from "node:test";
import { readAnalysisRun } from "./analysis.ts";

test("an unconnected job source is not presented as a run", async () => {
  const screen = await readAnalysisRun();
  assert.equal(screen.kind, "not-connected");
});
