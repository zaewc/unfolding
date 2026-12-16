"use client";

import { useEffect, useId, useRef, useState } from "react";
import { EVIDENCE_LABEL, type Override, type ReviewItem, applyOverrides, validateOverride } from "@/entities/analysis-review";
import {
  ATTENTION_ORDER, type InputError, initialOverrides, inputError, length, LIMIT, mergeTargets, SAMPLE_REFS, snapshot, STATES, textError, trimLikeServer,
} from "../model/inputs";

type Input = "rename" | "merge" | "wrong";
type Open = { id: string; input: Input } | null;

const SECTION = { feature: "기능", technology: "기술" } as const;
const STATUS: Record<ReviewItem["status"], string> = { candidate: "확인 전", accepted: "맞다고 확인함", hidden: "보지 않기로 함", wrong: "아니라고 표시함" };
const WHY: Record<ReviewItem["evidence"], string | null> = {
  direct: null,
  partial: "코드 근거가 일부뿐이에요. 근거를 열어 직접 확인해 주세요.",
  insufficient: "코드 근거가 거의 없어요. 정말 쓰는 것인지 확인이 필요해요.",
};
const LABEL: Record<Input, string> = { rename: "이름 바꾸기", merge: "다른 항목과 합치기", wrong: "아니에요" };
const triggerId = (id: string, input: Input) => `open-${input}-${id}`;
const link = "cursor-pointer border-0 bg-transparent p-0 font-[inherit] text-primary underline underline-offset-2";
const DONE_AT_START = new Set(initialOverrides.map((o) => o.targetId));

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
  const reviewed = items.filter((i) => i.status !== "candidate").length;
  const accepted = items.filter((i) => i.status === "accepted").length;
  const toCheck = items.filter((i) => i.status === "candidate" && i.evidence !== "direct").length;

  // After an action the pressed button may be gone; move focus to the row it changed, never to the page top.
  const focusRow = (id: string) => { requestAnimationFrame(() => { document.getElementById(`title-${id}`)?.focus(); }); };
  const apply = (next: Override, message: string, focusId: string) => {
    setOverrides([...overrides, next]);
    setSaved(message);
    setOpen(null);
    focusRow(focusId);
  };
  const quick = (item: ReviewItem, kind: "accept" | "hide" | "restore", message: string) => {
    const next: Override = { targetId: item.id, seenName: item.analysisName, kind };
    if (validateOverride(snapshot, overrides, next) === null) { apply(next, message, item.id); }
  };
  const close = (o: NonNullable<Open>) => {
    setOpen(null);
    requestAnimationFrame(() => { (document.getElementById(triggerId(o.id, o.input)) ?? document.getElementById(`title-${o.id}`))?.focus(); });
  };

  return (
    <>
      <section aria-labelledby="review-progress" className="mb-2 mt-6 border-y border-border bg-surface px-4 py-4">
        <h2 id="review-progress" className="m-0">{items.length}개 중 {reviewed}개 확인했어요</h2>
        <progress className="my-2 block h-2 w-full max-w-md" max={items.length} value={reviewed} aria-labelledby="review-progress" />
        <p className="note m-0">
          {toCheck > 0 ? `근거가 약해 먼저 확인이 필요한 항목이 ${toCheck}개 있어요. 목록 위쪽에 모았습니다. ` : ""}
          맞다고 확인한 {accepted}개가 학습 경로에 쓰입니다.
        </p>
      </section>
      <p id="review-saved" role="status" className="note m-0 min-h-6 py-1 font-semibold">{saved ?? ""}</p>
      {(["feature", "technology"] as const).map((kind) => {
        const list = items.filter((i) => i.kind === kind).sort((a, b) => Number(DONE_AT_START.has(a.id)) - Number(DONE_AT_START.has(b.id)) || ATTENTION_ORDER[a.evidence] - ATTENTION_ORDER[b.evidence]);
        return (
          <section key={kind} aria-labelledby={`review-${kind}`} className="mb-8 mt-4">
            <h2 id={`review-${kind}`}>{SECTION[kind]} 후보 {list.length}개</h2>
            <ul className="m-0 grid list-none gap-4 p-0">
              {list.map((item) => {
                const here = open?.id === item.id ? open : null;
                const settled = item.status === "hidden" || item.status === "wrong";
                const refs = SAMPLE_REFS[item.id] ?? [];
                const why = item.status === "candidate" ? WHY[item.evidence] : null;
                return (
                  <li key={item.id} className={`border border-border p-4 ${why ? "border-s-4 border-s-primary" : ""}`}>
                    <h3 id={`title-${item.id}`} tabIndex={-1} className="m-0">
                      {item.displayName}
                      <span className="note"> · {STATUS[item.status]}</span>
                    </h3>
                    <p className="note m-0">
                      {EVIDENCE_LABEL[item.evidence]}
                      {item.renamed && ` · 분석이 붙인 이름: ${item.analysisName}`}
                      {item.mergedFrom.length > 0 && ` · 합친 항목: ${item.mergedFrom.join(", ")}`}
                    </p>
                    {why && <p className="my-2 font-semibold">{why}</p>}
                    {item.notes.map((note) => <p key={note} className="note my-1">내 메모: {note}</p>)}
                    <details className="my-2">
                      <summary className="cursor-pointer">코드 근거 {item.references}개 보기</summary>
                      {refs.length === 0 ? <p className="note">연결된 코드 근거가 없습니다. 이름만 보고 후보로 올라온 항목입니다.</p> : (
                        <ul className="note my-2">
                          {refs.map((r) => <li key={r.path}><code>{r.path}</code> · {r.lines}줄</li>)}
                          {item.references > refs.length && <li>외 {item.references - refs.length}개</li>}
                        </ul>
                      )}
                    </details>
                    <div className="mt-3 flex flex-wrap items-center gap-2">
                      {item.status === "candidate" && (
                        <>
                          <button type="button" className="button primary" onClick={() => { quick(item, "accept", `'${item.displayName}' 항목을 맞다고 확인했어요.`); }}>맞아요</button>
                          <OpenButton item={item} input="wrong" here={here} onToggle={(o) => { setSaved(null); setOpen(o); }} />
                        </>
                      )}
                      {item.status === "accepted" && <p className="m-0 font-semibold">✓ 학습 경로에 쓰입니다</p>}
                      {(item.status === "accepted" || settled) && (
                        <button type="button" className="button" onClick={() => { quick(item, "restore", `'${item.displayName}' 항목을 확인 전으로 되돌렸어요.`); }}>확인 전으로 되돌리기</button>
                      )}
                    </div>
                    <p className="note mb-0 mt-3 flex flex-wrap gap-x-4 gap-y-1">
                      <span>다르게 고치려면:</span>
                      <OpenButton item={item} input="rename" here={here} link onToggle={(o) => { setSaved(null); setOpen(o); }} />
                      {!settled && <OpenButton item={item} input="merge" here={here} link onToggle={(o) => { setSaved(null); setOpen(o); }} />}
                      {item.status !== "hidden" && !settled && (
                        <button type="button" className={link} onClick={() => { quick(item, "hide", `'${item.displayName}' 항목을 목록에서 보지 않기로 했어요.`); }}>보지 않기</button>
                      )}
                    </p>
                    {here && (
                      <InputForm
                        key={here.input} item={item} input={here.input} items={items} overrides={overrides}
                        preset={preset?.open?.id === item.id && preset.open.input === here.input ? preset.error : null}
                        focusOnOpen={preset?.open?.id !== item.id}
                        onClose={() => { close(here); }}
                        onSave={(next, message, focusId) => { apply(next, message, focusId); }}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
      <section aria-labelledby="review-next" className="my-8 border-y border-border bg-surface px-4 py-4">
        <h2 id="review-next" className="m-0">다음 단계</h2>
        <p className="note m-0">
          {accepted > 0 ? `맞다고 확인한 ${accepted}개로 학습 경로를 만들 수 있어요.` : "맞다고 확인한 항목이 아직 없어요. 하나 이상 확인하면 학습 경로를 만들 수 있어요."}
          {" "}(프로토타입에서는 연결하지 않았습니다.)
        </p>
      </section>
    </>
  );
}

function OpenButton({ item, input, here, link: asLink, onToggle }: {
  item: ReviewItem; input: Input; here: Open; link?: boolean; onToggle: (next: Open) => void;
}) {
  const active = here?.input === input;
  return (
    <button
      type="button" id={triggerId(item.id, input)} className={asLink ? link : "button"}
      aria-expanded={active} aria-controls={active ? `form-${item.id}` : undefined}
      onClick={() => { onToggle(active ? null : { id: item.id, input }); }}
    >
      {LABEL[input]}
    </button>
  );
}

const HELP: Record<Input, string> = {
  rename: "화면과 학습 경로에서 쓸 이름을 바꿉니다. 분석이 붙인 이름은 기록으로 남고, 코드 근거는 그대로예요.",
  merge: "같은 것을 둘로 나눠 찾았다면 하나로 합쳐요. 합친 항목의 코드 근거는 대상 항목에 모입니다.",
  wrong: "이 항목은 코드와 맞지 않아요. 이유를 적어 두면 나중에 다시 볼 때 도움이 됩니다. 학습 경로에는 쓰이지 않아요.",
};

function InputForm({ item, input, items, overrides, preset, focusOnOpen, onClose, onSave }: {
  item: ReviewItem; input: Input; items: readonly ReviewItem[]; overrides: readonly Override[];
  preset: InputError | null; focusOnOpen: boolean;
  onClose: () => void; onSave: (next: Override, message: string, focusId: string) => void;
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
    onSave(
      next,
      input === "merge" ? `'${item.displayName}' 항목을 '${target}' 항목에 합쳤어요.` : `'${item.displayName}' 항목의 ${input === "rename" ? "새 이름을" : "'아니에요' 표시를"} 저장했어요.`,
      input === "merge" ? into : item.id,
    );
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
      <p className="note m-0">{HELP[input]}</p>
      {input === "merge" ? (
        <div className="choices">
          <fieldset aria-describedby={error ? errorId : undefined}>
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
            <input ref={field} id={`${base}-text`} value={text} aria-invalid={error ? true : undefined} aria-describedby={describedBy} onChange={(e) => { setText(e.target.value); setError(null); }} />
          ) : (
            <textarea
              ref={field} id={`${base}-text`} rows={3} value={text} aria-invalid={error ? true : undefined} aria-describedby={describedBy}
              placeholder="예: 코드에서 쓰지 않는 기능이에요."
              onChange={(e) => { setText(e.target.value); setError(null); }}
              className="rounded border border-muted bg-elevated p-3 text-text"
            />
          )}
          <p id={countId} className="note m-0">{length(text)}/{limit}자</p>
        </div>
      )}
      {error && <p id={errorId} role="alert" className="problem m-0">{inputError(input, error, length(text))}</p>}
      <div className="flex flex-wrap gap-2">
        {(input !== "merge" || targets.length > 0) && <button type="submit" className="button primary">{input === "wrong" ? "아니라고 저장" : input === "merge" ? "합치기" : "저장"}</button>}
        <button type="button" className="button" onClick={onClose}>취소</button>
      </div>
    </form>
  );
}
