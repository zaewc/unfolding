import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";
import { atlasHref, evidenceLine, evidenceText, getNode, lessonHref, previousSnapshot, project, ProjectContext, requireProject } from "@/entities/knowledge-graph";
import { FLOW_FEATURE } from "@/entities/lesson";
import { BLOCKING, ContextBar, pickState, StateNotice, StateSwitcher, systemSwitch, type SystemState } from "@/shared/prototype";
import { type ChangeItem, type ChangeSection, changes, type RefreshStatus } from "../model/data";
import { NewResultsNotice } from "./NewResultsNotice";

export const metadata: Metadata = { title: "변경 기록 · 프로토타입", robots: { index: false } };

const EXTRA = [
  { slug: "content-failed", label: "콘텐츠 생성 실패" },
  { slug: "webhook-missed", label: "웹훅 누락" },
  { slug: "branch-deleted", label: "branch 삭제" },
] as const;
const STATES = [...systemSwitch.map((s) => s.slug), ...EXTRA.map((s) => s.slug)];

// Shared system states this screen adds; empty and error keep their own layouts below.
const NOTICE: Partial<Record<SystemState, { title: string; body: string }>> = {
  loading: { title: "변경 기록을 불러오는 중입니다", body: "두 snapshot 사이의 변경을 읽고 있습니다. 지도와 레슨은 그동안에도 열 수 있습니다." },
  partial: { title: "변경 기록의 일부만 확인되었습니다", body: "새 기술·새 기능·변경된 기능까지만 비교를 마쳤습니다. 영향받은 레슨과 재분석 항목은 아직 확인하지 못해 비워 둡니다." },
  stale: { title: "더 새로운 커밋이 아직 비교되지 않았습니다", body: `아래 기록은 target ${project.targetSha.slice(0, 7)}까지입니다. 이후 push는 다음 분석에서 반영됩니다.` },
  limit: { title: "분석 한도에 도달해 다음 비교가 대기 중입니다", body: "한도가 다시 채워지면 새 커밋을 비교합니다. 그동안 마지막 비교 결과를 그대로 보여 줍니다." },
  revoked: { title: "저장소 접근 권한이 회수되었습니다", body: "권한이 없어 변경 근거(경로와 코드)를 보여줄 수 없습니다. 저장소를 다시 연결하면 이어서 볼 수 있습니다." },
  deleting: { title: "이 프로젝트의 데이터를 삭제하는 중입니다", body: "삭제가 시작되어 변경 기록과 근거에 접근할 수 없습니다. 완료되면 목록에서 사라집니다." },
};
type ViewState = SystemState | (typeof EXTRA)[number]["slug"] | "default";

const SECTIONS: { id: ChangeSection; title: string }[] = [
  { id: "new-tech", title: "새 기술" },
  { id: "new-feature", title: "새 기능" },
  { id: "changed-feature", title: "변경된 기능" },
  { id: "affected-lesson", title: "영향받은 레슨" },
  { id: "reanalysis", title: "재분석 필요 항목" },
];

// Status and evidence always carry text and a symbol or line style, never color alone.
const STATUS: Record<RefreshStatus, { symbol: string; label: string }> = {
  refreshed: { symbol: "✓", label: "갱신됨" },
  "regen-pending": { symbol: "◷", label: "재생성 대기" },
  needs_review: { symbol: "!", label: "검토 필요 · needs_review" },
};

const short = (sha: string) => sha.slice(0, 7);
const base = `/prototype/projects/${project.id}`;

function Badge({ children, border = "border-solid" }: { children: ReactNode; border?: string }) {
  return (
    <span className={`inline-flex items-center gap-1 rounded border-2 border-muted ${border} px-2 text-sm text-text`}>
      {children}
    </span>
  );
}

// Display name always comes from the canonical node (the module for an affected lesson).
const nameOf = (item: ChangeItem) => getNode(item.moduleId ?? item.targetId).name;

