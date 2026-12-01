"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useTransition } from "react";
import {
  type CandidateKind, type ReviewItem, type ReviewScreen,
  EVIDENCE_LABEL, applyOverrides,
} from "@/entities/analysis-review";

const SCREEN_COPY = {
  loading: { title: "분석 결과를 불러오는 중", body: "로그인 상태와 분석 결과를 확인하고 있습니다." },
  "not-connected": { title: "데이터 미연결", body: "분석 결과 데이터 소스가 아직 연결되지 않았습니다. 분석 결과가 없다는 뜻은 아닙니다. 연결 전에는 기능·기술 후보를 표시하지 않습니다." },
  error: { title: "분석 결과를 불러오지 못했습니다", body: "로그인 상태 또는 분석 결과를 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요." },
} as const;

const SECTION: Record<CandidateKind, string> = { feature: "기능", technology: "기술" };
const STATUS: Record<ReviewItem["status"], string> = { candidate: "확인 전", accepted: "수용함", hidden: "숨김", wrong: "잘못됨 표시" };

export type ReviewCommand = "accept" | "rename" | "merge" | "hide" | "wrong" | "restore";

export function AnalysisReview({ screen, retry, onCommand }: {
  screen: ReviewScreen;
  retry?: () => void;
  onCommand?: (command: ReviewCommand, item: ReviewItem) => void;
}) {
  const router = useRouter();
  const [pending, startTransition] = useTransition();

  if (screen.kind !== "review") {
    const copy = SCREEN_COPY[screen.kind];
    return (
      <main className="text-[1rem]">
        <h1>분석 결과 확인</h1>
        <p>기능 · 기술 후보와 코드 근거</p>
        <section
          role={screen.kind === "error" ? "alert" : "status"}
          aria-labelledby="review-status"
          aria-busy={screen.kind === "loading" || pending}
          className="my-8 border-y border-border bg-surface px-4 py-6"
        >
          <h2 id="review-status">{copy.title}</h2>
          <p>{copy.body}</p>
          {screen.kind === "error" && (
            <button className="button" disabled={pending} onClick={() => {
              startTransition(() => {
                if (retry) {
                  retry();
                } else {
                  router.refresh();
                }
              });
            }}>
              {pending ? "다시 확인하는 중" : "다시 시도"}
            </button>
          )}
        </section>
        <Link className="button" href="/">홈으로</Link>
      </main>
    );
  }

  const { items, orphaned } = applyOverrides(screen.snapshot, screen.overrides);
  return (
    <main className="text-[1rem]">
      <h1>분석 결과 확인</h1>
      <p className="note">commit {screen.snapshot.targetSha.slice(0, 12)} 기준 · 내 수정은 코드 사실이 아닌 주석으로 저장되고 재분석 후에도 유지됩니다.</p>
      {orphaned.length > 0 && (
        <section role="status" aria-labelledby="orphaned" className="my-4 border-y border-border bg-surface px-4 py-4">
          <h2 id="orphaned">재분석에서 찾지 못한 항목 {orphaned.length}개</h2>
          <p>내 수정은 지우지 않고 보관했습니다. 같은 항목이 다시 발견되면 다시 적용합니다.</p>
        </section>
      )}
      {(["feature", "technology"] as const).map((kind) => {
        const list = items.filter((i) => i.kind === kind);
        return (
          <section key={kind} aria-labelledby={`review-${kind}`} className="my-6">
            <h2 id={`review-${kind}`}>{SECTION[kind]} 후보 {list.length}개</h2>
            {list.length === 0 ? <p className="note">확인된 {SECTION[kind]} 후보가 없습니다.</p> : (
              <ul>
                {list.map((item) => <ReviewRow key={item.id} item={item} onCommand={onCommand} />)}
              </ul>
            )}
          </section>
        );
      })}
    </main>
  );
}

function ReviewRow({ item, onCommand }: { item: ReviewItem; onCommand?: (command: ReviewCommand, item: ReviewItem) => void }) {
  const status = STATUS[item.status];
  return (
    <li className="my-3 border-b border-border pb-3">
      <h3>{item.displayName}<span className="note"> · {status}</span></h3>
      <p className="note">
        {EVIDENCE_LABEL[item.evidence]} · 코드 근거 {item.references}개
        {item.renamed && ` · 분석 이름: ${item.analysisName}`}
        {item.mergedFrom.length > 0 && ` · 병합됨: ${item.mergedFrom.join(", ")}`}
        {!item.usableForPath && " · 학습 경로에 사용하지 않음"}
      </p>
      {item.notes.map((note) => <p key={note}>내 메모: {note}</p>)}
      {item.recheck.map((reason) => <p key={reason} role="note">재확인 필요: {reason}</p>)}
      {onCommand && (
        <div className="flex flex-wrap gap-2">
          {(item.status === "candidate" || item.status === "accepted" ? ["accept", "rename", "merge", "hide", "wrong"] as const : ["rename", "restore"] as const).map((command) => (
            <button key={command} className="button" onClick={() => { onCommand(command, item); }}>
              {COMMAND_LABEL[command]}
            </button>
          ))}
        </div>
      )}
    </li>
  );
}

const COMMAND_LABEL: Record<ReviewCommand, string> = {
  accept: "수용", rename: "이름 수정", merge: "다른 항목과 병합", hide: "숨기기", wrong: "잘못됨 표시", restore: "되돌리기",
};

export function ReviewLoading() {
  return <AnalysisReview screen={{ kind: "loading" }} />;
}

/** Next.js error boundaries receive `reset`; it re-renders the route segment. */
export function ReviewError({ reset }: { error: Error; reset: () => void }) {
  return <AnalysisReview screen={{ kind: "error" }} retry={reset} />;
}
