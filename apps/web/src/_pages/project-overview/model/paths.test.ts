import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { fetchLearningPaths, readPaths } from "./paths.ts";

// Synthetic contract-shaped data only.
const id = "11111111-2222-4333-8444-555555555555";
const url = `http://api.test:9/projects/${id}/learning-paths`;
const sha = "9c1e".padEnd(40, "0");
const links = { features: ["login"], technologies: ["react"] };
const first = { concept: "react.state", role: "prerequisite", prerequisites: [], links };
const body = {
  contract_version: 1,
  project_id: id,
  generation: 4,
  snapshot_id: "22222222-2222-4333-8444-555555555555",
  target_sha: sha,
  paths: [
    {
      kind: "feature",
      subject: "login",
      catalog_version: 1,
      modules: [
        first,
        { concept: "react.effects", role: "evidenced", prerequisites: ["react.state"], links },
      ],
    },
    { kind: "technology", subject: "react", catalog_version: 1, modules: [{ concept: "react.state", role: "owned", prerequisites: [], links }] },
  ],
  progress: { completed_concepts: ["react.state"], needs_reverification: [] },
};

const json = (value: unknown, status = 200) =>
  new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });
const apiError = (code: string, status: number) => json({ error: { code } }, status);

function stub(respond: () => Response | Promise<Response>) {
  const calls: { url: string; init: RequestInit | undefined }[] = [];
  mock.method(globalThis, "fetch", async (input: string, init?: RequestInit) => {
    calls.push({ url: input, init });
    return respond();
  });
  return calls;
}

afterEach(() => {
  mock.restoreAll();
});

describe("fetchLearningPaths", () => {
  it("sends the session cookie without caching and keeps the module order", async () => {
    const calls = stub(() => json(body));
    const result = await fetchLearningPaths(url, "unfolding_session=tok", id);
    assert.equal(calls[0]?.url, url);
    assert.equal(calls[0]?.init?.cache, "no-store");
    assert.deepEqual(calls[0]?.init?.headers, { cookie: "unfolding_session=tok" });
    assert.deepEqual(result, {
      kind: "ready",
      generation: 4,
      snapshotId: body.snapshot_id,
      targetSha: sha,
      paths: [
        { kind: "feature", subject: "login", modules: [
          { concept: "react.state", role: "prerequisite", prerequisites: [] },
          { concept: "react.effects", role: "evidenced", prerequisites: ["react.state"] },
        ] },
        { kind: "technology", subject: "react", modules: [{ concept: "react.state", role: "owned", prerequisites: [] }] },
      ],
      completed: ["react.state"],
    });
  });

  it("reads no published analysis as empty, not as an error", async () => {
    stub(() => json({ ...body, snapshot_id: null, target_sha: null, paths: [], progress: { completed_concepts: [], needs_reverification: [] } }));
    assert.deepEqual(await fetchLearningPaths(url, "c", id), { kind: "empty", generation: 4 });
  });

  const cases: [string, () => Response, string][] = [
    ["400 invalid_request", () => apiError("invalid_request", 400), "not-found"],
    ["401 unauthorized", () => apiError("unauthorized", 401), "signed-out"],
    ["403 forbidden (revoked or stale access)", () => apiError("forbidden", 403), "revoked"],
    ["404 not_found", () => apiError("not_found", 404), "not-found"],
    ["503 deletion_pending", () => apiError("deletion_pending", 503), "deleting"],
    ["503 provider_unavailable", () => apiError("provider_unavailable", 503), "unavailable"],
    ["500 internal_error", () => apiError("internal_error", 500), "unavailable"],
    ["200 that is not JSON", () => new Response("<html>", { status: 200 }), "unavailable"],
  ];
  for (const [name, respond, kind] of cases) {
    it(`maps ${name} to ${kind}`, async () => {
      stub(respond);
      assert.deepEqual(await fetchLearningPaths(url, "c", id), { kind });
    });
  }

  it("treats a network failure as unavailable, never as signed out", async () => {
    mock.method(globalThis, "fetch", () => Promise.reject(new TypeError("fetch failed")));
    assert.deepEqual(await fetchLearningPaths(url, "c", id), { kind: "unavailable" });
  });
});

describe("readPaths", () => {
  const withModule = (m: unknown) => ({ ...body, paths: [{ ...body.paths[0], modules: [m] }] });
  const broken: [string, unknown][] = [
    ["an unknown contract_version", { ...body, contract_version: 2 }],
    ["a missing contract_version", { ...body, contract_version: undefined }],
    ["another Project", { ...body, project_id: "99999999-2222-4333-8444-555555555555" }],
    ["an unknown path kind", { ...body, paths: [{ ...body.paths[0], kind: "service" }] }],
    ["an unknown module role", withModule({ ...first, role: "optional" })],
    ["a module without links", withModule({ ...first, links: undefined })],
    ["a short target_sha", { ...body, target_sha: "9c1e" }],
    ["paths without a snapshot", { ...body, snapshot_id: null, target_sha: null }],
    ["a missing progress", { ...body, progress: undefined }],
  ];
  for (const [name, value] of broken) {
    it(`rejects ${name}`, () => {
      assert.deepEqual(readPaths(value, id), { kind: "unavailable" });
    });
  }

  it("ignores unknown fields and accepts an upper-case project id", () => {
    assert.equal(readPaths({ ...body, project_id: id.toUpperCase(), extra: true }, id).kind, "ready");
  });
});
