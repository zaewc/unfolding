import assert from "node:assert/strict";
import { test } from "node:test";
import { type FeatureFlow, type FlowGap, type FlowStep, flowHref, flowSelection, neighbor, stepEvidence, tracePath, usableRefs } from "./flow.ts";

const ref = { commitSha: "a1", path: "src/a.ts", blobSha: "b1", symbol: "f", startLine: 1, endLine: 4, excerpt: null };
const step = (id: string, extra: Partial<FlowStep> = {}): FlowStep => ({
  kind: "step", id, role: "processing", title: id, does: "", inputs: [], outputs: [], evidence: "confirmed", refs: [ref], targetId: id,
  module: null, edgeIn: null, branches: [], asyncBefore: null, loop: null, stopAfter: null, ...extra,
});
const steps = [
  step("a"),
  step("b", { edgeIn: { kind: "call", label: "x", evidence: "confirmed" }, loop: "항목마다" }),
  step("c", { edgeIn: { kind: "data", label: "y", evidence: "inferred" }, stopAfter: "외부 서비스" }),
  step("d", { edgeIn: { kind: "return", label: "z", evidence: "unresolved" } }),
];
const flow: FeatureFlow = { featureName: "f", projectName: "p", branch: "main", snapshotId: "s", targetSha: "a1", scope: "", steps };

test("trace stops at unresolved boundaries in both directions", () => {
  assert.deepEqual(tracePath(flow, "a", "forward")?.path.map((s) => s.id), ["a", "b", "c"]);
  assert.equal(tracePath(flow, "a", "forward")?.boundary, true);
  assert.deepEqual(tracePath(flow, "d", "backward"), { path: [steps[3]], boundary: true });
  assert.deepEqual(tracePath(flow, "c", "backward"), { path: [steps[2], steps[1], steps[0]], boundary: false });
  assert.equal(tracePath(flow, "missing", "forward"), null);
});

test("trace stops at a step whose references are not verified, and at a missing edge", () => {
  const stale = { ...flow, steps: [steps[0], step("b", { edgeIn: steps[1].edgeIn, refs: [{ ...ref, commitSha: "old" }] }), step("c", { edgeIn: steps[1].edgeIn })] };
  assert.deepEqual(tracePath(stale, "a", "forward"), { path: [stale.steps[0]], boundary: true });
  assert.deepEqual(tracePath(stale, "c", "backward"), { path: [stale.steps[2]], boundary: true });
  const noEdge = { ...flow, steps: [steps[0], step("b")] };
  assert.deepEqual(tracePath(noEdge, "a", "forward"), { path: [noEdge.steps[0]], boundary: true });
  assert.deepEqual(tracePath(noEdge, "b", "backward"), { path: [noEdge.steps[1]], boundary: true });
});

test("a gap step ends the trace in both directions and is never selected", () => {
  const gap: FlowGap = { kind: "gap", id: "g" };
  const gapped = { ...flow, steps: [gap, steps[0], gap, step("b", { edgeIn: steps[1].edgeIn, role: null, does: null, refs: [{ ...ref, symbol: null }] })] };
  assert.deepEqual(tracePath(gapped, "a", "forward"), { path: [steps[0]], boundary: true });
  assert.deepEqual(tracePath(gapped, "b", "backward"), { path: [gapped.steps[3]], boundary: true });
  assert.deepEqual(tracePath(gapped, "a", "backward"), { path: [steps[0]], boundary: true });
  assert.equal(tracePath(gapped, "g", "forward"), null);
  assert.equal(flowSelection(gapped, { sel: "g" }).selected.id, "a");
  assert.equal(flowSelection(gapped, { sel: "b" }).index, 1);
  assert.equal(stepEvidence(gapped, gapped.steps[3] as FlowStep), "confirmed");
  assert.equal(neighbor(gapped, steps[0], 1), null);
  assert.equal(neighbor(gapped, steps[0], -1), null);
  assert.equal(neighbor(flow, steps[1], -1), steps[0]);
  assert.equal(neighbor(flow, steps[3], 1), null);
});

test("mixed-SHA and broken references are rejected and leave the step unresolved", () => {
  const bad = step("x", { refs: [{ ...ref, commitSha: "other" }, { ...ref, startLine: 9, endLine: 2 }, { ...ref, startLine: 0 }] });
  assert.deepEqual(usableRefs(flow, bad), { ok: [], excluded: 3 });
  assert.equal(stepEvidence(flow, bad), "unresolved");
  assert.equal(stepEvidence(flow, step("y", { evidence: "inferred" })), "inferred");
});

test("selection follows the trace and links keep only D4 context", () => {
  const sel = flowSelection(flow, { trace: "a", dir: "forward", sel: "d" });
  assert.equal(sel.selected.id, "a");
  assert.equal(flowSelection(flow, { trace: "a", sel: "c" }).pos, 2);
  assert.equal(flowSelection(flow, { sel: "nope" }).selected.id, "a");
  assert.equal(flowHref("/projects/p/features/f", { from: "/projects/p", code: "x", sel: "a" }, "b", { start: "a", dir: "backward" }),
    "/projects/p/features/f?from=%2Fprojects%2Fp&sel=b&trace=a&dir=backward");
});
