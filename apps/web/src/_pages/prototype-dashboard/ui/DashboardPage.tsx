import Link from "next/link";
import type { ReactNode } from "react";
import { atlasHref, evidenceLabel, getNode, lessonHref, project, ProjectContext } from "@/entities/knowledge-graph";
import { ContextBar, pickState, requirePrototype, STATE_LABEL, StateNotice, StateSwitcher } from "@/shared/prototype";
import { changeNotice, currentLesson, discoveries, recommendation, reviewDue } from "../model/data";

// Review-only states (D3/D4 provisional). Unknown values fall back to the fixture default.
const STATES = {
  loading: STATE_LABEL.loading.label,
  empty: "첫 방문(프로젝트 없음)",
  error: "오류",
  partial: STATE_LABEL.partial.label,
  stale: "stale",
  limit: STATE_LABEL.limit.label,
  revoked: STATE_LABEL.revoked.label,
  deleting: STATE_LABEL.deleting.label,
  pending: "분석 대기",
  "no-recommendation": "추천 없음",
} as const;

// Text for the shared system states this screen adds; empty/error/stale keep their own layouts below.
const NOTICE = {
  loading: { title: "오늘의 학습을 불러오는 중입니다", body: "진행 중인 레슨과 추천을 읽고 있습니다. 잠시 뒤 이 자리에 표시됩니다." },
  partial: { title: "학습 정보의 일부만 불러왔습니다", body: "이어 배우기와 추천은 표시했지만 최근 발견 일부를 읽지 못했습니다. 보이는 항목은 그대로 열 수 있습니다." },
  limit: { title: "분석 한도에 도달해 새 분석이 대기 중입니다", body: "한도가 다시 채워지면 최신 커밋을 분석합니다. 그동안 마지막 게시 결과로 계속 학습할 수 있습니다." },
  revoked: { title: "저장소 접근 권한이 회수되었습니다", body: "권한이 없어 이 프로젝트의 레슨과 코드 근거를 열 수 없습니다. 저장소를 다시 연결하면 학습 기록과 함께 이어집니다." },
  deleting: { title: "이 프로젝트의 데이터를 삭제하는 중입니다", body: "삭제가 시작되어 레슨과 코드 근거에 접근할 수 없습니다. 완료되면 이 화면에서 사라집니다." },
} as const;
type State = keyof typeof STATES | "default";

const shortSha = project.targetSha.slice(0, 7);
const lesson = (lessonId: string) => lessonHref(lessonId, project.snapshotId, "/prototype/dashboard");
const nodeName = (id: string) => getNode(id).name;

const link =
  "inline-flex min-h-11 items-center rounded border border-muted px-4 font-semibold text-text no-underline hover:bg-selected";
const primary =
  "inline-flex min-h-11 items-center rounded border border-primary bg-primary px-4 font-semibold text-on-primary no-underline hover:bg-primary-hover";

function Section({
  id,
  title,
  children,
  wide = false,
}: {
  id: string;
  title: string;
  children: ReactNode;
  wide?: boolean;
}) {
  return (
    <section
      aria-labelledby={id}
      className={`rounded border border-border bg-elevated p-4 ${wide ? "md:col-span-2" : ""}`}
    >
      <h2 id={id}>{title}</h2>
      {children}
    </section>
  );
}

function ProjectPlace({ state }: { state: State }) {
  const status =
    state === "pending"
      ? "분석 대기 — 대기열에서 순서를 기다리고 있습니다"
      : state === "stale"
        ? "게시본이 최신 커밋보다 뒤처짐"
        : "분석 게시됨";
  return (
    <Section id="place" title="프로젝트">
      <p className="!mb-1 !text-lg !font-semibold !text-text">{project.name}</p>
      <p className="!mb-3 !text-sm">
        branch <code className="text-text">{project.branch}</code> · target SHA{" "}
        <code className="text-text">{shortSha}</code>
        <br />
        상태: {status}
      </p>
      <Link className={link} href={atlasHref()}>
        지도에서 프로젝트 탐색
      </Link>
    </Section>
  );
}

function Continue({ state }: { state: State }) {
  return (
    <Section id="continue" title="이어 배우기" wide>
      <p className="!mb-1 !text-xl !font-semibold !text-text">
        {nodeName(currentLesson.moduleId)}
      </p>
      <p className="!mb-3">
        {currentLesson.status} · {currentLesson.step} · 남은 분량 약{" "}
        {currentLesson.minutes}분
      </p>
      {state === "stale" ? (
        <p className="!mb-3 !text-text">
          <strong>갱신 확인 필요</strong> 이 레슨은 {shortSha} 기준입니다. 이후
          커밋에서 관련 코드가 바뀌었을 수 있습니다.
        </p>
      ) : null}
      <Link
        className={primary}
        href={lesson(currentLesson.lessonId)}
      >
        이어 배우기
      </Link>
    </Section>
  );
}

function Recommendation({ state }: { state: State }) {
  if (state === "no-recommendation") {
    return (
      <Section id="today" title="오늘 추천">
        <p>
          지금 추천할 학습이 없습니다. 진행 중인 레슨을 마치거나 지도에서 분석
          결과를 확인해 다음 모듈을 고를 수 있습니다.
        </p>
        <Link className={link} href={atlasHref()}>
          분석 결과 확인
        </Link>
      </Section>
    );
  }
  return (
    <Section id="today" title="오늘 추천 1개">
      <p className="!mb-1 !font-semibold !text-text">
        {nodeName(recommendation.moduleId)}
      </p>
      <p className="!mb-3">
        {recommendation.reason} 약 {recommendation.minutes}분.
      </p>
      <Link
        className={link}
        href={lesson(recommendation.lessonId)}
      >
        추천 학습 시작
      </Link>
    </Section>
  );
}

