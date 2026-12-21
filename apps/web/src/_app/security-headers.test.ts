import assert from "node:assert/strict";
import { it } from "node:test";
import { HSTS, contentSecurityPolicy, newNonce, securityHeaderRules } from "./security-headers.ts";

it("sends baseline headers on every route and HSTS only over https", () => {
  const [all, https] = securityHeaderRules();
  assert.equal(all.source, "/:path*");
  const keys = all.headers.map((h) => h.key);
  for (const key of ["X-Frame-Options", "X-Content-Type-Options", "Referrer-Policy", "Permissions-Policy"]) {
    assert.ok(keys.includes(key), key);
  }
  assert.ok(!keys.includes(HSTS.key), "HSTS must not be unconditional");
  // The enforced CSP comes from proxy.ts with a per-request nonce; a second policy here would intersect with it.
  assert.ok(!keys.some((k) => k.startsWith("Content-Security-Policy")), "no static CSP");
  assert.deepEqual(https.has, [{ type: "header", key: "x-forwarded-proto", value: "https" }]);
  assert.deepEqual(https.headers, [HSTS]);
});

it("makes a fresh 128-bit nonce each time", () => {
  const nonces = new Set(Array.from({ length: 100 }, newNonce));
  assert.equal(nonces.size, 100);
  for (const n of nonces) {
    assert.equal(Buffer.from(n, "base64").length, 16);
  }
});

it("enforces scripts by nonce and strict-dynamic, never unsafe-inline", () => {
  const directives = new Map(
    contentSecurityPolicy("abc").split("; ").map((d) => {
      const [name, ...values] = d.split(" ");
      return [name, values.join(" ")];
    }),
  );
  assert.equal(directives.get("script-src"), "'self' 'nonce-abc' 'strict-dynamic'");
  // A nonce in style-src would make browsers ignore 'unsafe-inline'.
  assert.equal(directives.get("style-src"), "'self' 'unsafe-inline'");
  assert.equal(directives.get("default-src"), "'self'");
  assert.equal(directives.get("frame-ancestors"), "'none'");
  assert.equal(directives.get("object-src"), "'none'");
  assert.equal(directives.get("base-uri"), "'self'");
  assert.equal(directives.get("form-action"), "'self'");
  assert.match(contentSecurityPolicy("abc", true), /script-src 'self' 'nonce-abc' 'strict-dynamic' 'unsafe-eval';/);
  assert.doesNotMatch(contentSecurityPolicy("abc"), /unsafe-eval/);
});
