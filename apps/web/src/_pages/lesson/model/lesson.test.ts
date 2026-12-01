import assert from "node:assert/strict";
import { test } from "node:test";
import { lessonReturn, readLesson } from "./lesson.ts";

test("an unavailable lesson source is not presented as an empty lesson", async () => {
  assert.equal((await readLesson()).kind, "not-connected");
});

test("lesson return preserves overview context without following external or other project URLs", () => {
  assert.equal(lessonReturn("p-1", "/projects/p-1?snapshot=s-1&focus=f-2&sel=n-3&trail=a&exp=b&kind=module&ev=confirmed&scale=125&trace=t&dir=back&from=https://evil.test&code=private#ignored"),
    "/projects/p-1?snapshot=s-1&focus=f-2&sel=n-3&trail=a&exp=b&kind=module&ev=confirmed&scale=125&trace=t&dir=back");
  for (const from of [undefined, "", "https://evil.test/projects/p-1", "//evil.test/projects/p-1", "/\\evil.test/projects/p-1?sel=foreign", "/projects/p-2?sel=foreign", "/projects/p-1/../p-2", "/projects/p-1%2f..%2fp-2", "/projects/p-1/lesson/l-1", "javascript:alert(1)"]) {
    assert.equal(lessonReturn("p-1", from), "/projects/p-1");
  }
  assert.equal(lessonReturn("p-1", ["/projects/p-1?sel=first&sel=second", "//evil.test"]), "/projects/p-1?sel=first");
});