function Discoveries({ partial }: { partial: boolean }) {
  const shown = partial ? discoveries.slice(0, 2) : discoveries;
  return (
    <Section id="found" title="최근 발견">
      <ul className="m-0 list-none space-y-3 p-0">
        {shown.map((d) => (
          <li key={d.nodeId}>
            <p className="!mb-0 !text-text">{d.text}</p>
            <p className="!mb-0 !text-sm">
              <span className="font-semibold">[{evidenceLabel({ relation: "uses", evidence: d.evidence })}]</span>{" "}
              <code>{d.path}</code> @ {shortSha}
            </p>
          </li>
        ))}
      </ul>
      {partial ? (
        <p className="!mt-3 !mb-0 !text-sm !text-text">
          <span aria-hidden="true">◐ </span>나머지 {discoveries.length - shown.length}개 발견은 불러오지 못했습니다.
        </p>
      ) : null}
    </Section>
  );
}

function Changes() {
  return (
    <Section id="changes" title="변경·복습">
      <p className="!mb-2 !text-text">{changeNotice.text}</p>
      <p className="!mb-3">
        {reviewDue ? reviewDue.text : "복습 시점이 된 모듈은 없습니다."}
      </p>
      <Link className={link} href={`/prototype/projects/${project.id}/changes?snapshot=${project.snapshotId}`}>
        변경 확인
      </Link>
    </Section>
  );
}

function Body({ state }: { state: State }) {
  if (state === "empty") {
    return (
      <Section id="empty" title="아직 연결한 프로젝트가 없습니다" wide>
        <p>
          GitHub 저장소를 연결하면 코드를 근거로 기능·기술 학습 경로를 만듭니다.
          연결은 권한과 코드 전송에 동의하는 별도 단계에서 진행합니다.
        </p>
        {/* ponytail: the consent flow is a separate step page outside this prototype; button stays inert. */}
        <button
          type="button"
          className={`${primary} disabled:cursor-not-allowed disabled:opacity-60`}
          aria-describedby="connect-note"
          disabled
        >
          새 프로젝트 연결
        </button>
        <p id="connect-note" className="!mt-2 !mb-0 !text-sm">
          프로토타입에는 연결 단계가 없어 버튼이 동작하지 않습니다.
        </p>
      </Section>
    );
  }
  if (state === "error") {
    return (
      <>
        <ProjectPlace state={state} />
        <Section id="error" title="학습 정보를 불러오지 못했습니다">
          <p role="alert">
            <strong className="text-error">오류</strong> 현재 학습과 추천을 읽지
            못했습니다. 학습 기록은 그대로 남아 있습니다.
          </p>
          <Link className={link} href="/prototype/dashboard">
            다시 시도
          </Link>
        </Section>
      </>
    );
  }
  if (state === "loading" || state === "revoked" || state === "deleting") {
    return (
      <div className="md:col-span-2">
        <StateNotice state={state} {...NOTICE[state]} />
      </div>
    );
  }
  if (state === "pending") {
    return (
      <>
        <ProjectPlace state={state} />
        <Section id="wait" title="분석이 끝나면 첫 학습을 추천합니다">
          <p>
            분석 결과가 게시되기 전에는 레슨과 발견을 보여주지 않습니다. 대기
            중에도 취소하거나 나중에 다시 확인할 수 있습니다.
          </p>
        </Section>
      </>
    );
  }
  return (
    <>
      <Continue state={state} />
      <ProjectPlace state={state} />
      <Recommendation state={state} />
      <Discoveries partial={state === "partial"} />
      <Changes />
    </>
  );
}

export async function DashboardPage({
  searchParams,
}: {
  searchParams: Promise<{ state?: string | string[] }>;
}) {
  requirePrototype();
  const state: State = pickState((await searchParams).state, Object.keys(STATES) as (keyof typeof STATES)[]) ?? "default";
  const hasProject = state !== "empty";

  return (
    <>
      <ContextBar>
        <strong>Personal Knowledge Space</strong>
        {hasProject ? <ProjectContext /> : null}
      </ContextBar>
      <main className="!max-w-6xl !px-4 !py-6 text-[1rem]">
        <h1>오늘의 학습</h1>
        {state === "stale" ? (
          <p
            role="status"
            className="!rounded !border !border-muted !p-3 !text-text"
          >
            <strong>stale</strong> 게시된 분석은 {shortSha} 기준이며 branch{" "}
            {project.branch}의 최신 커밋을 아직 반영하지 않았습니다. 레슨은 열
            수 있지만 내용이 현재 코드와 다를 수 있습니다.
          </p>
        ) : null}
        {state === "partial" || state === "limit" ? <StateNotice state={state} {...NOTICE[state]} /> : null}
        <div className="grid gap-4 md:grid-cols-2">
          <Body state={state} />
        </div>
        <StateSwitcher
          base="/prototype/dashboard"
          states={Object.entries(STATES).map(([slug, label]) => ({ slug, label }))}
          current={state === "default" ? null : state}
        />
      </main>
    </>
  );
}
