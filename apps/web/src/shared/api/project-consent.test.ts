import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { readProjectConsent, writeProjectConsent } from "./project-consent.ts";

const ID = "11111111-2222-4333-8444-555555555555";
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
const error = (code: string, status: number) => json({ error: { code } }, status);
const answer = (response: () => Response) => {
  mock.restoreAll();
  return mock.method(globalThis, "fetch", () => Promise.resolve(response()));
};

afterEach(() => {
  mock.restoreAll();
});

describe("readProjectConsent", () => {
  it("reads the stored state", async () => {
    const fetched = answer(() => json({ granted: true, notice_version: 3, user_consent_usable: false }));
    assert.deepEqual(await readProjectConsent("tok", ID), {
      kind: "ok",
      consent: { granted: true, noticeVersion: 3, userConsentUsable: false },
    });
    assert.match(fetched.mock.calls[0]?.arguments[0] as string, new RegExp(`/projects/${ID}/code-transfer-consent$`));
  });

  it("never guesses a state it could not read", async () => {
    const cases: [() => Response, string][] = [
      [() => json({}, 401), "signed-out"],
      [() => error("not_found", 404), "not-found"],
      [() => error("deletion_pending", 503), "deleting"],
      [() => json({}, 503), "unavailable"],
      [() => json({}, 500), "unavailable"],
      [() => json({ granted: true, user_consent_usable: true }), "unavailable"],
      [() => json({ granted: "true", notice_version: 1, user_consent_usable: true }), "unavailable"],
      [() => json(null), "unavailable"],
      [() => new Response("oops"), "unavailable"],
    ];
    for (const [response, kind] of cases) {
      answer(response);
      assert.equal((await readProjectConsent("tok", ID)).kind, kind);
    }
  });
});

describe("writeProjectConsent", () => {
  it("sends only the decision and the notice version", async () => {
    const fetched = answer(() => new Response(null, { status: 204 }));
    assert.equal(await writeProjectConsent("tok", ID, true, 4), "saved");
    const init = fetched.mock.calls[0]?.arguments[1];
    assert.deepEqual(JSON.parse(init?.body as string), { granted: true, notice_version: 4 });
  });

  it("says saved only for a confirmed write", async () => {
    const cases: [() => Response, string][] = [
      [() => json({}), "unknown"],
      [() => error("code_transfer_consent_required", 403), "user-consent"],
      [() => error("forbidden", 403), "no-access"],
      [() => json({}, 401), "signed-out"],
      [() => json({}, 404), "not-found"],
      [() => error("deletion_pending", 503), "deleting"],
      [() => json({}, 503), "unknown"],
      [() => json({}, 500), "unknown"],
    ];
    for (const [response, want] of cases) {
      answer(response);
      assert.equal(await writeProjectConsent("tok", ID, true, 4), want);
    }
  });
});
