import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { grantCodeConsent, readCodeConsent, withdrawCodeConsent } from "./consents.ts";

afterEach(() => {
  mock.restoreAll();
  delete process.env.UNFOLDING_API_ORIGIN;
});

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

const code = (granted: boolean, extra = {}) =>
  json({ items: [{ item: "ai_code", granted, usable: granted, available: true, notice_version: null, ...extra }] });

describe("readCodeConsent", () => {
  it("tells a closed switch and an earlier decision apart from no consent", async () => {
    mock.method(globalThis, "fetch", () => Promise.resolve(code(false, { available: false, notice_version: 2 })));
    assert.deepEqual(await readCodeConsent("tok"), {
      kind: "ok",
      consent: { granted: false, available: false, noticeVersion: 2 },
    });
  });

  it("reads the user's own consents with only their cookie", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    const fetched = mock.method(globalThis, "fetch", () => Promise.resolve(code(true)));
    assert.equal((await readCodeConsent("tok")).kind, "ok");
    const [url, init] = fetched.mock.calls[0]?.arguments ?? [];
    assert.equal(url, "http://api.test:9/consents");
    assert.deepEqual(init?.headers, { cookie: "unfolding_session=tok" });
  });

  it("never guesses a state it could not read", async () => {
    const answers: [() => Response, string][] = [
      [() => json({}, 401), "signed-out"],
      [() => json({}, 500), "unavailable"],
      [() => code(true, { available: undefined }), "unavailable"],
      [() => code("true" as unknown as boolean), "unavailable"],
      [() => json({ items: [null, { item: "storage", granted: true, available: true }] }), "unavailable"],
      [() => json({ items: { ai_code: {} } }), "unavailable"],
      [() => json(null), "unavailable"],
      [() => new Response("oops"), "unavailable"],
    ];
    for (const [answer, kind] of answers) {
      mock.restoreAll();
      mock.method(globalThis, "fetch", () => Promise.resolve(answer()));
      assert.equal((await readCodeConsent("tok")).kind, kind);
    }
  });
});

describe("writing the code consent", () => {
  it("sends the notice version, the scope and the age confirmation", async () => {
    const fetched = mock.method(globalThis, "fetch", () => Promise.resolve(code(true)));
    assert.equal(await grantCodeConsent("tok", 3), "saved");
    const [url, init] = fetched.mock.calls[0]?.arguments ?? [];
    assert.match(url as string, /\/consents\/ai_code\/grant$/);
    assert.deepEqual(JSON.parse(init?.body as string), {
      scope: "jeb:repository-code",
      notice_version: 3,
      age_14_plus_confirmed: true,
    });
  });

  it("says saved only when the answer shows the requested state", async () => {
    const cases: [() => Response, string, string][] = [
      [() => code(false), "unknown", "saved"],
      [() => code(true), "saved", "unknown"],
      [() => json({}, 400), "refused", "refused"],
      [() => json({}, 403), "refused", "refused"],
      [() => json({}, 401), "signed-out", "signed-out"],
      [() => json({}, 500), "unknown", "unknown"],
      [() => new Response("oops"), "unknown", "unknown"],
    ];
    for (const [answer, granted, withdrawn] of cases) {
      mock.restoreAll();
      mock.method(globalThis, "fetch", () => Promise.resolve(answer()));
      assert.equal(await grantCodeConsent("tok", 3), granted);
      assert.equal(await withdrawCodeConsent("tok"), withdrawn);
    }
  });
});
