import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { createProject, listRepositories } from "./projects.ts";

const integration = "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c";
const projectId = "11111111-2222-4333-8444-555555555555";

function stub(respond: () => Response | Promise<Response>) {
  const calls: { url: string; init: RequestInit | undefined }[] = [];
  mock.method(globalThis, "fetch", async (input: string, init?: RequestInit) => {
    calls.push({ url: input, init });
    return respond();
  });
  return calls;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const apiError = (code: string, status: number) => json({ error: { code } }, status);

afterEach(() => {
  mock.restoreAll();
  delete process.env.UNFOLDING_API_ORIGIN;
});

describe("listRepositories", () => {
  it("reads repositories, continuation and completeness", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    const calls = stub(() =>
      json({
        repositories: [{ id: 7, name: "octo/demo", private: false, default_branch: "main" }],
        next_cursor: "c2",
        complete: false,
        stale: true,
      }),
    );
    assert.deepEqual(await listRepositories("tok", integration, "c1"), {
      kind: "ok",
      repositories: [{ id: 7, name: "octo/demo", private: false, defaultBranch: "main" }],
      next: "c2",
      complete: false,
      stale: true,
    });
    assert.equal(calls[0]?.url, `http://api.test:9/integrations/github/${integration}/repositories?cursor=c1`);
    assert.deepEqual(calls[0]?.init?.headers, { cookie: "unfolding_session=tok" });
  });

  it("rejects a response that does not match the shape", async () => {
    for (const body of [
      {},
      { repositories: [{ id: "7", name: "x", private: false, default_branch: "main" }], complete: true, stale: false },
      { repositories: [{ id: 7, name: "x", private: false, default_branch: "" }], complete: true, stale: false },
      { repositories: [], complete: "yes", stale: false },
    ]) {
      mock.restoreAll();
      stub(() => json(body));
      assert.deepEqual(await listRepositories("tok", integration, null), { kind: "unavailable" });
    }
  });

  it("maps statuses without disclosing whether another user's connection exists", async () => {
    const cases: [Response, string][] = [
      [apiError("unauthorized", 401), "signed-out"],
      [apiError("forbidden", 403), "forbidden"],
      [apiError("not_found", 404), "not-found"],
      [apiError("invalid_request", 400), "invalid"],
      [apiError("deletion_pending", 503), "deleting"],
      [apiError("provider_unavailable", 503), "unavailable"],
      [
        new Response(JSON.stringify({ error: { code: "provider_unavailable" } }), {
          status: 503,
          headers: { "retry-after": "60" },
        }),
        "rate-limited",
      ],
      [new Response("oops", { status: 500 }), "unavailable"],
    ];
    for (const [response, kind] of cases) {
      mock.restoreAll();
      stub(() => response);
      assert.deepEqual(await listRepositories("tok", integration, null), { kind }, kind);
    }
  });
});

describe("createProject", () => {
  const input = { integrationId: integration, repositoryId: 7, branch: "main", noticeVersion: null };

  it("posts the selection with cookie and origin, and tells 201, 200 and reactivation apart", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    const cases: [number, number, string][] = [
      [201, 1, "created"],
      [200, 1, "existing"],
      [200, 2, "reactivated"],
    ];
    for (const [status, generation, kind] of cases) {
      mock.restoreAll();
      const calls = stub(() => json({ project_id: projectId, branch: "main", generation }, status));
      assert.deepEqual(
        await createProject("tok", input),
        { kind, projectId },
      );
      assert.equal(calls[0]?.url, "http://api.test:9/projects");
      assert.equal(calls[0]?.init?.method, "POST");
      assert.equal(
        calls[0]?.init?.body,
        JSON.stringify({ integration_id: integration, repository_id: 7, branch: "main" }),
      );
    }
  });

  it("treats an unusable id, failure status or network error as not created", async () => {
    stub(() => json({ project_id: "../x" }, 201));
    assert.deepEqual(await createProject("tok", input), { kind: "unavailable" });
    mock.restoreAll();
    stub(() => apiError("forbidden", 403));
    assert.deepEqual(await createProject("tok", input), { kind: "forbidden" });
    mock.restoreAll();
    stub(() => apiError("not_found", 404));
    assert.deepEqual(await createProject("tok", input), { kind: "not-found" });
    mock.restoreAll();
    stub(() => Promise.reject(new Error("down")));
    assert.deepEqual(await createProject("tok", input), { kind: "unavailable" });
  });

  it("sends the consent only with a notice version", async () => {
    const calls = stub(() => json({ project_id: projectId, generation: 1 }, 201));
    await createProject("tok", input);
    await createProject("tok", { ...input, noticeVersion: 3 });
    const bodies = calls.map((c) => JSON.parse(c.init?.body as string) as Record<string, unknown>);
    assert.equal("code_transfer_consent" in (bodies[0] ?? {}), false);
    assert.deepEqual(bodies[1]?.code_transfer_consent, { notice_version: 3 });
  });

  it("tells a refused consent from every other 403", async () => {
    const cases: [Response, string][] = [
      [apiError("code_transfer_consent_required", 403), "consent-required"],
      [apiError("forbidden", 403), "forbidden"],
      [json({}, 403), "forbidden"],
      [new Response("oops", { status: 403 }), "forbidden"],
      [apiError("code_transfer_consent_required", 400), "invalid"],
    ];
    for (const [response, kind] of cases) {
      mock.restoreAll();
      stub(() => response);
      assert.deepEqual(await createProject("tok", { ...input, noticeVersion: 3 }), { kind });
    }
  });
});
