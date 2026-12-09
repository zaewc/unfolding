import assert from "node:assert/strict";
import { test } from "node:test";
import { compare, displayPeriod, group, LARGE, overlap, periodLabel, placeBar, SMALL } from "./timeline.ts";

function must<T>(value: T | null | undefined): T {
  assert.ok(value);
  return value;
}
const get = (id: string) => must(SMALL.find((e) => e.id === id));

test("unknown, AI-candidate-only and partial periods stay out of the year groups", () => {
  const { years, partial, unknown } = group(SMALL, "time");
  assert.deepEqual(unknown.map((e) => e.id), ["e4", "e6"]);
  assert.deepEqual(partial.map((e) => e.id), ["e5", "e10"]);
  assert.deepEqual(years.map((y) => y.year), [2018, 2019, 2020, 2021, 2022, 2024]);
  assert.deepEqual(group(SMALL, "recent").years.map((y) => y.year)[0], 2024);
});

test("overlap is judged only when both bounds are known", () => {
  assert.equal(overlap(get("e1"), get("e2")), "yes");
  assert.equal(overlap(get("e1"), get("e3")), "no");
  assert.equal(overlap(get("e1"), get("e5")), "unknown");
  assert.equal(overlap(get("e1"), get("e9")), "unknown");
});

test("labels keep the written precision and prefer the user correction", () => {
  assert.equal(periodLabel(displayPeriod(get("e3"))), "2020년 – 2020년");
  assert.equal(periodLabel(displayPeriod(get("e8"))), "2018년 4월 – 2019년 1월");
  assert.equal(periodLabel(displayPeriod(get("e6"))), "기간 알 수 없음");
});

test("bars are clipped to the window and start-only marks are not stretched", () => {
  const start = must(placeBar(displayPeriod(get("e5")), 2015, 2024));
  assert.equal(start.open, true);
  assert.ok(start.width < 2);
  const clipped = must(placeBar(displayPeriod(get("e8")), 2019, 2024));
  assert.equal(clipped.before, true);
  assert.equal(placeBar(displayPeriod(get("e3")), 2021, 2024), null);
  assert.equal(must(placeBar(displayPeriod(get("e9")), 2015, 2024)).after, true);
});

test("comparison keeps the picked order and has no totals", () => {
  const cols = compare(SMALL, ["e9", "e1", "e2"]);
  assert.deepEqual(cols.map((c) => c.id), ["e9", "e1"]);
  assert.equal(cols[0].cases[0].access, "unavailable");
  assert.ok(cols.every((c) => !("score" in c) && !("total" in c)));
});

test("the large set spans 15 years with 60 entries", () => {
  assert.equal(LARGE.length, 60);
  const { years, unknown } = group(LARGE, "time");
  assert.equal(years.length, 15);
  assert.equal(unknown.length, 3);
});
