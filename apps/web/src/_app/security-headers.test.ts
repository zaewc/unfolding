import assert from "node:assert/strict";
import { it } from "node:test";
import { HSTS, securityHeaderRules } from "./security-headers.ts";

it("sends baseline headers on every route and HSTS only over https", () => {
  const [all, https] = securityHeaderRules();
  assert.equal(all.source, "/:path*");
  const keys = all.headers.map((h) => h.key);
  for (const key of [
    "Content-Security-Policy",
    "Content-Security-Policy-Report-Only",
    "X-Content-Type-Options",
    "Referrer-Policy",
    "Permissions-Policy",
  ]) {
    assert.ok(keys.includes(key), key);
  }
  assert.ok(!keys.includes(HSTS.key), "HSTS must not be unconditional");
  assert.deepEqual(https.has, [{ type: "header", key: "x-forwarded-proto", value: "https" }]);
  assert.deepEqual(https.headers, [HSTS]);
  assert.equal(all.headers.find((h) => h.key === "Content-Security-Policy")?.value, "frame-ancestors 'none'");
});
