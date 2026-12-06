"use client";

import Link from "next/link";
import { useParams, useRouter } from "next/navigation";
import { useTransition } from "react";
import { CHANGES_COPY, type ChangesState as State } from "../model/changes";

const ALERTS: readonly State[] = ["error", "revoked", "content-failed", "branch-deleted"];

export function ChangesState({ state, retry }: { state: State; retry?: () => void }) {
  const router = useRouter();
  const params = useParams<{ projectId?: string }>();
  const [pending, startTransition] = useTransition();
  const copy = CHANGES_COPY[state];
  const overview = params.projectId ? `/projects/${encodeURIComponent(params.projectId)}` : "/";
  return (
    <main>
      <h1>변경 기록</h1>
      <p>새 기술 · 새 기능 · 변경된 기능 · 영향받은 레슨 · 재분석 필요 항목</p>
      <section
        role={ALERTS.includes(state) ? "alert" : "status"}
        aria-labelledby="changes-status"
        aria-busy={state === "loading" || pending}
        className="my-8 border-y border-border bg-surface px-4 py-6"
      >
        <h2 id="changes-status">{copy.title}</h2>
        <p>{copy.body}</p>
        {state === "error" && (
          <button className="button" disabled={pending} onClick={() => {
            startTransition(() => {
              if (retry) {retry();} else {router.refresh();}
            });
          }}>
            {pending ? "다시 확인하는 중" : "다시 시도"}
          </button>
        )}
      </section>
      <p className="note">변경 근거의 경로·커밋과 영향받은 레슨은 접근 권한과 실제 분석 결과를 확인한 뒤 표시합니다. 학습 중인 레슨은 갑자기 바꾸지 않습니다.</p>
      <Link className="button max-w-full break-keep text-center" href={overview}>프로젝트 지식 지도로 돌아가기</Link>
    </main>
  );
}

export function ChangesLoading() {
  return <ChangesState state="loading" />;
}

export function ChangesError({ retry }: { retry: () => void }) {
  return <ChangesState state="error" retry={retry} />;
}
