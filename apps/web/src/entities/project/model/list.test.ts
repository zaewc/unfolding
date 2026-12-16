import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { fetchProjects, parseProjectList } from "./list.ts";

const a = "11111111-2222-4333-8444-555555555555";
const b = "66666666-7777-4888-9999-000000000000";
const url = "http://api.test:9/projects";
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

afterEach(() => {
  mock.restoreAll();
});

describe("parseProjectList", () => {
  it("keeps metadata only for available entries", () => {
    const body = {
      projects: [
        { project_id: a, access: "available", repository_id: 7, branch: "main", generation: 1 },
        { project_id: b, access: "blocked" },
      ],
      truncated: false,
    };
    assert.deepEqual(parseProjectList(body), {
      kind: "listed",
      projects: [
        { id: a, access: "available", repositoryId: 7, branch: "main" },
        { id: b, access: "blocked" },
      ],
      truncated: false,
    });
  });

  it("rejects the whole body when one entry is malformed", () => {
    for (const bad of [
      { project_id: "x", access: "blocked" },
      { project_id: a, access: "available", repository_id: 7 },
      { project_id: a, access: "ready" },
    ]) {
      assert.deepEqual(parseProjectList({ projects: [bad], truncated: false }), { kind: "unavailable" });
    }
    assert.deepEqual(parseProjectList({ projects: [] }), { kind: "unavailable" });
  });
});

describe("fetchProjects", () => {
  it("sends the session cookie without caching", async () => {
    const calls: RequestInit[] = [];
    mock.method(globalThis, "fetch", (_: string, init: RequestInit) => {
      calls.push(init);
      return Promise.resolve(json({ projects: [], truncated: false }));
    });
    assert.deepEqual(await fetchProjects(url, "unfolding_session=tok"), { kind: "listed", projects: [], truncated: false });
    assert.equal(calls[0]?.cache, "no-store");
    assert.deepEqual(calls[0]?.headers, { cookie: "unfolding_session=tok" });
  });

  const cases: [number, string][] = [[401, "signed-out"], [404, "missing"], [500, "unavailable"], [503, "unavailable"]];
  for (const [status, kind] of cases) {
    it(`maps ${status} to ${kind}`, async () => {
      mock.method(globalThis, "fetch", () => Promise.resolve(json({ error: { code: "x" } }, status)));
      assert.deepEqual(await fetchProjects(url, "c"), { kind });
    });
  }

  it("treats a network failure as unavailable, never as no projects", async () => {
    mock.method(globalThis, "fetch", () => Promise.reject(new Error("down")));
    assert.deepEqual(await fetchProjects(url, "c"), { kind: "unavailable" });
  });
});
