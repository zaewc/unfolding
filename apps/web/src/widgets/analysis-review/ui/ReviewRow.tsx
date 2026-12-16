"use client";

import { EVIDENCE_LABEL, type ReviewItem } from "@/entities/analysis-review";
import { type InputKind, LABEL, LINK, STATUS, titleId, triggerId, WHY } from "../model/copy";

export type QuickCommand = "accept" | "hide" | "restore";

export function ReviewRow({ item, pending, openInput, onQuick, onToggle, children }: {
  item: ReviewItem; pending: boolean; openInput: InputKind | null;
  onQuick: (item: ReviewItem, command: QuickCommand) => void;
  onToggle: (item: ReviewItem, input: InputKind | null) => void;
  children?: React.ReactNode;
}) {
  const settled = item.status === "hidden" || item.status === "wrong";
  const why = item.status === "candidate" ? WHY[item.evidence] : null;
  const toggle = (input: InputKind) => { onToggle(item, openInput === input ? null : input); };
  const opener = (input: InputKind, asLink: boolean) => (
    <button
      type="button" id={triggerId(item.id, input)} className={asLink ? LINK : "button"} disabled={pending}
      aria-expanded={openInput === input} aria-controls={openInput === input ? `form-${item.id}` : undefined}
      onClick={() => { toggle(input); }}
    >
      {LABEL[input]}
    </button>
  );
  return (
    <li className={`border border-border p-4 ${why ? "border-s-4 border-s-primary" : ""}`}>
      <h3 id={titleId(item.id)} tabIndex={-1} className="m-0">
        {item.displayName}
        <span className="note"> · {STATUS[item.status]}</span>
      </h3>
      <p className="note m-0">
        {EVIDENCE_LABEL[item.evidence]} · 코드 근거 {item.references}개
        {item.renamed && ` · 분석이 붙인 이름: ${item.analysisName}`}
        {item.mergedFrom.length > 0 && ` · 합친 항목: ${item.mergedFrom.join(", ")}`}
        {item.references === 0 && " · 이름만 보고 후보로 올라온 항목이에요"}
        {!item.usableForPath && item.status === "accepted" && " · 학습 경로에 쓰지 않음"}
      </p>
      {why && <p className="my-2 font-semibold">{why}</p>}
      {item.notes.map((note) => <p key={note} className="note my-1">내 메모: {note}</p>)}
      {item.recheck.map((reason) => <p key={reason} role="note" className="my-1 font-semibold">다시 확인해 주세요: {reason}</p>)}
      <div className="mt-3 flex flex-wrap items-center gap-2">
        {item.status === "candidate" && (
          <>
            <button type="button" className="button primary" disabled={pending} onClick={() => { onQuick(item, "accept"); }}>맞아요</button>
            {opener("wrong", false)}
          </>
        )}
        {item.status === "accepted" && item.usableForPath && <p className="m-0 font-semibold">✓ 학습 경로에 쓰입니다</p>}
        {(item.status === "accepted" || settled) && (
          <button type="button" className="button" disabled={pending} onClick={() => { onQuick(item, "restore"); }}>확인 전으로 되돌리기</button>
        )}
      </div>
      <p className="note mb-0 mt-3 flex flex-wrap gap-x-4 gap-y-1">
        <span>다르게 고치려면:</span>
        {opener("rename", true)}
        {!settled && opener("merge", true)}
        {item.status !== "hidden" && !settled && (
          <button type="button" className={LINK} disabled={pending} onClick={() => { onQuick(item, "hide"); }}>보지 않기</button>
        )}
      </p>
      {children}
    </li>
  );
}
