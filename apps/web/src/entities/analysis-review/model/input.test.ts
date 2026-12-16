import assert from "node:assert/strict";
import { test } from "node:test";
import { mergeTargets } from "./input.ts";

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

