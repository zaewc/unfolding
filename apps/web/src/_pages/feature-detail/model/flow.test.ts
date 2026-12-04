import assert from "node:assert/strict";
import { test } from "node:test";
import { type FeatureFlow, type FlowStep, flowHref, flowSelection, stepEvidence, tracePath, usableRefs } from "./flow.ts";

const ref = { commitSha: "a1", path: "src/a.ts", blobSha: "b1", symbol: "f", startLine: 1, endLine: 4 };
const step = (id: string, extra: Partial<FlowStep> = {}): FlowStep => ({
  id, role: "processing", title: id, does: "", inputs: [], outputs: [], evidence: "confirmed", refs: [ref], targetId: id, ...extra,
});
const steps = [
  step("a"),
  step("b", { edgeIn: { kind: "call", label: "x", evidence: "confirmed" }, loop: "항목마다" }),
  step("c", { edgeIn: { kind: "data", label: "y", evidence: "inferred" }, stopAfter: "외부 서비스" }),
  step("d", { edgeIn: { kind: "return", label: "z", evidence: "unresolved" } }),
];
const flow: FeatureFlow = { featureName: "f", projectName: "p", branch: "main", snapshotId: "s", targetSha: "a1", scope: "", steps };

test("trace stops at unresolved boundaries in both directions", () => {
  assert.deepEqual(tracePath(steps, "a", "forward")?.path.map((s) => s.id), ["a", "b", "c"]);
  assert.equal(tracePath(steps, "a", "forward")?.boundary, true);
  assert.deepEqual(tracePath(steps, "d", "backward"), { path: [steps[3]], boundary: true });
  assert.deepEqual(tracePath(steps, "c", "backward"), { path: [steps[2], steps[1], steps[0]], boundary: false });
  assert.equal(tracePath(steps, "missing", "forward"), null);
});

test("mixed-SHA and broken references are rejected and leave the step unresolved", () => {
  const bad = step("x", { refs: [{ ...ref, commitSha: "other" }, { ...ref, startLine: 9, endLine: 2 }, { ...ref, startLine: 0 }] });
  assert.deepEqual(usableRefs(flow, bad), { ok: [], excluded: 3 });
  assert.equal(stepEvidence(flow, bad), "unresolved");
  assert.equal(stepEvidence(flow, step("y", { evidence: "inferred" })), "inferred");
});

test("selection follows the trace and links keep only D4 context", () => {
  const sel = flowSelection(steps, { trace: "a", dir: "forward", sel: "d" });
  assert.equal(sel.selected.id, "a");
  assert.equal(flowSelection(steps, { trace: "a", sel: "c" }).pos, 2);
  assert.equal(flowSelection(steps, { sel: "nope" }).selected.id, "a");
  assert.equal(flowHref("/projects/p/features/f", { from: "/projects/p", code: "x", sel: "a" }, "b", { start: "a", dir: "backward" }),
    "/projects/p/features/f?from=%2Fprojects%2Fp&sel=b&trace=a&dir=backward");
});
