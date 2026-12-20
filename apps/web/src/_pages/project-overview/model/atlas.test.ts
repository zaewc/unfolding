import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { fetchAtlas, readAtlas } from "./atlas.ts";

// Synthetic contract-shaped data only.
const id = "11111111-2222-4333-8444-555555555555";
const url = `http://api.test:9/projects/${id}/overview`;
const sha = "9c1e".padEnd(40, "0");
const login = { id: "login", kind: "feature", name: "로그인", summary: "세션을 만든다", evidence: "direct", references: 3 };
const state = { id: "react.state", kind: "module", name: "react.state", summary: "", evidence: "insufficient", references: 0 };
const learns = { from: "login", to: "react.state", relation: "learns", verified: false };
const body = {
  contract_version: 1,
  project_id: id,
  generation: 4,
  display_name: null,
  snapshot_id: "22222222-2222-4333-8444-555555555555",
  target_sha: sha,
  coverage: "partial",
  nodes: [login, state],
  edges: [learns],
};

const json = (value: unknown, status = 200) =>
  new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });

afterEach(() => {
  mock.restoreAll();
});

describe("fetchAtlas", () => {
  it("sends the session cookie without caching and keeps every node and edge", async () => {
    const calls: { url: string; init?: RequestInit }[] = [];
    mock.method(globalThis, "fetch", (input: string, init?: RequestInit) => {
      calls.push({ url: input, init });
      return Promise.resolve(json(body));
    });
    assert.deepEqual(await fetchAtlas(url, "unfolding_session=tok", id), {
      kind: "ready", generation: 4, name: null, snapshotId: body.snapshot_id, targetSha: sha, coverage: "partial", nodes: [login, state], edges: [learns],
    });
    assert.equal(calls[0]?.init?.cache, "no-store");
    assert.deepEqual(calls[0]?.init?.headers, { cookie: "unfolding_session=tok" });
  });

  it("reads an unpublished project as empty", async () => {
    mock.method(globalThis, "fetch", () => Promise.resolve(json({ ...body, snapshot_id: null, target_sha: null, coverage: null, nodes: [], edges: [] })));
    assert.deepEqual(await fetchAtlas(url, "c", id), { kind: "empty", generation: 4 });
  });

  const cases: [number, string, string][] = [
    [400, "invalid_request", "not-found"],
    [401, "unauthorized", "signed-out"],
    [403, "forbidden", "revoked"],
    [404, "not_found", "not-found"],
    [503, "deletion_pending", "deleting"],
    [503, "provider_unavailable", "unavailable"],
    [500, "internal_error", "unavailable"],
  ];
  for (const [status, code, kind] of cases) {
    it(`maps ${status} ${code} to ${kind}`, async () => {
      mock.method(globalThis, "fetch", () => Promise.resolve(json({ error: { code } }, status)));
      assert.deepEqual(await fetchAtlas(url, "c", id), { kind });
    });
  }
});

describe("readAtlas", () => {
  const broken: [string, unknown][] = [
    ["an unknown contract_version", { ...body, contract_version: 2 }],
    ["another Project", { ...body, project_id: "99999999-2222-4333-8444-555555555555" }],
    ["a missing display_name", { ...body, display_name: undefined }],
    ["an empty display_name", { ...body, display_name: "" }],
    ["an unknown coverage", { ...body, coverage: "unknown" }],
    ["a missing coverage with a snapshot", { ...body, coverage: null }],
    ["a short target_sha", { ...body, target_sha: "9c1e" }],
    ["an unknown node kind", { ...body, nodes: [{ ...login, kind: "service" }, state] }],
    ["an unknown evidence level", { ...body, nodes: [{ ...login, evidence: "strong" }, state] }],
    ["a fractional reference count", { ...body, nodes: [{ ...login, references: 1.5 }, state] }],
    ["a duplicate node id", { ...body, nodes: [login, { ...state, id: "login" }], edges: [] }],
    ["an unknown relation", { ...body, edges: [{ ...learns, relation: "calls" }] }],
    ["an edge to a missing node", { ...body, edges: [{ ...learns, to: "react.effects" }] }],
    ["a non-boolean verified", { ...body, edges: [{ ...learns, verified: "no" }] }],
    ["nodes without a snapshot", { ...body, snapshot_id: null, target_sha: null, coverage: null }],
  ];
  for (const [name, value] of broken) {
    it(`rejects ${name}`, () => {
      assert.deepEqual(readAtlas(value, id), { kind: "unavailable" });
    });
  }

  it("keeps a stored display name and ignores unknown fields", () => {
    const read = readAtlas({ ...body, display_name: "octo/app", extra: true }, id);
    assert.equal(read.kind === "ready" && read.name, "octo/app");
  });
});
