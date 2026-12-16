// Input rules for the commands that need text or a target (rename, merge, wrong).
// Limits and trimming mirror the server (crates/domain/src/analysis/review.rs); the server stays the authority.
import type { OverrideError, ReviewItem } from "./review";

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

