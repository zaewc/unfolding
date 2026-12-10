import assert from "node:assert/strict";
import { test } from "node:test";
import { type LessonStep, type LessonView, lessonReturn, lessonSteps, parseReference, readLesson, STEP_ORDER } from "./lesson.ts";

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

test("a lesson opened from a feature detail returns to that feature with its trace context", () => {
  assert.equal(lessonReturn("p-1", "/projects/p-1/features/f-1?trace=t-2&dir=back&code=private&from=%2Fprojects%2Fp-1%3Ffocus%3Df-1%26code%3Dx"),
    "/projects/p-1/features/f-1?trace=t-2&dir=back&from=%2Fprojects%2Fp-1%3Ffocus%3Df-1");
  assert.equal(lessonReturn("p-1", "/projects/p-1/features/f-1?from=%2Fprojects%2Fp-1%2Ffeatures%2Ff-2"), "/projects/p-1/features/f-1");
  assert.equal(lessonReturn("p-1", "/projects/p-1/features/f-1?from=https%3A%2F%2Fevil.test"), "/projects/p-1/features/f-1?from=%2Fprojects%2Fp-1");
  assert.equal(lessonReturn("p-1", "/projects/p-1/features/f-1?from=%2Fprojects%2Fp-2%3Ffocus%3Df-1"), "/projects/p-1/features/f-1?from=%2Fprojects%2Fp-1");
  assert.equal(lessonReturn("p-1", "/projects/p-1/features/f-1?from=%2Fprojects%2Fp-1%3Fsel%3D%2Ffeatures%2Fx"), "/projects/p-1/features/f-1?from=%2Fprojects%2Fp-1%3Fsel%3D%252Ffeatures%252Fx");
  for (const from of ["/projects/p-2/features/f-1", "/projects/p-1/features/", "/projects/p-1/features/f-1/", "/projects/p-1/features/f-1/extra", "/projects/p-1/features/..%2f..%2fp-2", "/\\evil.test/projects/p-1/features/f-1"]) {
    assert.equal(lessonReturn("p-1", from), "/projects/p-1");
  }
});

const section = (step: LessonStep, references: string[] = []) => ({ step, body: `${step} 본문`, references });
const lesson = (sections: LessonView["sections"]): LessonView => ({
  title: "주문 상태 전이", version: "lv-1", snapshotSha: "0123456789abcdef", minutes: 6, sections,
  freshness: { state: "current", changed: [], needsReview: false }, progress: { stage: "learning", needsReverification: false },
});

test("code references follow the domain path:start-end rule and are never repaired", () => {
  assert.deepEqual(parseReference("src/a:b.ts:3-9"), { path: "src/a:b.ts", start: 3, end: 9 });
  for (const bad of ["src/a.ts", "src/a.ts:9-3", "src/a.ts:0-2", "src/a.ts:1-", "src/a.ts:-1-2", ":1-2", "src/a.ts:1-2 "]) {
    assert.equal(parseReference(bad), null, bad);
  }
});

test("lesson steps render only the five published steps in order", () => {
  const full = STEP_ORDER.map((step) => section(step, step === "understand" ? ["src/order.ts:10-24"] : []));
  assert.deepEqual(lessonSteps(lesson(full))?.[1].references, [{ path: "src/order.ts", start: 10, end: 24 }]);
  assert.equal(lessonSteps(lesson(full.slice(0, 4))), null);
  assert.equal(lessonSteps(lesson([full[1], full[0], ...full.slice(2)])), null);
  assert.equal(lessonSteps(lesson([{ ...full[0], body: "  " }, ...full.slice(1)])), null);
  assert.equal(lessonSteps(lesson([full[0], section("understand", ["src/order.ts"]), ...full.slice(2)])), null);
});

test("a stale lesson keeps its published steps so the page shows them with the stale mark", () => {
  const stale = { ...lesson(STEP_ORDER.map((step) => section(step))), freshness: { state: "stale", changed: ["src/order.ts"], needsReview: true } } satisfies LessonView;
  assert.equal(lessonSteps(stale)?.length, 5);
});
