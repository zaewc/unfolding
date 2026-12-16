import assert from "node:assert/strict";
import { test } from "node:test";
import { type Override, type ReviewItem, type ReviewResult, type ReviewSnapshot, applyOverrides, validateOverride } from "./review.ts";

const first: ReviewSnapshot = {
  snapshotId: "s1",
  targetSha: "aaa",
  candidates: [
    { id: "f-checkout", kind: "feature", name: "Checkout", evidence: "direct", references: 6 },
    { id: "f-pay", kind: "feature", name: "Payment", evidence: "partial", references: 3 },
    { id: "f-legacy", kind: "feature", name: "Legacy export", evidence: "insufficient", references: 1 },
    { id: "f-admin", kind: "feature", name: "Admin", evidence: "direct", references: 4 },
    { id: "t-react", kind: "technology", name: "React", evidence: "direct", references: 9 },
  ],
};

const overrides: Override[] = [
  { kind: "rename", targetId: "f-checkout", seenName: "Checkout", name: "주문 결제" },
  { kind: "merge", targetId: "f-pay", seenName: "Payment", intoId: "f-checkout" },
  { kind: "hide", targetId: "f-legacy", seenName: "Legacy export" },
  { kind: "wrong", targetId: "f-admin", seenName: "Admin", note: "관리 화면이 아니라 내부 스크립트" },
  { kind: "accept", targetId: "f-checkout", seenName: "Checkout" },
];

// Re-analysis: new snapshot, same stable IDs, analysis renamed one, reordered, dropped one.
const second: ReviewSnapshot = {
  snapshotId: "s2",
  targetSha: "bbb",
  candidates: [
    { id: "t-react", kind: "technology", name: "React", evidence: "direct", references: 10 },
    { id: "f-admin", kind: "feature", name: "Admin", evidence: "direct", references: 4 },
    { id: "f-pay", kind: "feature", name: "Payments", evidence: "direct", references: 5 },
    { id: "f-checkout", kind: "feature", name: "Checkout flow", evidence: "direct", references: 7 },
  ],
};

function pick(result: ReviewResult, id: string): ReviewItem {
  const found = result.items.find((i) => i.id === id);
  assert.ok(found, `missing ${id}`);
  return found;
}
const item = (snapshot: ReviewSnapshot, id: string) => pick(applyOverrides(snapshot, overrides), id);

test("overrides persist after re-analysis", () => {
  for (const snapshot of [first, second]) {
    const checkout = item(snapshot, "f-checkout");
    assert.equal(checkout.displayName, "주문 결제");
    assert.equal(checkout.mergedFrom.length, 1);
    assert.ok(!applyOverrides(snapshot, overrides).items.some((i) => i.id === "f-pay"), "merged source is folded into its target");
    assert.equal(item(snapshot, "f-admin").status, "wrong");
    assert.equal(item(snapshot, "f-admin").usableForPath, false);
  }
});

test("analysis-side renames are flagged for recheck without dropping the user's name", () => {
  const checkout = item(second, "f-checkout");
  assert.equal(checkout.analysisName, "Checkout flow");
  assert.equal(checkout.displayName, "주문 결제");
  assert.match(checkout.recheck.join(" "), /Checkout → Checkout flow/);
  assert.deepEqual(item(first, "f-checkout").recheck, []);
});

test("overrides for candidates missing after re-analysis are kept as orphaned", () => {
  const result = applyOverrides(second, overrides);
  assert.deepEqual(result.orphaned.map((o) => o.targetId), ["f-legacy"]);
});

test("user corrections never become code facts", () => {
  const checkout = item(first, "f-checkout");
  assert.equal(checkout.evidence, "direct");
  assert.equal(checkout.analysisName, "Checkout");
  assert.equal(item(first, "f-legacy").usableForPath, false);
});

test("later decisions replace earlier ones; a rename stays", () => {
  const result = applyOverrides(first, [
    ...overrides,
    { kind: "hide", targetId: "f-checkout", seenName: "Checkout" },
  ]);
  const checkout = pick(result, "f-checkout");
  assert.equal(checkout.status, "hidden");
  assert.equal(checkout.displayName, "주문 결제");
});

test("invalid overrides are rejected", () => {
  const merge = (targetId: string, intoId: string): Override => ({ kind: "merge", targetId, seenName: "", intoId });
  assert.equal(validateOverride(first, [], merge("f-pay", "f-pay")), "merge-self");
  assert.equal(validateOverride(first, [], merge("f-pay", "t-react")), "merge-kind");
  assert.equal(validateOverride(first, overrides, merge("f-checkout", "f-pay")), "merge-cycle");
  assert.equal(validateOverride(first, [], { kind: "rename", targetId: "f-pay", seenName: "Payment", name: "  " }), "empty-text");
  assert.equal(validateOverride(first, [], { kind: "hide", targetId: "nope", seenName: "" }), "unknown-target");
  assert.equal(validateOverride(first, overrides, merge("t-react", "f-checkout")), "merge-kind");
  assert.equal(validateOverride(first, [], merge("f-admin", "f-checkout")), null);
});

