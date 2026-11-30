import Link from "next/link";
import { notFound } from "next/navigation";
import { atlasHref, nodeById, project, requireProject } from "@/entities/knowledge-graph";
import { FLOW_FEATURE, LESSON_STATES, StatePanel } from "@/entities/lesson";
import { BLOCKING, ContextBar, one, pickState, safeReturn, Sha, StateSwitcher, systemSwitch } from "@/shared/prototype";
import { CodeAnatomy, flowView } from "@/widgets/code-anatomy";

export async function FeaturePage(props: {
  params: Promise<{ projectId: string; featureId: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const { projectId, featureId } = await props.params;
  requireProject(projectId);
  const feature = nodeById.get(featureId);
  const query = await props.searchParams;
  const snapshot = one(query.snapshot) ?? project.snapshotId;
  // The flow fixture exists for the current snapshot only, like the Atlas.
  if (featureId !== FLOW_FEATURE || !feature || snapshot !== project.snapshotId) {notFound();}
  const state = pickState(query.state, LESSON_STATES);
  // D4: return to the screen that opened this flow (Atlas or a lesson); the Atlas link falls back to the feature focus.
  const from = one(query.from);
  const atlasDefault = atlasHref(`&focus=${featureId}&sel=${featureId}`);
  const back = safeReturn(from, atlasDefault);
  const fromLesson = back.includes("/lesson/");
  const atlas = fromLesson ? atlasDefault : back;
  const view = flowView(`/prototype/projects/${projectId}/features/${featureId}?snapshot=${snapshot}${from ? `&from=${encodeURIComponent(from)}` : ""}`, query, state);
  const blocked = state !== null && BLOCKING.includes(state);

  return (
    <>
      <ContextBar>
        <nav aria-label="현재 위치">
          <Link className="text-primary underline" href={atlas}>
            {project.name}
          </Link>{" "}
          › <span aria-current="page">{feature.name}</span>
        </nav>
        <span>branch {project.branch}</span>
        <Sha sha={project.targetSha} />
        <span>분석 범위: 정적 분석, app/·lib/ (테스트 제외)</span>
      </ContextBar>
      <main className="text-[1rem]" style={{ maxInlineSize: "80rem" }}>
        {fromLesson ? (
          <div className="mb-4">
            <Link className="button" href={back}>
              ← 레슨으로 돌아가기
            </Link>
          </div>
        ) : null}
        <h1>{feature.name} — 코드 흐름</h1>
        <p>정적 코드 근거로 복원한 흐름입니다. 실제 실행을 관측한 결과가 아닙니다. 선 모양은 근거 수준(실선 = 확인, 파선 = 추론, 점선 = 미확인)이고, 화살표 글자는 관계 종류(호출 · 반환 · 데이터 전달)입니다. 추적 경로는 굵은 테두리와 “추적 n/전체” 글자로 표시합니다.</p>
        {state && state !== "error" && state !== "no-code" ? <StatePanel state={state} what="코드 흐름" /> : null}
        {blocked ? null : <CodeAnatomy view={view} state={state} snapshot={snapshot} atlas={atlas} />}
        <StateSwitcher base={view.here} states={[...systemSwitch, { slug: "no-code", label: "근거 없음" }]} current={state} />
      </main>
    </>
  );
}
