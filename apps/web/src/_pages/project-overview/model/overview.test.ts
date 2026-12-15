import assert from "node:assert/strict";
import { test } from "node:test";
import { toOverview } from "./overview.ts";

test("a successful read stays not-connected until the Atlas read (#476) exists", () => {
  const read = { kind: "ready", snapshotId: "s", targetSha: "0".repeat(40), paths: [], completed: [] } as const;
  assert.deepEqual(toOverview(read), { kind: "not-connected" });
});

test("no published analysis is empty and an unusable answer is an error", () => {
  assert.deepEqual(toOverview({ kind: "empty" }), { kind: "empty" });
  assert.deepEqual(toOverview({ kind: "unavailable" }), { kind: "error" });
});

test("access states pass through", () => {
  for (const kind of ["signed-out", "not-found", "revoked", "deleting"] as const) {
    assert.deepEqual(toOverview({ kind }), { kind });
  }
});
