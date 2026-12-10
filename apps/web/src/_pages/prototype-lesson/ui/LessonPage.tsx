import Link from "next/link";
import { notFound } from "next/navigation";
import { atlasHref, evidenceText, getNode, project, ProjectContext, requireProject, snapshotSha } from "@/entities/knowledge-graph";
import { FLOW_FEATURE, LESSON_STATES, LESSONS, type ProtoLesson, type ProtoState, StatePanel } from "@/entities/lesson";
import { BLOCKING, ContextBar, one, pickState, safeReturn, Sha, StateSwitcher, systemSwitch } from "@/shared/prototype";
import { Stepper } from "@/widgets/lesson-stepper";

function CodePanel({ lesson, state, retry, flow }: { lesson: ProtoLesson; state: ProtoState; retry: string; flow: string }) {
  if (state === "no-code") {return <StatePanel state="no-code" />;}
  if (state === "error")
    {return (
      <>
        <StatePanel state="error" />
        <Link className="button" href={retry}>
          근거 다시 요청
        </Link>
      </>
    );}
  const { code } = lesson;
  return (
    <details open className="my-6 rounded border border-border bg-surface">
      <summary className="min-h-11 cursor-pointer px-4 py-2 font-semibold">코드 근거</summary>
      <figure className="m-0">
        <figcaption className="flex flex-wrap gap-x-3 gap-y-1 border-b border-border px-4 py-2 text-sm [overflow-wrap:anywhere]">
          <code className="min-w-0 font-semibold">{code.path}</code>
          <span className="min-w-0">
            {code.symbol} · {code.lines}줄
          </span>
          <Sha sha={lesson.targetSha} />
        </figcaption>
        <pre tabIndex={0} aria-label={`${code.path} ${code.lines}줄 발췌`} className="m-0 overflow-x-auto p-4 text-[0.9375rem] leading-relaxed">
          <code>{code.excerpt}</code>
        </pre>
        <div className="flex flex-wrap items-center gap-x-4 border-t border-border px-4 py-2 text-sm">
          <span>근거: {evidenceText.confirmed}</span>
          <Link className="inline-flex min-h-11 items-center text-primary underline" href={flow}>
            결제 흐름에서 이 코드 보기
          </Link>
        </div>
      </figure>
    </details>
  );
}

function Placeholder({ owner, question }: { owner: string; question: string }) {
  return (
    <div className="rounded border border-border bg-surface p-4">
      <p className="font-semibold text-text">{question}</p>
      <p className="m-0 text-sm">문항 자리 표시입니다. 답안 입력과 채점은 {owner}에서 다룹니다.</p>
    </div>
  );
}

export async function LessonPage(props: {
  params: Promise<{ projectId: string; lessonId: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const { projectId, lessonId } = await props.params;
  requireProject(projectId);
  const lesson = LESSONS.find((item) => item.id === lessonId);
  if (!lesson) {notFound();}
  const query = await props.searchParams;
  const snapshot = one(query.snapshot) ?? project.snapshotId;
  const state = pickState(query.state, LESSON_STATES);
  const back = safeReturn(one(query.from), atlasHref());
  const self = `/prototype/projects/${projectId}/lesson/${lessonId}?snapshot=${snapshot}&from=${encodeURIComponent(back)}`;
  const concept = getNode(lesson.moduleId);
  // Opened from Code Anatomy: going to the flow returns to that exact flow (trace kept). Otherwise open the
  // flow with from=this lesson so its back link returns here.
  const flow = back.includes(`/features/${FLOW_FEATURE}`)
    ? back
    : `/prototype/projects/${project.id}/features/${FLOW_FEATURE}?snapshot=${project.snapshotId}&sel=${lesson.evidenceStep}&from=${encodeURIComponent(self)}`;
  const blocked = state !== null && BLOCKING.includes(state);

  const stages = [
    {
      id: "discover",
      label: "발견",
      body: (
        <>
          <p>{lesson.goal}</p>
          <p>이 레슨은 {concept.name} 모듈을 다룹니다. {concept.summary}</p>
        </>
      ),
    },
    {
      id: "understand",
      label: "이해",
      body: (
        <>
          <p>{lesson.explain[0]}</p>
          <CodePanel lesson={lesson} state={state} retry={self} flow={flow} />
          {lesson.explain.slice(1).map((text) => (
            <p key={text}>{text}</p>
          ))}
          <h3 className="mt-6 text-base font-semibold">왜 이 코드인가</h3>
          <p>{lesson.why}</p>
        </>
      ),
    },
    { id: "practice", label: "연습", body: <Placeholder owner="#55" question={lesson.practice} /> },
    { id: "apply", label: "적용", body: <Placeholder owner="#56" question={lesson.apply} /> },
    {
      id: "review",
      label: "복습",
      body: (
        <ul className="pl-5">
          {lesson.review.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      ),
    },
  ];

  return (
    <>
      <ContextBar>
        <ProjectContext sha={snapshotSha[snapshot] ?? project.targetSha} />
        <span>레슨 {lesson.minutes}분</span>
      </ContextBar>
      <main>
        <p className="action">
          <Link className="button" href={back}>
            ← 돌아가기
          </Link>
        </p>
        <h1>{lesson.title}</h1>
        {lesson.snapshotId !== snapshot ? (
          <p role="status" className="rounded border border-muted p-3 text-text">
            이 레슨은 이전 분석({lesson.snapshotId}, target SHA <code>{lesson.targetSha.slice(0, 7)}</code>) 기준입니다. 지금 보던
            화면은 {snapshot} 기준이라 코드가 다를 수 있습니다. 새 분석 기준 레슨은 아직 없습니다.
          </p>
        ) : null}
        {state && state !== "error" && state !== "no-code" ? <StatePanel state={state} /> : null}
        {blocked ? null : <Stepper stages={stages} />}
        <StateSwitcher base={self} states={[...systemSwitch, { slug: "no-code", label: "근거 없음" }]} current={state} />
      </main>
    </>
  );
}
