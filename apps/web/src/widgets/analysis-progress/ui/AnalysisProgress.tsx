"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useTransition } from "react";
import { type AnalysisScreen, type RunAction, type StageStatus, describeRun } from "@/entities/analysis-run";

const SCREEN_COPY = {
  loading: { title: "분석 상태를 불러오는 중", body: "로그인 상태와 분석 작업을 확인하고 있습니다." },
  "not-connected": { title: "데이터 미연결", body: "분석 작업 데이터 소스가 아직 연결되지 않았습니다. 분석이 없다는 뜻은 아닙니다. 연결 전에는 단계와 대기 상태를 표시하지 않습니다." },
  error: { title: "분석 상태를 불러오지 못했습니다", body: "로그인 상태 또는 분석 작업을 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요." },
} as const;

const STAGE_MARK: Record<StageStatus, string> = {
  done: "완료", current: "진행 중", failed: "실패", stopped: "중단", pending: "대기",
};

export function AnalysisProgress({ screen, retry, onAction }: {
  screen: AnalysisScreen;
  retry?: () => void;
  onAction?: (action: "cancel" | "retry" | "narrow-scope") => void;
}) {
  const router = useRouter();
  const [pending, startTransition] = useTransition();
  const view = screen.kind === "run" ? describeRun(screen.run) : null;
  const copy = view ?? SCREEN_COPY[screen.kind === "run" ? "error" : screen.kind];
  const alert = view ? view.tone === "alert" : screen.kind === "error";
  const busy = view ? view.busy : screen.kind === "loading";

  return (
    <main className="text-[1rem]">
      <h1>분석 진행 상태</h1>
      <p>단계 · 대기 이유 · 실패 사유</p>
      <section
        role={alert ? "alert" : "status"}
        aria-labelledby="analysis-status"
        aria-busy={busy || pending}
        className="my-8 border-y border-border bg-surface px-4 py-6"
      >
        <h2 id="analysis-status">{copy.title}</h2>
        <p>{copy.body}</p>
        {view && (
          <ul className="note">
            {view.facts.map((fact) => <li key={fact}>{fact}</li>)}
          </ul>
        )}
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
      {view && (
        <>
          <ol aria-label="분석 단계" className="my-4">
            {view.stages.map((stage) => (
              <li key={stage.id} aria-current={stage.status === "current" ? "step" : undefined}>
                {stage.label} <span className="note">· {STAGE_MARK[stage.status]}</span>
              </li>
            ))}
          </ol>
          <div className="flex flex-wrap gap-2">
            {view.actions.map((action) => (
              <ActionControl key={action} action={action} projectId={screen.kind === "run" ? screen.projectId : ""} onAction={onAction} />
            ))}
          </div>
        </>
      )}
      {!view && <p className="note">target commit과 분석 범위는 접근 권한과 작업을 확인한 뒤 표시합니다.</p>}
      <Link className="button" href="/">홈으로</Link>
    </main>
  );
}

const ACTION_LABEL: Record<RunAction, string> = {
  cancel: "분석 취소",
  retry: "다시 시작",
  "narrow-scope": "범위 줄여 새로 시작",
  "open-review": "분석 결과 확인",
  "open-overview": "지식 지도 열기",
};

function ActionControl({ action, projectId, onAction }: {
  action: RunAction;
  projectId: string;
  onAction?: (action: "cancel" | "retry" | "narrow-scope") => void;
}) {
  const id = encodeURIComponent(projectId);
  if (action === "open-review") {
    return <Link className="button primary" href={`/projects/${id}/analysis/review`}>{ACTION_LABEL[action]}</Link>;
  }
  if (action === "open-overview") {
    return <Link className="button primary" href={`/projects/${id}`}>{ACTION_LABEL[action]}</Link>;
  }
  // Commands need a connected job API; without a handler the control is not offered at all.
  if (!onAction) {
    return null;
  }
  return <button className="button" onClick={() => { onAction(action); }}>{ACTION_LABEL[action]}</button>;
}

export function AnalysisLoading() {
  return <AnalysisProgress screen={{ kind: "loading" }} />;
}

export function AnalysisError({ retry }: { retry: () => void }) {
  return <AnalysisProgress screen={{ kind: "error" }} retry={retry} />;
}