function ItemLinks({ item, from, lessonSnapshot }: { item: ChangeItem; from: string; lessonSnapshot: string }) {
  const link = "font-semibold text-text underline underline-offset-4";
  const name = nameOf(item);
  if (item.section === "affected-lesson") {
    return (
      <>
        <Link className={link} href={lessonHref(item.targetId, lessonSnapshot, from)}>
          {name} 레슨 열기{lessonSnapshot === previousSnapshot.snapshotId ? " (이전 버전)" : ""}
        </Link>
        <Link className={link} href={atlasHref(`&focus=${item.moduleId ?? ""}`)}>
          지도에서 {name} 보기
        </Link>
      </>
    );
  }
  // Code Anatomy exists for the checkout flow only; other targets open in the Atlas.
  if (item.targetId === FLOW_FEATURE) {
    return (
      <Link className={link} href={`${base}/features/${item.targetId}?snapshot=${project.snapshotId}`}>
        {name} 기능 자세히 보기
      </Link>
    );
  }
  return (
    <Link className={link} href={atlasHref(`&focus=${item.targetId}`)}>
      지도에서 {name} 보기
    </Link>
  );
}

function Item({ item, state, from }: { item: ChangeItem; state: ViewState; from: string }) {
  const contentFailed = state === "content-failed" && item.section === "affected-lesson";
  const status = STATUS[contentFailed ? "regen-pending" : item.status];
  return (
    <li className="rounded border border-border bg-elevated p-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h3 className="m-0 text-base font-semibold">{nameOf(item)}</h3>
        <span className="flex flex-wrap gap-2">
          <Badge>
            <span aria-hidden="true">{status.symbol}</span>
            <span>갱신 상태: {status.label}</span>
          </Badge>
          <Badge border={evidenceLine[item.evidence]}>{evidenceText[item.evidence]}</Badge>
        </span>
      </div>
      <div className="mt-2 mb-1 text-text">{item.what}</div>
      <div className="m-0 text-sm">
        왜: {item.why} <code className="break-all text-text">{item.path}</code>
      </div>
      {contentFailed ? (
        <div className="mt-2 mb-0 text-sm text-text">
          새 레슨 생성에 실패해 이전 게시 레슨({previousSnapshot.snapshotId})을 계속 보여 줍니다.
        </div>
      ) : null}
      <div className="mt-3 mb-0 flex flex-wrap gap-x-4 gap-y-2">
        <ItemLinks item={item} from={from} lessonSnapshot={contentFailed ? previousSnapshot.snapshotId : project.snapshotId} />
      </div>
    </li>
  );
}

const BANNERS: Partial<Record<ViewState, { title: string; body: string }>> = {
  "content-failed": {
    title: "분석은 성공했지만 레슨 콘텐츠 생성이 실패했습니다",
    body: "변경 분석 결과는 아래와 같습니다. 영향받은 레슨은 재생성을 기다리며, 그동안 이전 게시 레슨을 보여 줍니다.",
  },
  "webhook-missed": {
    title: "최근 push 알림을 받지 못했을 수 있습니다",
    body: `GitHub 웹훅이 한동안 도착하지 않았습니다. 아래 기록은 target ${short(project.targetSha)}까지이며, 이후 push는 반영되지 않았을 수 있습니다.`,
  },
  "branch-deleted": {
    title: `분석하던 branch ${project.branch}가 저장소에서 삭제됐습니다`,
    body: "새 분석을 멈췄습니다. 마지막 게시 결과를 읽기 전용으로 유지합니다. 다른 branch 선택은 저장소 설정 흐름에서 합니다(프로토타입 범위 밖).",
  },
};

