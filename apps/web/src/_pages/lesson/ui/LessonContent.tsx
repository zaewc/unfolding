import Link from "next/link";
import { Stepper } from "@/widgets/lesson-stepper";
import { returnLabel } from "@/widgets/lesson-state";
import { PracticeQuestion } from "./PracticeQuestion";
import type { CodeReference, LessonStep, LessonView, ProgressStage } from "../model/lesson";

const STEP_LABEL: Record<LessonStep, string> = { discover: "발견", understand: "이해", practice: "연습", apply: "적용", review: "복습" };
const STAGE_LABEL: Record<ProgressStage, string> = { not_started: "시작 전", learning: "학습 중", practiced: "연습 완료", verified: "이 버전 검증됨" };

function Evidence({ references, sha }: { references: CodeReference[]; sha: string }) {
  if (references.length === 0) {return null;}
  return (
    <section aria-label="코드 근거" className="my-6 rounded border border-border bg-surface px-4 py-3">
      <h3 className="m-0 text-base font-semibold">코드 근거</h3>
      <ul className="my-2 pl-5">
        {references.map((ref) => (
          <li key={`${ref.path}:${ref.start}-${ref.end}`} className="[overflow-wrap:anywhere]">
            <code>{ref.path}</code> {ref.start === ref.end ? `${ref.start}줄` : `${ref.start}–${ref.end}줄`}
          </li>
        ))}
      </ul>
      <p className="m-0 text-sm">
        줄 범위는 분석 스냅샷 <code title={sha}>{sha.slice(0, 7)}</code> 기준입니다. 발췌 본문은 코드 근거 연결 후 표시합니다.
      </p>
    </section>
  );
}

export function LessonContent({ lesson, steps, back }: {
  lesson: LessonView;
  steps: { step: LessonStep; body: string; references: CodeReference[] }[];
  back: string;
}) {
  const { stage, needsReverification } = lesson.progress;
  return (
    <main>
      <p className="action">
        <Link className="button" href={back}>← {returnLabel(back)}</Link>
      </p>
      <h1 className="[overflow-wrap:anywhere]">{lesson.title}</h1>
      <p className="flex flex-wrap gap-x-3 gap-y-1 text-sm [overflow-wrap:anywhere]">
        <span>레슨 {lesson.minutes}분</span>
        <span>버전 {lesson.version}</span>
        <span>스냅샷 <code title={lesson.snapshotSha}>{lesson.snapshotSha.slice(0, 7)}</code></span>
        <span>진행 상태: {STAGE_LABEL[stage]}</span>
      </p>
      {lesson.freshness.state === "stale" ? (
        <section role="status" aria-label="이전 버전의 레슨" className="rounded border-2 border-dashed border-text p-3 text-text">
          <p className="m-0 font-semibold">이전 버전의 레슨 — 게시 뒤 참조한 코드가 바뀌었습니다.</p>
          <p className="m-0 mt-1 text-sm">
            아래 내용과 코드 근거는 스냅샷 <code title={lesson.snapshotSha}>{lesson.snapshotSha.slice(0, 7)}</code> 기준이며 현재 코드와 다를 수 있습니다. 진행 상태는 그대로 둡니다.
            {lesson.freshness.needsReview ? " 검증을 마친 레슨이라 바뀐 코드로 다시 확인해 보세요." : ""}
          </p>
          {lesson.freshness.changed.length ? (
            <ul aria-label="바뀌었거나 사라진 파일" className="mt-2 mb-0 pl-5 text-sm">
              {lesson.freshness.changed.map((path) => <li key={path} className="[overflow-wrap:anywhere]"><code>{path}</code></li>)}
            </ul>
          ) : null}
        </section>
      ) : null}
      {needsReverification ? (
        <p role="status" className="rounded border border-muted p-3 text-text">
          이전 레슨 버전에서 검증했습니다. 이 버전은 아직 검증하지 않았습니다.
        </p>
      ) : null}
      <Stepper
        stages={steps.map(({ step, body, references }) => ({
          id: step,
          label: STEP_LABEL[step],
          body: (
            <>
              <div className="max-w-prose whitespace-pre-line [overflow-wrap:anywhere]">{body}</div>
              <Evidence references={references} sha={lesson.snapshotSha} />
              {step === "practice"
                ? lesson.practice?.questions.map((question, index) => (
                  <PracticeQuestion key={question.id} question={question} number={index + 1} />
                ))
                : null}
            </>
          ),
        }))}
      />
      <p className="note">단계 이동과 코드 열람만으로 진행 상태나 학습 성취가 기록되지는 않습니다.</p>
    </main>
  );
}
