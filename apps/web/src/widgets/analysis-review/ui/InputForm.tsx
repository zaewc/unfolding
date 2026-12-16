"use client";

import { useEffect, useId, useRef, useState } from "react";
import {
  EVIDENCE_LABEL, LIMIT, type InputError, type Override, type ReviewItem, type ReviewSnapshot,
  inputError, length, mergeTargets, textError, trimLikeServer, validateOverride,
} from "@/entities/analysis-review";
import { HELP, type InputKind, LABEL, SECTION, STATUS } from "../model/copy";

/** rename, merge and wrong: the commands that need text or a target. `refused` is the server's reasonless 400. */
export function InputForm({ item, input, items, snapshot, overrides, pending, refused, onClose, onSubmit }: {
  item: ReviewItem; input: InputKind; items: readonly ReviewItem[];
  snapshot: ReviewSnapshot; overrides: readonly Override[];
  pending: boolean; refused: boolean;
  onClose: () => void; onSubmit: (override: Override) => void;
}) {
  const base = useId();
  const field = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const limit = input === "merge" ? 0 : LIMIT[input];
  const [text, setText] = useState(input === "rename" ? item.displayName : "");
  const [into, setInto] = useState("");
  const [error, setError] = useState<InputError | null>(null);
  const targets = mergeTargets(items, item);
  useEffect(() => { field.current?.focus(); }, []);

  const submit = () => {
    const seen = { targetId: item.id, seenName: item.analysisName };
    const next: Override = input === "rename" ? { ...seen, kind: "rename", name: trimLikeServer(text) }
      : input === "wrong" ? { ...seen, kind: "wrong", note: trimLikeServer(text) }
      : { ...seen, kind: "merge", intoId: into };
    // Pre-check only: the API validates again against the snapshot it holds.
    const found = input === "merge" ? (into === "" ? "no-choice" : null) : textError(input, text);
    const failed = found ?? validateOverride(snapshot, overrides, next);
    if (failed) {
      setError(failed);
      field.current?.focus();
      return;
    }
    setError(null);
    onSubmit(next);
  };

  const shown = error ?? (refused ? "refused" : null);
  const errorId = `${base}-error`;
  const countId = `${base}-count`;
  const describedBy = [shown && errorId, input !== "merge" && countId].filter(Boolean).join(" ") || undefined;
  return (
    <form
      id={`form-${item.id}`} aria-label={`${item.displayName} ${LABEL[input]}`} noValidate
      onSubmit={(e) => { e.preventDefault(); submit(); }}
      onKeyDown={(e) => { if (e.key === "Escape") { onClose(); } }}
      className="mt-3 grid max-w-xl gap-3 border-l-4 border-border bg-surface p-4"
    >
      <p className="note m-0">{HELP[input]}</p>
      {input === "merge" ? (
        <div className="choices">
          <fieldset aria-describedby={shown ? errorId : undefined}>
            <legend>&apos;{item.displayName}&apos; 항목을 어느 {SECTION[item.kind]} 후보에 합칠까요?</legend>
            {targets.length === 0 ? <p>합칠 수 있는 같은 종류의 후보가 없습니다.</p> : targets.map((t, i) => (
              <label key={t.id} className="choice">
                <input
                  ref={i === 0 ? field : undefined} type="radio" name={`${base}-into`} value={t.id}
                  checked={into === t.id} onChange={() => { setInto(t.id); setError(null); }}
                />
                <span>
                  <span className="choice-name">{t.displayName}</span>
                  <span className="choice-meta">{STATUS[t.status]} · {EVIDENCE_LABEL[t.evidence]} · 코드 근거 {t.references}개</span>
                </span>
              </label>
            ))}
          </fieldset>
        </div>
      ) : (
        <div className="field max-w-xl">
          <label htmlFor={`${base}-text`}>{input === "rename" ? "새 이름" : "어떤 점이 잘못됐나요? (필수)"}</label>
          {input === "rename" ? (
            <input ref={field} id={`${base}-text`} value={text} aria-invalid={shown ? true : undefined} aria-describedby={describedBy} onChange={(e) => { setText(e.target.value); setError(null); }} />
          ) : (
            <textarea
              ref={field} id={`${base}-text`} rows={3} value={text} aria-invalid={shown ? true : undefined} aria-describedby={describedBy}
              placeholder="예: 코드에서 쓰지 않는 기능이에요."
              onChange={(e) => { setText(e.target.value); setError(null); }}
              className="rounded border border-muted bg-elevated p-3 text-text"
            />
          )}
          <p id={countId} className="note m-0">{length(text)}/{limit}자</p>
        </div>
      )}
      {shown && <p id={errorId} role="alert" className="problem m-0">{inputError(input, shown, length(text))}</p>}
      <div className="flex flex-wrap gap-2">
        {(input !== "merge" || targets.length > 0) && (
          <button type="submit" className="button primary" disabled={pending}>
            {pending ? "저장하는 중" : input === "wrong" ? "아니라고 저장" : input === "merge" ? "합치기" : "저장"}
          </button>
        )}
        <button type="button" className="button" disabled={pending} onClick={onClose}>취소</button>
      </div>
    </form>
  );
}
