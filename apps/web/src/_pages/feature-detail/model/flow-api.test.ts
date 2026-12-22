import assert from "node:assert/strict";
import { test } from "node:test";
import { readFlow } from "./flow-api.ts";

const P = "00000000-0000-4000-8000-0000000000aa";
const F = "feature:00000000-0000-4000-8000-000000000001";
const sha = "a".repeat(40);
const ref = { commit_sha: sha, path: "src/orders.ts", blob_sha: "b".repeat(40), start_line: 12, end_line: 30, symbol: null, cites_declaration: false, excerpt: null };
const step = (order: number) => ({
  step_id: `${F}/${order}`, order, kind: "step", title: "validate request", evidence: "inferred", refs: [ref], target_id: `${F}/${order}`,
  role: null, does: null, inputs: [], outputs: [], edge_in: null, branches: [], module: null, async_before: null, loop: null, stop_after: null,
});
const body = (over: Record<string, unknown> = {}) => ({
  contract_version: "code-flow/1", project_id: P, feature_id: F,
  snapshot: { snapshot_id: "s1", target_sha: sha, branch: "main", state: "current" },
  feature: { name: "Order create", level: "partial" },
  coverage: { state: "partial", omitted_steps: 1, dropped_refs: 0, scope: "scope" },
  steps: [step(0), { step_id: `${F}/1`, order: 1, kind: "gap" }, step(2)],
  ...over,
});

test("a v1 body becomes a flow with a gap, the branch and the snapshot SHA", () => {
  const read = readFlow(body(), P, F);
  assert(read.kind === "ready");
  assert.deepEqual([read.stale, read.partial], [false, true]);
  assert.equal(read.flow.branch, "main");
  assert.equal(read.flow.targetSha, sha);
  assert.deepEqual(read.flow.steps.map((s) => s.kind), ["step", "gap", "step"]);
  assert.equal(read.flow.steps[0]?.kind === "step" && read.flow.steps[0].refs[0]?.startLine, 12);
});

test("a confirmed step and dropped references without a gap are read as partial", () => {
  const confirmed = { ...step(0), evidence: "confirmed", refs: [{ ...ref, cites_declaration: true }] };
  const read = readFlow(body({ coverage: { state: "partial", omitted_steps: 0, dropped_refs: 2, scope: "scope" }, steps: [confirmed] }), P, F);
  assert(read.kind === "ready");
  assert.equal(read.partial, true);
  assert.equal(read.flow.steps[0]?.kind === "step" && read.flow.steps[0].evidence, "confirmed");
});

test("a stale snapshot is flagged", () => {
  const read = readFlow(body({ snapshot: { snapshot_id: "s1", target_sha: sha, branch: "main", state: "stale" } }), P, F);
  assert.equal(read.kind === "ready" && read.stale, true);
});

test("a body for another project or feature, or another contract, is unusable", () => {
  assert.equal(readFlow(body(), "00000000-0000-4000-8000-0000000000bb", F).kind, "error");
  assert.equal(readFlow(body(), P, "feature:00000000-0000-4000-8000-000000000002").kind, "error");
  assert.equal(readFlow(body({ contract_version: "code-flow/2" }), P, F).kind, "error");
  assert.equal(readFlow(null, P, F).kind, "error");
});

test("malformed steps, references and unknown enums are unusable", () => {
  const bad = (change: Record<string, unknown>) => readFlow(body({ steps: [{ ...step(0), ...change }] }), P, F).kind;
  assert.equal(bad({ refs: [] }), "error");
  assert.equal(bad({ refs: [{ ...ref, start_line: 0 }] }), "error");
  assert.equal(bad({ refs: [{ ...ref, commit_sha: "x" }] }), "error");
  assert.equal(bad({ evidence: "unresolved" }), "error");
  assert.equal(bad({ role: "boss" }), "error");
  assert.equal(bad({ kind: "other" }), "error");
  assert.equal(bad({ title: "" }), "error");
});
