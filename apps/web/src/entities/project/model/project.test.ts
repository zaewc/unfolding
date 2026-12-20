import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { fetchProject, isActiveProject } from "./project.ts";

const id = "11111111-2222-4333-8444-555555555555";
const url = `http://api.test:9/projects/${id}`;
const active = { project_id: id, repository_id: 7, branch: "main", connection_state: "active", generation: 0 };

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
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

describe("fetchProject", () => {
  it("sends the session cookie without caching and accepts an active Project", async () => {
    const calls = stub(() => json(active));
    assert.deepEqual(await fetchProject(url, "unfolding_session=tok", id), { kind: "active", branch: "main", generation: 0 });
    assert.equal(calls[0]?.url, url);
    assert.equal(calls[0]?.init?.cache, "no-store");
    assert.deepEqual(calls[0]?.init?.headers, { cookie: "unfolding_session=tok" });
  });

  const cases: [string, () => Response, string][] = [
    ["400 invalid_request", () => apiError("invalid_request", 400), "not-found"],
    ["404 not_found", () => apiError("not_found", 404), "not-found"],
    ["401 unauthorized", () => apiError("unauthorized", 401), "signed-out"],
    ["403 forbidden", () => apiError("forbidden", 403), "revoked"],
    ["503 deletion_pending", () => apiError("deletion_pending", 503), "deleting"],
    ["503 provider_unavailable", () => apiError("provider_unavailable", 503), "unavailable"],
    ["503 without a JSON body", () => new Response("down", { status: 503 }), "unavailable"],
    ["500 internal_error", () => apiError("internal_error", 500), "unavailable"],
    ["200 that is not JSON", () => new Response("<html>", { status: 200 }), "unavailable"],
    ["200 for another Project", () => json({ ...active, project_id: "99999999-2222-4333-8444-555555555555" }), "unavailable"],
  ];
  for (const [name, respond, kind] of cases) {
    it(`maps ${name} to ${kind}`, async () => {
      stub(respond);
      assert.deepEqual(await fetchProject(url, "c", id), { kind });
    });
  }

  it("treats a network failure as unavailable, never as signed out", async () => {
    mock.method(globalThis, "fetch", () => Promise.reject(new TypeError("fetch failed")));
    assert.deepEqual(await fetchProject(url, "c", id), { kind: "unavailable" });
  });
});

describe("isActiveProject", () => {
  it("accepts the contract body and an upper-case id", () => {
    assert.equal(isActiveProject(active, id.toUpperCase()), true);
  });

  const broken: [string, unknown][] = [
    ["null", null],
    ["a non-active state", { ...active, connection_state: "suspended" }],
    ["an empty branch", { ...active, branch: "" }],
    ["a zero repository id", { ...active, repository_id: 0 }],
    ["a fractional generation", { ...active, generation: 1.5 }],
    ["a missing generation", { ...active, generation: undefined }],
    ["a numeric project id", { ...active, project_id: 1 }],
  ];
  for (const [name, body] of broken) {
    it(`rejects ${name}`, () => {
      assert.equal(isActiveProject(body, id), false);
    });
  }
});