test("text is trimmed and counted like the server: 120 / 500 Unicode scalar values", () => {
  const rename = (name: string) => validateOverride(first, [], { kind: "rename", targetId: "f-pay", seenName: "Payment", name });
  const wrong = (note: string) => validateOverride(first, [], { kind: "wrong", targetId: "f-pay", seenName: "Payment", note });
  assert.equal(rename("가".repeat(120)), null);
  assert.equal(rename("😀".repeat(120)), null, "characters, not UTF-16 units");
  assert.equal(rename("가".repeat(121)), "too-long");
  assert.equal(rename(` ${"가".repeat(120)} `), null, "surrounding spaces do not count");
  assert.equal(wrong("a".repeat(500)), null);
  assert.equal(wrong("a".repeat(501)), "too-long");
  assert.equal(wrong(`　${"가".repeat(500)}　`), null);
  assert.equal(wrong(`　${"가".repeat(501)}　`), "too-long");
});

test("blank text matches Rust str::trim: U+0085 is whitespace, U+FEFF is not", () => {
  const nel = "\u0085";
  const rename = (name: string) => validateOverride(first, [], { kind: "rename", targetId: "f-pay", seenName: "Payment", name });
  assert.equal(rename(`${nel}${"a".repeat(120)}${nel}`), null);
  assert.equal(rename(`${nel}${"a".repeat(121)}${nel}`), "too-long");
  assert.equal(rename(`${nel} `), "empty-text");
  assert.equal(rename("\ufeff"), null);
  assert.equal(validateOverride(first, [], { kind: "wrong", targetId: "f-pay", seenName: "Payment", note: "\ufeff" }), null);
});

test("only accepted candidates with code evidence feed learning paths", () => {
  assert.equal(item(first, "f-checkout").usableForPath, true);
  assert.equal(item(first, "t-react").status, "candidate");
  assert.equal(item(first, "t-react").usableForPath, false, "unreviewed is not accepted");
});

test("merged sources keep the user's label and flag their own re-analysis rename", () => {
  const checkout = item(second, "f-checkout");
  assert.deepEqual(checkout.mergedFrom, ["Payment"]);
  assert.ok(checkout.recheck.some((r) => r.includes("병합한 항목") && r.includes("Payment → Payments")));
});

test("a merge whose kinds diverged after re-analysis is not applied", () => {
  const third: ReviewSnapshot = {
    ...second,
    candidates: second.candidates.map((c) => (c.id === "f-pay" ? { ...c, kind: "technology" as const } : c)),
  };
  const result = applyOverrides(third, overrides);
  assert.ok(result.orphaned.some((o) => o.kind === "merge"));
  assert.ok(result.items.some((i) => i.id === "f-pay"));
});

test("restore undoes a merge, hide or wrong mark", () => {
  const result = applyOverrides(first, [
    ...overrides,
    { kind: "restore", targetId: "f-pay", seenName: "Payment" },
    { kind: "restore", targetId: "f-admin", seenName: "Admin" },
  ]);
  assert.equal(pick(result, "f-pay").status, "candidate");
  assert.equal(pick(result, "f-admin").status, "candidate");
});

test("merging into a hidden or wrong item is rejected", () => {
  const merge: Override = { kind: "merge", targetId: "f-checkout", seenName: "Checkout", intoId: "f-admin" };
  assert.equal(validateOverride(first, overrides, merge), "merge-into-excluded");
});

test("an orphaned merge does not revive the decision it replaced", () => {
  const result = applyOverrides(second, [
    { kind: "accept", targetId: "f-admin", seenName: "Admin" },
    { kind: "merge", targetId: "f-admin", seenName: "Admin", intoId: "f-legacy" },
  ]);
  const admin = pick(result, "f-admin");
  assert.equal(admin.status, "candidate");
  assert.equal(admin.usableForPath, false);
  assert.ok(admin.recheck.some((r) => r.includes("병합 대상을 찾지 못했습니다")));
});

test("merging into an item that already folds into a hidden survivor is rejected", () => {
  const existing: Override[] = [
    { kind: "merge", targetId: "f-pay", seenName: "Payment", intoId: "f-checkout" },
    { kind: "hide", targetId: "f-checkout", seenName: "Checkout" },
  ];
  const next: Override = { kind: "merge", targetId: "f-admin", seenName: "Admin", intoId: "f-pay" };
  assert.equal(validateOverride(first, existing, next), "merge-into-excluded");
});

test("a rename after an orphaned merge keeps the recheck warning", () => {
  const result = applyOverrides(second, [
    { kind: "merge", targetId: "f-admin", seenName: "Admin", intoId: "f-legacy" },
    { kind: "rename", targetId: "f-admin", seenName: "Admin", name: "운영 도구" },
  ]);
  const admin = pick(result, "f-admin");
  assert.equal(admin.displayName, "운영 도구");
  assert.ok(admin.recheck.some((r) => r.includes("병합 대상을 찾지 못했습니다")));
});
