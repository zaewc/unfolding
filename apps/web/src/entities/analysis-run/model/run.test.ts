import assert from "node:assert/strict";
import { test } from "node:test";
import { type AnalysisRun, type RunKind, RUN_TRANSITIONS, canTransition, describeRun } from "./run.ts";

const base = { targetSha: "0123456789abcdef0123", branch: "main" };
const SAMPLES: readonly AnalysisRun[] = [
  { ...base, kind: "queued", wait: "queue", position: 2 },
  { ...base, kind: "queued", wait: "budget" },
  { ...base, kind: "queued", wait: "daily-limit", resumesAt: "2026-12-01T15:00:00Z" },
  { ...base, kind: "running", stage: "extract", files: { done: 40, total: 120 } },
  { ...base, kind: "cancel-requested", stage: "interpret" },
  { ...base, kind: "cancelled", stage: "interpret" },
  { ...base, kind: "failed", stage: "scope", reason: "scope-exceeded" },
  { ...base, kind: "failed", stage: "interpret", reason: "provider-unavailable" },
  { ...base, kind: "failed", stage: "verify", reason: "verification-failed" },
  { ...base, kind: "failed", stage: "collect", reason: "permission-lost" },
  { ...base, kind: "awaiting-review" },
  { ...base, kind: "done-without-ai" },
  { ...base, kind: "queued", wait: "user-limit", resumesAt: "2026-12-01T15:00:00Z" },
  { ...base, kind: "queued", wait: "retry" },
  { ...base, kind: "running" },
  { ...base, kind: "failed", reason: "limit" },
  { ...base, kind: "failed", reason: "commit-not-found" },
  { ...base, kind: "failed", reason: "consent-required" },
  { ...base, kind: "failed", reason: "source-unavailable" },
  { ...base, kind: "failed", reason: "source-unsupported" },
  { ...base, kind: "failed", reason: "internal" },
  { ...base, kind: "ready" },
];

test("every run state and every transition target has a description", () => {
  const kinds = new Set(SAMPLES.map((run) => run.kind));
  for (const kind of Object.keys(RUN_TRANSITIONS) as RunKind[]) {
    assert.ok(kinds.has(kind), `no sample for ${kind}`);
    for (const next of RUN_TRANSITIONS[kind]) {
      assert.ok(kinds.has(next));
    }
  }
  for (const run of SAMPLES) {
    const view = describeRun(run);
    assert.ok(view.title && view.body, run.kind);
    assert.ok(view.facts.some((fact) => fact.includes("0123456789ab")), "target SHA stays visible");
  }
});

test("no fake progress or time estimate is shown", () => {
  for (const run of SAMPLES) {
    const text = JSON.stringify(describeRun(run));
    assert.doesNotMatch(text, /%|남은 시간|분 후|약 \d/);
  }
});

test("queued explains why it waits and failures name the failing stage", () => {
  assert.match(describeRun(SAMPLES[1]).body, /예산/);
  assert.match(describeRun(SAMPLES[2]).body, /한도/);
  const failed = describeRun(SAMPLES[8]);
  assert.equal(failed.tone, "alert");
  assert.deepEqual(failed.stages.map((s) => s.status), ["done", "done", "done", "done", "failed"]);
  assert.match(describeRun(SAMPLES[6]).body, /전체 분석 성공으로 처리하지 않았습니다/);
});

test("model offers learning actions only after analysis succeeds (commands stay hidden until a job API exists)", () => {
  for (const run of SAMPLES) {
    const actions = describeRun(run).actions;
    assert.equal(actions.includes("open-review"), run.kind === "awaiting-review");
    assert.equal(actions.includes("open-overview"), run.kind === "ready" || run.kind === "done-without-ai");
    assert.equal(actions.includes("cancel"), run.kind === "queued" || run.kind === "running");
  }
});

test("a limit wait names whose limit it is and when it resumes in Korean time", () => {
  for (const [wait, words] of [["budget", /서비스 전체/], ["daily-limit", /공급자/], ["user-limit", /내가/]] as const) {
    const view = describeRun({ ...base, kind: "queued", wait, resumesAt: "2026-12-01T15:00:00Z" });
    assert.match(view.body, words);
    assert.match(view.body, /자동으로 다시 시도/);
    assert.ok(view.facts.some((fact) => /2026년 12월 2일.*12:00.*한국 시간/.test(fact)), view.facts.join());
  }
});

test("without a reported stage no stage is claimed", () => {
  for (const run of [
    { ...base, kind: "running" }, { ...base, kind: "cancelled" }, { ...base, kind: "failed", reason: "internal" },
  ] satisfies AnalysisRun[]) {
    assert.deepEqual(describeRun(run).stages, []);
    assert.doesNotMatch(describeRun(run).title, /undefined/);
  }
});

test("only documented transitions are allowed", () => {
  assert.ok(canTransition("queued", "running"));
  assert.ok(canTransition("cancel-requested", "cancelled"));
  assert.ok(!canTransition("running", "ready"), "review cannot be skipped");
  assert.ok(!canTransition("failed", "ready"));
  assert.ok(!canTransition("cancel-requested", "running"));
});
