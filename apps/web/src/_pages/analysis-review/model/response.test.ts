import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { readResponse, toRequest } from "./response.ts";

const projectId = "11111111-2222-4333-8444-555555555555";
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const apiError = (code: string, status: number) => json({ error: { code } }, status);

// Fixture only: the analysis job does not publish candidates yet (#500).
const published = (overrides: unknown[] = []) => ({
  contract_version: 1,
  project_id: projectId,
  generation: 3,
  snapshot_id: "s1",
  target_sha: "abc123",
  candidates: [
    { id: "f-login", kind: "feature", name: "로그인", evidence: "direct", references: 4 },
    { id: "t-axum", kind: "technology", name: "Axum", evidence: "partial", references: 2 },
  ],
  overrides,
  orphaned: [],
});

const read = (response: Response) => readResponse(projectId, response, false);
const write = (response: Response) => readResponse(projectId, response, true);

describe("analysis review read", () => {
  it("reads candidates and flattens decisions", async () => {
    const screen = await read(json(published([
      { targetId: "f-login", seenName: "로그인", decision: { kind: "rename", name: "계정 로그인" } },
    ])));
    assert.ok(screen.kind === "review");
    assert.equal(screen.snapshot.targetSha, "abc123");
    assert.equal(screen.snapshot.candidates.length, 2);
    assert.deepEqual(screen.overrides, [{ targetId: "f-login", seenName: "로그인", kind: "rename", name: "계정 로그인" }]);
  });

  it("does not present a missing snapshot as an empty analysis", async () => {
    assert.deepEqual(
      await read(json({ ...published(), snapshot_id: null, target_sha: null, candidates: [] })),
      { kind: "not-connected" },
    );
  });

  it("maps 401 to signed-out and 400/403/404/503 to the error state", async () => {
    assert.deepEqual(await read(apiError("unauthorized", 401)), { kind: "signed-out" });
    for (const [code, status] of [
      ["invalid_request", 400], ["forbidden", 403], ["not_found", 404],
      ["deletion_pending", 503], ["provider_unavailable", 503],
    ] as const) {
      assert.deepEqual(await read(apiError(code, status)), { kind: "error" }, code);
    }
  });

  it("rejects an answer outside the contract", async () => {
    for (const body of [
      { ...published(), contract_version: 2 },
      { ...published(), candidates: [{ id: "x", kind: "module", name: "x", evidence: "direct", references: 1 }] },
      published([{ targetId: "f-login", seenName: "로그인", decision: { kind: "merge" } }]),
      published([{ targetId: "f-login", seenName: "로그인", kind: "accept" }]),
    ]) {
      assert.deepEqual(await read(json(body)), { kind: "error" });
    }
  });
});

describe("analysis review write", () => {
  const accept = { targetId: "f-login", seenName: "로그인", kind: "accept" } as const;
  const saved = { targetId: "f-login", seenName: "로그인", decision: { kind: "accept" } };

  it("sends the nested decision the contract expects", () => {
    assert.deepEqual(toRequest(accept), saved);
    assert.deepEqual(
      toRequest({ targetId: "f-login", seenName: "로그인", kind: "wrong", note: "아님" }),
      { targetId: "f-login", seenName: "로그인", decision: { kind: "wrong", note: "아님" } },
    );
  });

  it("returns the saved state and a re-read keeps the override", async () => {
    const written = await write(json(published([saved])));
    assert.ok(written.kind === "review");
    assert.deepEqual(written.overrides, [accept]);
    const reread = await read(json(published([saved])));
    assert.ok(reread.kind === "review");
    assert.deepEqual(reread.overrides, [accept]);
  });

  it("reports a validation rejection apart from other failures", async () => {
    assert.deepEqual(await write(apiError("invalid_request", 400)), { kind: "invalid" });
    assert.deepEqual(await write(apiError("forbidden", 403)), { kind: "error" });
    assert.deepEqual(await write(apiError("unauthorized", 401)), { kind: "signed-out" });
  });
});
