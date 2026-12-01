"use client";

import Link from "next/link";
import { useParams, useRouter } from "next/navigation";
import { useTransition } from "react";
import { LESSON_COPY, type LessonState as State } from "../model/lesson";

export function LessonState({ state, back, retry }: { state: State; back?: string; retry?: () => void }) {
  const router = useRouter();
  const params = useParams<{ projectId?: string }>();
  const [pending, startTransition] = useTransition();
  const copy = LESSON_COPY[state];
  const overview = back ?? (params.projectId ? `/projects/${encodeURIComponent(params.projectId)}` : "/");
  return (
    <main className="text-[1rem]">
      <h1>레슨</h1>
      <p>모듈 학습 · 코드 근거</p>
      <section
        role={state === "error" || state === "revoked" ? "alert" : "status"}
        aria-labelledby="lesson-status"
        aria-busy={state === "loading" || pending}
        className="my-8 border-y border-border bg-surface px-4 py-6"
      >
        <h2 id="lesson-status">{copy.title}</h2>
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
      <p className="note">모듈·레슨 버전·코드 근거와 학습 단계는 접근 권한과 실제 데이터를 확인한 뒤 표시합니다. 방문만으로 학습 성취가 기록되지는 않습니다.</p>
      <Link className="button max-w-full break-keep text-center" href={overview}>프로젝트 지식 지도로 돌아가기</Link>
    </main>
  );
}

export function LessonLoading() {
  return <LessonState state="loading" />;
}

export function LessonError({ retry }: { retry: () => void }) {
  return <LessonState state="error" retry={retry} />;
}
