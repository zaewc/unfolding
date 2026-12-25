import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { fetchAnalysis, readScreen } from "./analysis.ts";

const SHA = "a".repeat(40);
const PROJECT = "11111111-1111-4111-8111-111111111111";
const run = { target_sha: SHA, ai: true, state: "queued", wait: "queue" };
const read = (value: unknown) => readScreen({ run: value }, PROJECT, "main");

const original = globalThis.fetch;
afterEach(() => { globalThis.fetch = original; });

test("every state of the contract becomes a run", () => {
  for (const [change, kind] of [
    [{}, "queued"],
    [{ wait: "user_limit", resumes_at: "2026-12-26T15:00:00Z" }, "queued"],
    [{ state: "running" }, "running"],
    [{ state: "cancel_requested" }, "cancel-requested"],
    [{ state: "cancelled" }, "cancelled"],
    [{ state: "failed", failure: "limit" }, "failed"],
    [{ state: "succeeded" }, "awaiting-review"],
    [{ state: "succeeded", ai: false }, "done-without-ai"],
  ] as const) {
    const screen = read({ ...run, ...change });
    assert.ok(screen.kind === "run" && screen.run.kind === kind && screen.projectId === PROJECT, kind);
    assert.deepEqual([screen.run.targetSha, screen.run.branch], [SHA, "main"]);
  }
  const waiting = read({ ...run, wait: "user_limit", resumes_at: "2026-12-26T15:00:00Z" });
  assert.ok(waiting.kind === "run" && waiting.run.kind === "queued");
  assert.deepEqual([waiting.run.wait, waiting.run.resumesAt], ["user-limit", "2026-12-26T15:00:00Z"]);
});

test("no analysis is told apart from an answer outside the contract", () => {
  assert.equal(read(null).kind, "none");
  for (const bad of [
    undefined, "queued", { ...run, state: "paused" }, { ...run, wait: "toString" }, { ...run, wait: undefined },
    { ...run, resumes_at: "soon" }, { ...run, resumes_at: null }, { ...run, target_sha: "main" }, { ...run, ai: "yes" },
    { ...run, state: "failed" }, { ...run, state: "failed", failure: "ai_call_failed" },
  ]) {
    assert.equal(read(bad).kind, "error", JSON.stringify(bad));
  }
  assert.equal(readScreen(null, PROJECT, "main").kind, "error");
});

test("each refusal has its own screen", async () => {
  for (const [status, kind] of [
    [401, "signed-out"], [403, "revoked"], [404, "not-connected"], [500, "error"], [503, "error"],
  ] as const) {
    globalThis.fetch = () => Promise.resolve(new Response("{}", { status }));
    assert.equal((await fetchAnalysis("http://api/x", "c", PROJECT, "main")).kind, kind);
  }
  const deleting = JSON.stringify({ error: { code: "deletion_pending" } });
  globalThis.fetch = () => Promise.resolve(new Response(deleting, { status: 503 }));
  assert.equal((await fetchAnalysis("http://api/x", "c", PROJECT, "main")).kind, "deleting");
  globalThis.fetch = () => Promise.reject(new Error("down"));
  assert.equal((await fetchAnalysis("http://api/x", "c", PROJECT, "main")).kind, "error");
});
