"use client";

import Link from "next/link";
import { useParams, useRouter } from "next/navigation";
import { useTransition } from "react";
import { FEATURE_COPY, type FeatureDetailState as State } from "../model/feature";

export function FeatureDetailState({ state, back, retry }: { state: State; back?: string; retry?: () => void }) {
  const router = useRouter();
  const params = useParams<{ projectId?: string }>();
  const [pending, startTransition] = useTransition();
  const copy = FEATURE_COPY[state];
  const destination = back ?? (params.projectId ? `/projects/${encodeURIComponent(params.projectId)}` : "/");
  return (
    <main className="text-[1rem]">
      <h1>기능 상세 · 코드 흐름</h1>
      <p>Code Anatomy · 정적 흐름과 코드 근거</p>
      <section
        role={state === "error" || state === "revoked" ? "alert" : "status"}
        aria-labelledby="feature-status"
        aria-busy={state === "loading" || pending}
        className="my-8 border-y border-border bg-surface px-4 py-6"
      >
        <h2 id="feature-status">{copy.title}</h2>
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
      <p className="note">프로젝트·branch·snapshot·기능과 단계 선택은 접근 권한과 실제 데이터를 확인한 뒤 표시합니다. 정적 흐름은 실제 실행 기록을 뜻하지 않습니다.</p>
      <Link className="button max-w-full break-keep text-center" href={destination}>이전 학습 문맥으로 돌아가기</Link>
    </main>
  );
}

export function FeatureDetailLoading() {
  return <FeatureDetailState state="loading" />;
}

export function FeatureDetailError({ retry }: { retry: () => void }) {
  return <FeatureDetailState state="error" retry={retry} />;
}
