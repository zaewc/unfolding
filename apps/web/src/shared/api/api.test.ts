import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { endSession, isInstallLocation, isSessionToken, readSession, startInstall } from "./api.ts";

interface Call {
  url: string;
  init: RequestInit | undefined;
}

function stubFetch(respond: () => Response | Promise<Response>): Call[] {
  const calls: Call[] = [];
  mock.method(globalThis, "fetch", async (input: string | URL | Request, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    calls.push({ url, init });
    return respond();
  });
  return calls;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

afterEach(() => {
  mock.restoreAll();
  delete process.env.UNFOLDING_API_ORIGIN;
  delete process.env.UNFOLDING_WEB_ORIGIN;
});

describe("isSessionToken", () => {
  it("accepts only the url-safe token shape", () => {
    assert.equal(isSessionToken("abc_DEF-123"), true);
    for (const bad of [undefined, "", "a b", "x;y=1", "a\r\nb", "é", "a".repeat(129)]) {
      assert.equal(isSessionToken(bad), false, String(bad));
    }
  });
});

describe("readSession", () => {
  it("is signed out without calling the API when there is no usable token", async () => {
    const calls = stubFetch(() => json({}));
    for (const token of [undefined, "", "bad token", "x;y=1"]) {
      assert.deepEqual(await readSession(token), { kind: "signed-out" });
    }
    assert.equal(calls.length, 0);
  });

  it("returns the user and login, sending only the session cookie", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    const calls = stubFetch(() => json({ user_id: "u-1", login: "octo" }));
    assert.deepEqual(await readSession("tok"), { kind: "signed-in", userId: "u-1", login: "octo" });
    assert.equal(calls[0]?.url, "http://api.test:9/auth/session");
    assert.deepEqual(calls[0]?.init?.headers, { cookie: "unfolding_session=tok" });
    assert.equal(calls[0]?.init?.cache, "no-store");
  });

  it("treats a missing or non-string login as no name", async () => {
    stubFetch(() => json({ user_id: "u-1" }));
    assert.deepEqual(await readSession("tok"), { kind: "signed-in", userId: "u-1", login: null });
    mock.restoreAll();
    stubFetch(() => json({ user_id: "u-1", login: 7 }));
    assert.deepEqual(await readSession("tok"), { kind: "signed-in", userId: "u-1", login: null });
  });

  it("maps 401 to signed out", async () => {
    stubFetch(() => json({}, 401));
    assert.deepEqual(await readSession("tok"), { kind: "signed-out" });
  });

  it("maps server errors, bad bodies and network failures to unavailable, never signed out", async () => {
    const cases: (() => Response | Promise<Response>)[] = [
      () => json({}, 500),
      () => json({}, 503),
      () => json({}, 403),
      () => new Response("not json", { status: 200 }),
      () => json({ login: "octo" }),
      () => json({ user_id: 5 }),
      () => json(null),
      () => json("text"),
      () => Promise.reject(new TypeError("fetch failed")),
      () => Promise.reject(new DOMException("timed out", "TimeoutError")),
    ];
    for (const respond of cases) {
      mock.restoreAll();
      stubFetch(respond);
      assert.deepEqual(await readSession("tok"), { kind: "unavailable" });
    }
  });
});

describe("endSession", () => {
  it("is ended only for 204, calling logout with the cookie and the web origin", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    process.env.UNFOLDING_WEB_ORIGIN = "https://app.test";
    const calls = stubFetch(() => new Response(null, { status: 204 }));
    assert.equal(await endSession("tok"), "ended");
    assert.equal(calls[0]?.url, "http://api.test:9/auth/logout");
    assert.equal(calls[0]?.init?.method, "POST");
    assert.deepEqual(calls[0]?.init?.headers, {
      cookie: "unfolding_session=tok",
      origin: "https://app.test",
    });
  });

  it("separates a permanent refusal (403) from a transient failure", async () => {
    stubFetch(() => json({}, 403));
    assert.equal(await endSession("tok"), "refused");
    for (const respond of [
      () => json({}, 500),
      () => json({}, 200),
      () => json({}, 401),
      () => Promise.reject(new TypeError("fetch failed")),
    ]) {
      mock.restoreAll();
      stubFetch(respond);
      assert.equal(await endSession("tok"), "unavailable");
    }
  });
});

describe("startInstall", () => {
  const redirectTo = (location: string, status = 303) =>
    new Response(null, { status, headers: { location } });

  it("posts with the session cookie and web origin, without following redirects", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    process.env.UNFOLDING_WEB_ORIGIN = "http://web.test:8";
    const calls = stubFetch(() =>
      redirectTo("https://github.com/apps/unfolding/installations/new?state=s"),
    );
    assert.deepEqual(await startInstall("tok"), {
      kind: "redirect",
      location: "https://github.com/apps/unfolding/installations/new?state=s",
    });
    assert.equal(calls[0]?.url, "http://api.test:9/integrations/github/install");
    assert.equal(calls[0]?.init?.method, "POST");
    assert.equal(calls[0]?.init?.redirect, "manual");
    assert.deepEqual(calls[0]?.init?.headers, {
      cookie: "unfolding_session=tok",
      origin: "http://web.test:8",
    });
  });

  it("maps 401 and 403 to their own outcomes", async () => {
    stubFetch(() => new Response(null, { status: 401 }));
    assert.deepEqual(await startInstall("tok"), { kind: "signed-out" });
    mock.restoreAll();
    stubFetch(() => new Response(null, { status: 403 }));
    assert.deepEqual(await startInstall("tok"), { kind: "refused" });
  });

  it("treats a missing route, provider failure, bad redirect or network error as unavailable", async () => {
    for (const respond of [
      () => new Response(null, { status: 404 }),
      () => new Response(null, { status: 503 }),
      () => new Response(null, { status: 200 }),
      () => redirectTo("https://evil.test/install"),
      () => redirectTo("http://github.com/apps/unfolding"),
      () => new Response(null, { status: 302 }),
    ]) {
      mock.restoreAll();
      stubFetch(respond);
      assert.deepEqual(await startInstall("tok"), { kind: "unavailable" });
    }
    mock.restoreAll();
    stubFetch(() => Promise.reject(new Error("down")));
    assert.deepEqual(await startInstall("tok"), { kind: "unavailable" });
  });
});

describe("isInstallLocation", () => {
  it("accepts only https github.com URLs", () => {
    assert.equal(isInstallLocation("https://github.com/apps/x/installations/new"), true);
    for (const bad of [null, "", "/local", "https://github.com.evil.test/x", "javascript:alert(1)"]) {
      assert.equal(isInstallLocation(bad), false, String(bad));
    }
  });
});
