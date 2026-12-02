import assert from "node:assert/strict";
import { test } from "node:test";
import { featureReturn, readFeatureDetail } from "./feature.ts";

test("an unavailable flow source is distinct from an empty flow", async () => {
  assert.equal((await readFeatureDetail()).kind, "not-connected");
});

test("return context stays in the same project's overview or lesson", () => {
  assert.equal(featureReturn("p-1", "/projects/p-1?snapshot=s&focus=f&sel=n&trail=a&exp=b&kind=module&ev=confirmed&scale=125&trace=t&dir=back&code=private#ignored"),
    "/projects/p-1?snapshot=s&focus=f&sel=n&trail=a&exp=b&kind=module&ev=confirmed&scale=125&trace=t&dir=back");
  assert.equal(featureReturn("p-1", "/projects/p-1/lesson/l-1?trace=t&from=%2Fprojects%2Fp-1%3Fsel%3Dn"),
    "/projects/p-1/lesson/l-1?trace=t&from=%2Fprojects%2Fp-1%3Fsel%3Dn");
  for (const from of [undefined, "", "https://evil.test/projects/p-1", "//evil.test", "/\\evil.test", "/projects/p-2", "/projects/p-1/../p-2", "/projects/p-1%2f..%2fp-2", "/projects/p-1/lesson/a/b", "/projects/p-1/lesson/%2f", "javascript:alert(1)"]) {
    assert.equal(featureReturn("p-1", from), "/projects/p-1");
  }
  assert.equal(featureReturn("p-1", ["/projects/p-1?sel=first&sel=second", "//evil.test"]), "/projects/p-1?sel=first");
  assert.equal(featureReturn("p-1", "/projects/p-1/lesson/l-1?from=https://evil.test"), "/projects/p-1/lesson/l-1");
});
