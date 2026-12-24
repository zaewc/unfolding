import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION } from "./transfer-notice.ts";

test("covers every required notice item", () => {
  assert.deepEqual(
    TRANSFER_NOTICE.items.map((item) => item.id),
    ["data", "purpose", "recipient", "retention", "refusal", "withdrawal"],
  );
});

test("states provider deletion only as the provider's own statement", () => {
  const retention = TRANSFER_NOTICE.items.find((item) => item.id === "retention")?.text ?? "";
  assert.match(retention, /공급자 안내상[^.]*30일/);
  assert.match(retention, /unfolding이 보장하지 않습니다/);
});

// A stored notice_version must identify one text. If this fails, raise the version and
// then update both values here.
test("a changed text needs a new version", () => {
  const digest = createHash("sha256").update(JSON.stringify(TRANSFER_NOTICE)).digest("hex").slice(0, 16);
  assert.deepEqual([TRANSFER_NOTICE_VERSION, digest], [1, "8158d8b4a2db576f"]);
});