export async function ChangesPage({
  params,
  searchParams,
}: {
  params: Promise<{ projectId: string }>;
  searchParams: Promise<{ state?: string | string[] }>;
}) {
  const { projectId } = await params;
  requireProject(projectId);
  const state: ViewState = pickState((await searchParams).state, STATES) ?? "default";
  const notice = NOTICE[state as SystemState];
  const from = `${base}/changes?snapshot=${project.snapshotId}${state === "default" ? "" : `&state=${state}`}`;
  const banner = BANNERS[state];

  return (
    <>
      <ContextBar sticky>
        <ProjectContext branchNote={state === "branch-deleted" ? " (삭제됨)" : ""} />
        <span>
          이전 게시 <code>{short(previousSnapshot.sha)}</code>
        </span>
        <nav aria-label="프로젝트">
          <Link className="text-text underline underline-offset-4" href={atlasHref()}>
            지도(Atlas)로 돌아가기
          </Link>
        </nav>
      </ContextBar>
      <main className="text-[1rem]">
        <h1>변경 기록</h1>
        <p>
          이전 게시 snapshot {previousSnapshot.snapshotId}(<code>{short(previousSnapshot.sha)}</code>)와 새 snapshot{" "}
          {project.snapshotId}(target <code>{short(project.targetSha)}</code>) 사이에 학습에 영향을 준 변경입니다.
        </p>

        {state === "error" ? (
          <div role="alert" className="rounded border-2 border-error p-4">
            <div className="m-0 font-semibold text-text">변경 기록을 불러오지 못했습니다</div>
            <div className="mt-1 mb-2">일시적인 오류일 수 있습니다. 지도와 레슨은 이전 게시 결과로 계속 볼 수 있습니다.</div>
            <Link className="font-semibold text-text underline underline-offset-4" href={`${base}/changes?snapshot=${project.snapshotId}`}>
              다시 불러오기
            </Link>
          </div>
        ) : (
          <>
            {notice ? <StateNotice state={state as SystemState} {...notice} /> : null}
            {banner ? (
              <div role="status" className="mb-6 rounded border-2 border-muted border-dashed p-4">
                <div className="m-0 font-semibold text-text">
                  <span aria-hidden="true">⚠ </span>
                  {banner.title}
                </div>
                <div className="mt-1 mb-0">{banner.body}</div>
              </div>
            ) : null}

            {BLOCKING.includes(state) && state !== "empty" ? null : state === "empty" ? (
              <div className="rounded border border-border bg-surface p-4 text-text">
                두 snapshot 사이에 기능·기술·레슨에 영향을 준 변경이 없습니다. 기존 레슨을 그대로 이어 배우면 됩니다.
              </div>
            ) : (
              SECTIONS.slice(0, state === "partial" ? 3 : undefined).map((section) => {
                const items = changes.filter((c) => c.section === section.id);
                return (
                  <section key={section.id} aria-labelledby={`h-${section.id}`} className="mb-8">
                    <h2 id={`h-${section.id}`} className="mb-3 text-lg font-semibold">
                      {section.title} <span className="font-normal text-muted">({items.length})</span>
                    </h2>
                    {items.length === 0 ? (
                      <p>이번 변경에는 없습니다.</p>
                    ) : (
                      <ul className="m-0 grid list-none gap-3 p-0">
                        {items.map((item) => (
                          <Item key={item.targetId} item={item} state={state} from={from} />
                        ))}
                      </ul>
                    )}
                  </section>
                );
              })
            )}

            {BLOCKING.includes(state) ? null : <section aria-labelledby="h-notice" className="mt-10 border-t border-border pt-6">
              <h2 id="h-notice" className="mb-2 text-lg font-semibold">
                지도용 갱신 안내 견본
              </h2>
              <p>새 분석 결과는 현재 화면을 몰래 바꾸지 않고, 아래 안내로 알린 뒤 사용자가 고를 때만 엽니다.</p>
              <NewResultsNotice sha={project.targetSha} href={atlasHref()} />
            </section>}
          </>
        )}
        <StateSwitcher base={`${base}/changes?snapshot=${project.snapshotId}`} states={[...systemSwitch, ...EXTRA]} current={state === "default" ? null : state} />
      </main>
    </>
  );
}
