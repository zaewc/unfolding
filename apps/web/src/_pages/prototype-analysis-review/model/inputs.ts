// #516 design review: rename / merge / wrong inputs on synthetic data. Not repository data.
import type { Override, OverrideError, ReviewItem, ReviewSnapshot } from "@/entities/analysis-review";

export const snapshot: ReviewSnapshot = {
  snapshotId: "fixture-snapshot",
  targetSha: "4f2c9a1e7b3d5c6a8e0f1b2c3d4e5f6a7b8c9d0e",
  candidates: [
    { id: "f-login", kind: "feature", name: "로그인", evidence: "direct", references: 6 },
    { id: "f-session", kind: "feature", name: "세션 유지", evidence: "partial", references: 3 },
    { id: "f-checkout", kind: "feature", name: "주문 결제", evidence: "direct", references: 9 },
    { id: "f-admin", kind: "feature", name: "관리자 도구", evidence: "insufficient", references: 1 },
    { id: "f-legacy", kind: "feature", name: "레거시 export", evidence: "insufficient", references: 0 },
    { id: "t-postgres", kind: "technology", name: "PostgreSQL", evidence: "direct", references: 12 },
    { id: "t-pg", kind: "technology", name: "pg 드라이버", evidence: "direct", references: 4 },
    { id: "t-redis", kind: "technology", name: "Redis", evidence: "insufficient", references: 0 },
  ],
};

/** One hidden and one wrong item, so the merge picker has something to leave out. */
export const initialOverrides: readonly Override[] = [
  { targetId: "f-admin", seenName: "관리자 도구", kind: "hide" },
  { targetId: "t-redis", seenName: "Redis", kind: "wrong", note: "캐시는 아직 설계만 있고 코드에서 쓰지 않습니다." },
];

/** Synthetic code references shown when a user opens "코드 근거 보기" (fixture, not repository data). */
export const SAMPLE_REFS: Readonly<Record<string, readonly { path: string; lines: string }[]>> = {
  "f-login": [{ path: "src/auth/login.ts", lines: "12–48" }, { path: "src/auth/password.ts", lines: "5–30" }, { path: "src/routes/login.tsx", lines: "1–64" }],
  "f-session": [{ path: "src/auth/session.ts", lines: "8–40" }, { path: "src/middleware/session.ts", lines: "3–22" }],
  "f-checkout": [{ path: "src/orders/checkout.ts", lines: "20–110" }, { path: "src/payments/charge.ts", lines: "4–52" }, { path: "src/routes/checkout.tsx", lines: "1–90" }],
  "f-admin": [{ path: "src/admin/index.ts", lines: "1–15" }],
  "f-legacy": [],
  "t-postgres": [{ path: "src/db/client.ts", lines: "1–25" }, { path: "src/db/migrations/001_init.sql", lines: "1–60" }, { path: "src/orders/repository.ts", lines: "10–80" }],
  "t-pg": [{ path: "src/db/client.ts", lines: "1–25" }, { path: "src/db/pool.ts", lines: "3–30" }],
  "t-redis": [],
};

/** Weakest evidence first, decided from the analysis alone so a button press never moves a row. */
export const ATTENTION_ORDER = { insufficient: 0, partial: 1, direct: 2 } as const;

export const LIMIT = { rename: 120, wrong: 500 } as const;

/** Errors a form can show: validateOverride's codes, the server limits, and the server's reasonless 400. */
export type InputError = OverrideError | "too-long" | "no-choice" | "refused";

