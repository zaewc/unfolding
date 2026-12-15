"use client";

import { useEffect, useId, useRef, useState } from "react";
import { EVIDENCE_LABEL, type Override, type ReviewItem, applyOverrides, validateOverride } from "@/entities/analysis-review";
import { type InputError, initialOverrides, inputError, length, LIMIT, mergeTargets, snapshot, STATES, textError, trimLikeServer } from "../model/inputs";

type Input = "rename" | "merge" | "wrong";
type Open = { id: string; input: Input } | null;

const SECTION = { feature: "기능", technology: "기술" } as const;
const STATUS: Record<ReviewItem["status"], string> = { candidate: "확인 전", accepted: "수용함", hidden: "숨김", wrong: "잘못됨 표시" };
const LABEL: Record<Input, string> = { rename: "이름 바꾸기", merge: "병합", wrong: "잘못됨 표시" };
const triggerId = (id: string, input: Input) => `open-${input}-${id}`;

export function ReviewInputs({ state }: { state: string | null }) {
  const preset = STATES.find((s) => s.slug === state);
  const [overrides, setOverrides] = useState<readonly Override[]>(initialOverrides);
  const [open, setOpen] = useState<Open>(preset?.open ?? null);
  const [saved, setSaved] = useState<string | null>(null);

  if (state === "no-snapshot") {
    return (
      <section role="status" aria-labelledby="review-status" className="my-8 border-y border-border bg-surface px-4 py-6">
        <h2 id="review-status">아직 게시된 분석 결과가 없습니다</h2>
        <p>저장소는 연결되어 있습니다. 분석이 끝나 결과가 게시되면 기능·기술 후보가 여기에 나타납니다. 후보가 없다는 뜻은 아닙니다.</p>
      </section>
    );
  }

  const { items } = applyOverrides(snapshot, overrides);
  const close = (o: NonNullable<Open>) => {
    setOpen(null);
    // Return focus to the button that opened the form; after a merge it is gone, so go to the save status.
    requestAnimationFrame(() => { (document.getElementById(triggerId(o.id, o.input)) ?? document.getElementById("review-saved"))?.focus(); });
  };
  return (
    <>
      <p id="review-saved" role="status" tabIndex={-1} className="note">{saved ?? ""}</p>
      {(["feature", "technology"] as const).map((kind) => {
        const list = items.filter((i) => i.kind === kind);
        return (
          <section key={kind} aria-labelledby={`review-${kind}`} className="my-6">
            <h2 id={`review-${kind}`}>{SECTION[kind]} 후보 {list.length}개</h2>
            <ul className="m-0 list-none p-0">
              {list.map((item) => {
                const inputs: Input[] = item.status === "hidden" || item.status === "wrong" ? ["rename"] : ["rename", "merge", "wrong"];
                const here = open?.id === item.id ? open : null;
                return (
                  <li key={item.id} className="my-3 border-b border-border pb-3">
                    <h3>{item.displayName}<span className="note"> · {STATUS[item.status]}</span></h3>
                    <p className="note">
                      {EVIDENCE_LABEL[item.evidence]} · 코드 근거 {item.references}개
                      {item.renamed && ` · 분석 이름: ${item.analysisName}`}
                      {item.mergedFrom.length > 0 && ` · 병합됨: ${item.mergedFrom.join(", ")}`}
                    </p>
                    {item.notes.map((note) => <p key={note}>내 메모: {note}</p>)}
                    <div className="flex flex-wrap gap-2">
                      {inputs.map((input) => (
                        <button
                          key={input} id={triggerId(item.id, input)} type="button" className="button"
                          aria-expanded={here?.input === input} aria-controls={here?.input === input ? `form-${item.id}` : undefined}
                          onClick={() => { setSaved(null); setOpen(here?.input === input ? null : { id: item.id, input }); }}
                        >
                          {LABEL[input]}
                        </button>
                      ))}
                    </div>
                    {here && (
                      <InputForm
                        key={here.input} item={item} input={here.input} items={items} overrides={overrides}
                        preset={preset?.open?.id === item.id && preset.open.input === here.input ? preset.error : null}
                        focusOnOpen={preset?.open?.id !== item.id}
                        onClose={() => { close(here); }}
                        onSave={(next, message) => { setOverrides([...overrides, next]); setSaved(message); close(here); }}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </>
  );
}

function InputForm({ item, input, items, overrides, preset, focusOnOpen, onClose, onSave }: {
  item: ReviewItem; input: Input; items: readonly ReviewItem[]; overrides: readonly Override[];
  preset: InputError | null; focusOnOpen: boolean;
  onClose: () => void; onSave: (next: Override, message: string) => void;
}) {
  const base = useId();
  const field = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const limit = input === "merge" ? 0 : LIMIT[input];
  const [text, setText] = useState(preset === "too-long" ? "가".repeat(limit + 1) : input === "rename" && preset !== "empty-text" ? item.displayName : "");
  const [into, setInto] = useState("");
  const [error, setError] = useState<InputError | null>(preset);
  const targets = mergeTargets(items, item);
  useEffect(() => { if (focusOnOpen) { field.current?.focus(); } }, [focusOnOpen]);

  const submit = () => {
    const seen = { targetId: item.id, seenName: item.analysisName };
    const next: Override = input === "rename" ? { ...seen, kind: "rename", name: trimLikeServer(text) }
      : input === "wrong" ? { ...seen, kind: "wrong", note: trimLikeServer(text) }
      : { ...seen, kind: "merge", intoId: into };
    const found = input === "merge" ? (into === "" ? "no-choice" : null) : textError(input, text);
    // ponytail: the refused state stands in for the server's reasonless 400; phase 2 wires the real action.
    const failed = found ?? validateOverride(snapshot, overrides, next) ?? (preset === "refused" ? "refused" : null);
    if (failed) {
      setError(failed);
      field.current?.focus();
      return;
    }
    const target = targets.find((t) => t.id === into)?.displayName;
    onSave(next, input === "merge" ? `'${item.displayName}' 항목을 '${target}' 항목에 병합했습니다.` : `'${item.displayName}' 항목의 ${input === "rename" ? "새 이름을" : "잘못됨 표시를"} 저장했습니다.`);
  };

  const errorId = `${base}-error`;
  const countId = `${base}-count`;
  const describedBy = [error && errorId, input !== "merge" && countId].filter(Boolean).join(" ") || undefined;
  return (
    <form
      id={`form-${item.id}`} aria-label={`${item.displayName} ${LABEL[input]}`} noValidate onSubmit={(e) => { e.preventDefault(); submit(); }}
      onKeyDown={(e) => { if (e.key === "Escape") { onClose(); } }}
      className="mt-3 grid max-w-xl gap-3 border-l-4 border-border bg-surface p-4"
    >
      {input === "merge" ? (
        <div className="choices">
          <fieldset aria-describedby={error ? errorId : undefined}>
            <legend>&apos;{item.displayName}&apos; 항목을 어느 {SECTION[item.kind]} 후보에 합칠까요?</legend>
            <p className="note">같은 종류의 현재 후보만 보입니다. 숨김·잘못됨 항목은 빠집니다. 분석 이름은 기록으로 남습니다.</p>
            {targets.length === 0 ? <p>병합할 수 있는 같은 종류의 후보가 없습니다.</p> : targets.map((t, i) => (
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
          <label htmlFor={`${base}-text`}>{input === "rename" ? "새 이름" : "잘못된 이유(내 메모)"}</label>
          {input === "rename" ? (
            <input ref={field} id={`${base}-text`} value={text} aria-invalid={error ? true : undefined} aria-describedby={describedBy} onChange={(e) => { setText(e.target.value); setError(null); }} />
          ) : (
            <textarea
              ref={field} id={`${base}-text`} rows={4} value={text} aria-invalid={error ? true : undefined} aria-describedby={describedBy}
              onChange={(e) => { setText(e.target.value); setError(null); }}
              className="rounded border border-muted bg-elevated p-3 text-text"
            />
          )}
          <p id={countId} className="note m-0">{length(text)}/{limit}자{input === "rename" && ` · 분석 이름(${item.analysisName})은 그대로 남습니다.`}</p>
        </div>
      )}
      {error && <p id={errorId} role="alert" className="problem m-0">{inputError(input, error, length(text))}</p>}
      <div className="flex flex-wrap gap-2">
        {(input !== "merge" || targets.length > 0) && <button type="submit" className="button primary">저장</button>}
        <button type="button" className="button" onClick={onClose}>취소</button>
      </div>
    </form>
  );
}
