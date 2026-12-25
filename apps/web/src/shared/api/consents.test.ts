import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { readAiTextUsable } from "./consents.ts";

afterEach(() => {
  mock.restoreAll();
  delete process.env.UNFOLDING_API_ORIGIN;
});

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
const items = (usable: unknown) => ({
  generation: 1,
  items: [
    { item: "storage", granted: true, usable: true },
    { item: "ai_text", granted: true, usable },
  ],
});

describe("readAiTextUsable", () => {
  it("is true only when the ai_text item is usable", async () => {
    process.env.UNFOLDING_API_ORIGIN = "http://api.test:9";
    const fetched = mock.method(globalThis, "fetch", () => Promise.resolve(json(items(true))));
    assert.equal(await readAiTextUsable("tok"), true);
    const [url, init] = fetched.mock.calls[0]?.arguments ?? [];
    assert.equal(url, "http://api.test:9/consents");
    assert.deepEqual(init?.headers, { cookie: "unfolding_session=tok" });
  });

  it("is false when not usable, missing, malformed or unreadable", async () => {
    const answers: (() => Response)[] = [
      () => json(items(false)),
      () => json(items("true")),
      () => json({ generation: 1, items: [{ item: "storage", granted: true, usable: true }] }),
      () => json({ generation: 1, items: [null] }),
      () => json({ items: { ai_text: { usable: true } } }),
      () => json({}),
      () => json(null),
      () => json(items(true), 401),
      () => json(items(true), 500),
      () => new Response("oops"),
      () => {
        throw new Error("down");
      },
    ];
    for (const [index, answer] of answers.entries()) {
      mock.restoreAll();
      mock.method(globalThis, "fetch", () => new Promise<Response>((resolve) => { resolve(answer()); }));
      assert.equal(await readAiTextUsable("tok"), false, `answer ${String(index)}`);
    }
  });
});