export function inputError(kind: "rename" | "merge" | "wrong", error: InputError, length = 0): string {
  switch (error) {
    case "empty-text": return kind === "rename" ? "새 이름을 입력해 주세요. 공백만으로는 저장할 수 없습니다." : "잘못된 이유를 입력해 주세요. 공백만으로는 저장할 수 없습니다.";
    case "too-long": return `${kind === "rename" ? "이름은" : "메모는"} ${LIMIT[kind === "rename" ? "rename" : "wrong"]}자 이하로 입력해 주세요. 지금 ${length}자입니다.`;
    case "unknown-target": return kind === "merge" ? "선택한 병합 대상을 현재 분석 결과에서 찾을 수 없습니다. 새로고침한 뒤 다시 골라 주세요." : "이 항목을 현재 분석 결과에서 찾을 수 없습니다. 새로고침한 뒤 다시 확인해 주세요.";
    case "no-choice": return "병합할 대상을 골라 주세요.";
    case "merge-self": return "자기 자신에게는 병합할 수 없습니다. 다른 항목을 골라 주세요.";
    case "merge-kind": return "같은 종류끼리만 병합할 수 있습니다. 기능은 기능으로, 기술은 기술로 병합해 주세요.";
    case "merge-cycle": return "선택한 항목이 이미 이 항목으로 병합되어 있어 순환이 생깁니다. 다른 항목을 골라 주세요.";
    case "merge-into-excluded": return "숨기거나 잘못됨으로 표시한 항목으로는 병합할 수 없습니다. 그 항목을 먼저 되돌려 주세요.";
    case "refused": return "저장하지 않았습니다. 서버가 이 판정을 받아들이지 않았습니다. 그사이 분석 결과가 바뀌었을 수 있으니 새로고침한 뒤 다시 확인해 주세요.";
  }
}

/** Merge picker: current same-kind candidates, without the item itself and without hidden or wrong ones. */
export function mergeTargets<T extends Pick<ReviewItem, "id" | "kind" | "status">>(items: readonly T[], self: T): T[] {
  return items.filter((i) => i.kind === self.kind && i.id !== self.id && i.status !== "hidden" && i.status !== "wrong");
}

// Rust str::trim (Unicode White_Space): unlike JS trim it strips U+0085 and keeps U+FEFF.
const EDGES = /^[\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+|[\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+$/gu;
export const trimLikeServer = (text: string) => text.replace(EDGES, "");

/** Characters as the server counts them: Unicode scalar values after trimming (domain review.rs). */
export const length = (text: string) => Array.from(trimLikeServer(text)).length;

/** Text check before validateOverride: the server refuses over-limit text without saying why. */
export function textError(kind: "rename" | "wrong", text: string): InputError | null {
  if (trimLikeServer(text) === "") {
    return "empty-text";
  }
  return length(text) > LIMIT[kind] ? "too-long" : null;
}

// Review states (?state=<slug>): each opens one form with its error already shown.
export const STATES = [
  { slug: "rename-empty", label: "이름 비어 있음", open: { id: "f-login", input: "rename" }, error: "empty-text" },
  { slug: "rename-long", label: "이름 120자 초과", open: { id: "f-login", input: "rename" }, error: "too-long" },
  { slug: "wrong-empty", label: "메모 비어 있음", open: { id: "f-session", input: "wrong" }, error: "empty-text" },
  { slug: "wrong-long", label: "메모 500자 초과", open: { id: "f-session", input: "wrong" }, error: "too-long" },
  { slug: "unknown-target", label: "대상 없음", open: { id: "f-checkout", input: "merge" }, error: "unknown-target" },
  { slug: "merge-self", label: "자기 병합", open: { id: "f-checkout", input: "merge" }, error: "merge-self" },
  { slug: "merge-kind", label: "다른 종류 병합", open: { id: "f-checkout", input: "merge" }, error: "merge-kind" },
  { slug: "merge-cycle", label: "병합 순환", open: { id: "f-checkout", input: "merge" }, error: "merge-cycle" },
  { slug: "merge-into-excluded", label: "제외 항목으로 병합", open: { id: "f-checkout", input: "merge" }, error: "merge-into-excluded" },
  { slug: "refused", label: "서버 거부(400)", open: { id: "t-pg", input: "merge" }, error: "refused" },
  { slug: "no-choice", label: "병합 대상 미선택", open: { id: "f-checkout", input: "merge" }, error: "no-choice" },
  { slug: "no-snapshot", label: "게시된 결과 없음", open: null, error: null },
] as const satisfies readonly { slug: string; label: string; open: { id: string; input: "rename" | "merge" | "wrong" } | null; error: InputError | null }[];
