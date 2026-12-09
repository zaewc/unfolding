"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useTransition } from "react";
import { OVERVIEW_COPY, type OverviewState as State } from "../model/overview";

export function OverviewState({ state, retry }: { state: State; retry?: () => void }) {
  const router = useRouter();
  const [pending, startTransition] = useTransition();
  const copy = OVERVIEW_COPY[state];
  return (
      <main>
        <h1>프로젝트 지식 지도</h1>
        <p>기능 · 기술 · 모듈 · 코드 근거</p>
        <section
          role={state === "error" || state === "revoked" ? "alert" : "status"}
          aria-labelledby="overview-status"
          aria-busy={state === "loading" || pending}
          className="my-8 border-y border-border bg-surface px-4 py-6"
        >
          <h2 id="overview-status">{copy.title}</h2>
          <p>{copy.body}</p>
          {state === "empty" && <p>다음 단계: 홈에서 저장소 연결과 분석 기능의 준비 상태를 확인해 주세요.</p>}
          {state === "revoked" && <Link className="button primary" href="/connect/github">GitHub 연결 다시 확인</Link>}
          {state === "error" && (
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
        <p className="note">프로젝트·branch·snapshot과 선택 문맥은 접근 권한과 분석 결과를 확인한 뒤 표시합니다.</p>
        <Link className="button" href="/">홈으로</Link>
      </main>
  );
}

export function OverviewLoading() {
  return <OverviewState state="loading" />;
}

export function OverviewError({ retry }: { retry: () => void }) {
  return <OverviewState state="error" retry={retry} />;
}
