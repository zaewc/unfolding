// [제안] Shapes pending the HTTP contract. QuestionView mirrors the serialized view in
// crates/domain/src/learning/assessment.rs (#55); it never carries correct keys and the UI must
// not expect them. Answer and AnswerError follow the domain variants, but the domain does not
// serialize them yet, so their wire form (`type` tag, snake_case) is a guess, as are where
// questions sit in the lesson (`PracticeView`), the version pair sent with an answer, and
// `QuestionResult`, which has no domain counterpart.
export interface Choice { readonly id: string; readonly text: string }

export type QuestionView = { readonly id: string; readonly prompt: string } & (
  | { readonly type: "multiple_choice"; readonly options: readonly Choice[]; readonly multiple: boolean }
  | { readonly type: "fill_blank"; readonly blanks: number }
  | { readonly type: "code_order"; readonly lines: readonly Choice[] }
);

export type Answer =
  | { readonly type: "multiple_choice"; readonly selected: readonly string[] }
  | { readonly type: "fill_blank"; readonly blanks: readonly string[] }
  | { readonly type: "code_order"; readonly order: readonly string[] };

export type AnswerError = "version_mismatch" | "answer_revealed" | "kind_mismatch" | "incomplete" | "invalid";

// The domain grades right or wrong only (no partial credit). `unsupported` covers #56 AI-graded
// answers, which this UI does not grade or show beyond that label.
export type QuestionResult =
  | { readonly kind: "graded"; readonly correct: boolean; readonly explanation?: string }
  | { readonly kind: "error"; readonly error: AnswerError }
  | { readonly kind: "unsupported" };

export interface PracticeView {
  readonly version: { readonly lesson: string; readonly assessment: string };
  readonly questions: readonly QuestionView[];
}

// What the learner has entered so far: selected ids, blank texts, or the current line order.
export type Draft = readonly string[];

export const emptyDraft = (q: QuestionView): Draft =>
  q.type === "fill_blank" ? Array<string>(q.blanks).fill("") : q.type === "code_order" ? q.lines.map((l) => l.id) : [];

// Same checks the server makes before grading, so submit stays disabled instead of failing.
export function draftProblem(q: QuestionView, draft: Draft): "incomplete" | "invalid" | null {
  const known = (choices: readonly Choice[]) =>
    new Set(draft).size === draft.length && draft.every((id) => choices.some((c) => c.id === id));
  switch (q.type) {
    case "multiple_choice":
      if (draft.length === 0) {return "incomplete";}
      return (!q.multiple && draft.length > 1) || !known(q.options) ? "invalid" : null;
    case "fill_blank":
      if (draft.length > q.blanks) {return "invalid";}
      return draft.length < q.blanks || draft.some((b) => !b.trim()) ? "incomplete" : null;
    case "code_order":
      if (draft.length < q.lines.length) {return "incomplete";}
      return draft.length > q.lines.length || !known(q.lines) ? "invalid" : null;
  }
}

export function buildAnswer(q: QuestionView, draft: Draft): Answer | null {
  if (draftProblem(q, draft)) {return null;}
  switch (q.type) {
    case "multiple_choice": return { type: q.type, selected: [...draft] };
    case "fill_blank": return { type: q.type, blanks: [...draft] };
    case "code_order": return { type: q.type, order: [...draft] };
  }
}

export function toggle(draft: Draft, id: string, multiple: boolean): Draft {
  if (!multiple) {return [id];}
  return draft.includes(id) ? draft.filter((x) => x !== id) : [...draft, id];
}

export function move(draft: Draft, index: number, by: -1 | 1): Draft {
  const to = index + by;
  if (to < 0 || to >= draft.length) {return draft;}
  const next = [...draft];
  [next[index], next[to]] = [next[to], next[index]];
  return next;
}

export const ERROR_COPY: Record<AnswerError, string> = {
  version_mismatch: "레슨이나 문항이 바뀌어 이 답안은 채점하지 않았습니다. 새 버전의 문항으로 다시 풀어 주세요.",
  answer_revealed: "정답을 이미 확인한 시도라 채점하지 않았습니다. 이해도 기록에도 남지 않습니다.",
  kind_mismatch: "문항 유형과 다른 답안이라 채점하지 않았습니다. 다시 열어 풀어 주세요.",
  incomplete: "아직 답하지 않은 부분이 있습니다. 모두 채운 뒤 제출해 주세요.",
  invalid: "답안 형식이 맞지 않아 채점하지 않았습니다. 선택을 확인해 주세요.",
};
