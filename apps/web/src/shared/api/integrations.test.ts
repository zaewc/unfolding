import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { listIntegrations } from "./integrations.ts";

const id = "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c";
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const item = {
  integration_id: id,
  status: "active",
  installation_status: "active",
  account_type: "User",
  repository_selection: "selected",
};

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
  delete process.env.UNFOLDING_API_ORIGIN;
});

describe("listIntegrations", () => {
  it("reads the list with the session cookie and no cache", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    const calls = stub(() => json({ integrations: [item] }));
    assert.deepEqual(await listIntegrations("tok"), {
      kind: "ok",
      integrations: [
        { id, status: "active", accountType: "User", repositorySelection: "selected" },
      ],
    });
    const { url, init } = calls[0] as { url: string; init: RequestInit };
    assert.equal(url, "http://api.test:9/integrations/github");
    assert.deepEqual(init.headers, { cookie: "unfolding_session=tok" });
    assert.equal(init.cache, "no-store");
  });

  it("keeps an empty list apart from a failure", async () => {
    stub(() => json({ integrations: [] }));
    assert.deepEqual(await listIntegrations("tok"), { kind: "ok", integrations: [] });
  });

  it("maps 401 to signed-out and other failures to unavailable", async () => {
    stub(() => json({}, 401));
    assert.deepEqual(await listIntegrations("tok"), { kind: "signed-out" });
    mock.restoreAll();
    stub(() => json({}, 500));
    assert.deepEqual(await listIntegrations("tok"), { kind: "unavailable" });
  });

  it("treats a body that breaks the contract as unavailable", async () => {
    stub(() => json({ integrations: [{ ...item, integration_id: "nope" }] }));
    assert.deepEqual(await listIntegrations("tok"), { kind: "unavailable" });
    mock.restoreAll();
    stub(() => json({ integrations: [{ ...item, status: "disconnected" }] }));
    assert.deepEqual(await listIntegrations("tok"), { kind: "unavailable" });
    mock.restoreAll();
    stub(() => json({}));
    assert.deepEqual(await listIntegrations("tok"), { kind: "unavailable" });
  });

  it("treats a network error as unavailable", async () => {
    stub(() => {
      throw new Error("down");
    });
    assert.deepEqual(await listIntegrations("tok"), { kind: "unavailable" });
  });
});
