"use client";

import { useEffect, useId, useRef, useState } from "react";
import {
  type Answer, buildAnswer, draftProblem, emptyDraft, ERROR_COPY, move, type QuestionResult, type QuestionView, toggle,
} from "../model/question";

const PROBLEM_COPY = { incomplete: "모든 부분에 답하면 제출할 수 있습니다.", invalid: "선택을 확인해 주세요." };

// Focus moves to a result that arrives after the page loaded, not to results already shown.
function Result({ result, focus }: { result: QuestionResult; focus: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { if (focus) {box.current?.focus();} }, [result, focus]);
  const [title, text] = result.kind === "unsupported"
    ? ["채점 미지원", "이 답안은 AI 채점(#56)이 연결된 뒤 채점합니다. 지금은 결과나 이해도 기록이 없습니다."]
    : result.kind === "error"
      ? ["채점하지 않음", ERROR_COPY[result.error]]
      : [result.correct ? "✓ 정답" : "✗ 오답", result.explanation];
  const wrong = result.kind === "graded" && !result.correct;
  return (
    <div ref={box} tabIndex={-1} role="status" className={`mt-4 rounded border border-l-4 bg-surface p-3 ${wrong || result.kind === "error" ? "border-error" : "border-muted"}`}>
      <strong>{title}</strong>
      {text ? <p className="mt-1 mb-0 whitespace-pre-line [overflow-wrap:anywhere]">{text}</p> : null}
    </div>
  );
}

// One #55 question. Grading stays on the server: `result` arrives as view data and `onSubmit`
// is not connected until the HTTP API exists.
export function PracticeQuestion({ question, number, result, onSubmit }: {
  question: QuestionView;
  number: number;
  result?: QuestionResult;
  onSubmit?: (answer: Answer) => void;
}) {
  const [draft, setDraft] = useState(() => emptyDraft(question));
  const [tried, setTried] = useState(false);
  const [shown] = useState(() => JSON.stringify(result));
  const [moved, setMoved] = useState("");
  const list = useRef<HTMLOListElement>(null);
  const hint = useId();
  const problem = draftProblem(question, draft);
  const answer = buildAnswer(question, draft);
  const label = (id: string) => (question.type === "code_order" ? question.lines.find((l) => l.id === id)?.text : "");
  // Keep focus on the moved line so repeated presses keep moving it; announce the new position.
  const shift = (index: number, by: -1 | 1) => {
    const to = index + by;
    setDraft(move(draft, index, by));
    setMoved(`${to + 1}번째 줄로 옮김: ${label(draft[index]) ?? ""}`);
    requestAnimationFrame(() => {
      const buttons = [...(list.current?.children[to].querySelectorAll("button") ?? [])].filter((b) => !b.disabled);
      (buttons.find((b) => b.dataset.by === String(by)) ?? buttons.at(0))?.focus();
    });
  };

  return (
    <form
      className="my-6"
      onSubmit={(event) => { event.preventDefault(); setTried(true); if (answer) {onSubmit?.(answer);} }}
    >
      <fieldset className="m-0 min-w-0 rounded border border-border p-4">
        <legend className="px-1 font-semibold [overflow-wrap:anywhere]">문항 {number}. {question.prompt}</legend>
        {question.type === "multiple_choice" ? (
          <>
            <p className="mt-0 text-sm">{question.multiple ? "정답을 모두 고르세요." : "하나를 고르세요."}</p>
            {question.options.map((option) => (
              <label key={option.id} className="my-2 flex min-h-11 items-center gap-2 [overflow-wrap:anywhere]">
                <input
                  type={question.multiple ? "checkbox" : "radio"}
                  name={question.id}
                  checked={draft.includes(option.id)}
                  onChange={() => { setDraft(toggle(draft, option.id, question.multiple)); }}
                />
                <span>{option.text}</span>
              </label>
            ))}
          </>
        ) : null}
        {question.type === "fill_blank"
          ? draft.map((value, index) => (
            <label key={index} className="my-2 flex flex-wrap items-center gap-2">
              <span>빈칸 {index + 1}</span>
              <input
                className="min-h-11 min-w-0 flex-[1_1_10rem] rounded border border-muted bg-elevated px-2 font-mono text-base"
                value={value}
                onChange={(event) => { setDraft(draft.map((v, i) => (i === index ? event.target.value : v))); }}
              />
            </label>
          ))
          : null}
        {question.type === "code_order" ? (
          <>
            <p className="mt-0 text-sm">위·아래 버튼으로 줄을 실행 순서대로 옮기세요.</p>
            <ol ref={list} className="m-0 list-none p-0">
              {draft.map((id, index) => (
                <li key={id} className="my-2 flex flex-wrap items-center gap-2 rounded border border-border p-2">
                  <span className="text-sm">{index + 1}</span>
                  <code className="min-w-0 flex-[1_1_16rem] whitespace-pre-wrap [overflow-wrap:anywhere]">{label(id)}</code>
                  <button type="button" className="button" data-by="-1" disabled={index === 0} aria-label={`${index + 1}번째 줄 위로`} onClick={() => { shift(index, -1); }}>↑ 위로</button>
                  <button type="button" className="button" data-by="1" disabled={index === draft.length - 1} aria-label={`${index + 1}번째 줄 아래로`} onClick={() => { shift(index, 1); }}>↓ 아래로</button>
                </li>
              ))}
            </ol>
            <p aria-live="polite" className="mb-0 text-sm [overflow-wrap:anywhere]">{moved}</p>
          </>
        ) : null}
      </fieldset>
      <p className="mt-3 flex flex-wrap items-center gap-3">
        <button type="submit" className="button primary disabled:cursor-not-allowed" aria-describedby={hint} disabled={!answer}>제출</button>
        <span id={hint} aria-live="polite" className="text-sm">
          {problem ? PROBLEM_COPY[problem] : tried && !onSubmit && !result ? "채점 연결 전이라 답안을 보내지 않았습니다." : ""}
        </span>
      </p>
      {result ? <Result result={result} focus={JSON.stringify(result) !== shown} /> : null}
    </form>
  );
}
