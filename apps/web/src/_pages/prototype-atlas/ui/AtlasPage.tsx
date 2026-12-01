import { notFound } from "next/navigation";
import { Suspense } from "react";
import { project, ProjectContext, requireProject } from "@/entities/knowledge-graph";
import { ContextBar, pickState } from "@/shared/prototype";
import { Atlas, ClearView } from "@/widgets/knowledge-atlas";

// Review states reachable via ?state=. partial/stale keep the map; the rest replace it.
const STATES: Record<string, { title: string; body: string; keepsMap?: boolean }> = {
  loading: { title: "지도를 불러오는 중", body: "게시된 분석 결과를 읽고 있습니다. 진행률은 추정하지 않습니다." },
  empty: { title: "아직 분석 결과가 없습니다", body: "이 branch는 분석된 적이 없습니다. 분석을 시작하면 기능·기술 관계가 여기에 나타납니다." },
  error: { title: "지도를 불러오지 못했습니다", body: "일시적인 오류입니다. 다시 시도해 주세요. 저장된 선택과 배율은 유지됩니다." },
  partial: { title: "일부만 분석됨", body: "결제·로그인 외 디렉터리(admin/)는 분석 범위에서 빠졌습니다. 보이는 관계만 탐색할 수 있습니다.", keepsMap: true },
  stale: { title: "최신 커밋보다 오래된 지도", body: "main의 최신 커밋은 이 target SHA 이후 3개 커밋이 더 있습니다. 관계가 바뀌었을 수 있습니다.", keepsMap: true },
  limit: { title: "한도 대기", body: "이번 기간의 분석 한도에 도달해 다음 분석이 대기 중입니다. 기존 지도는 갱신되지 않습니다." },
  revoked: { title: "권한 회수됨", body: "저장소 접근 권한이 회수되어 지도를 표시할 수 없습니다. 이 기기의 지도 상태를 지웠습니다. 다시 연결하면 볼 수 있습니다." },
  "expand-error": { title: "확장 부분 실패 (검토용)", body: "‘이웃 더 보기’의 첫 응답이 절반만 도착합니다. 보이는 대상은 유지되고, 나머지는 다시 시도로 불러옵니다.", keepsMap: true },
  deleting: { title: "삭제 진행 중", body: "이 프로젝트의 분석 결과를 삭제하고 있습니다. 완료되기 전까지 탐색할 수 없습니다." },
};

export async function AtlasPage({
  params,
  searchParams,
}: {
  params: Promise<{ projectId: string }>;
  searchParams: Promise<{ snapshot?: string | string[]; state?: string | string[] }>;
}) {
  const { projectId } = await params;
  requireProject(projectId);
  const { snapshot, state: raw } = await searchParams;
  if (snapshot !== undefined && snapshot !== project.snapshotId) {
    notFound();
  }
  const state = pickState(raw, Object.keys(STATES));
  const status = state ? STATES[state] : undefined;
  const notice = status && (
    <section role="status" aria-labelledby="atlas-state" className="border-b border-border bg-surface px-4 py-3">
      <h2 id="atlas-state" className="m-0 text-base">{status.title}</h2>
      <div className="text-sm">{status.body}</div>
    </section>
  );
  return (
    <main style={{ maxInlineSize: "none", padding: 0 }}>
      <h1 className="sr-only">{project.name} Knowledge Atlas</h1>
      {state === "revoked" && <ClearView />}
      {status && !status.keepsMap ? (
        <>
          <ContextBar>
            <ProjectContext />
          </ContextBar>
          {notice}
        </>
      ) : (
        <Suspense>
          <Atlas notice={notice} />
        </Suspense>
      )}
    </main>
  );
}
