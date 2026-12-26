import Link from "next/link";
import { LogoutForm } from "@/features/logout";
import { BrandBar } from "@/widgets/brand-bar";
import type { ListedProject } from "@/entities/project";
import { DASHBOARD_COPY, type DashboardResult, type DashboardState } from "../model/dashboard";

export type Notice = "logout-failed" | "logout-refused" | null;

const NOTICES: Record<Exclude<Notice, null>, string> = {
  "logout-failed":
    "로그아웃하지 못했습니다. 로그인 상태는 그대로입니다. 잠시 뒤 다시 시도해 주세요.",
  "logout-refused":
    "로그아웃 요청이 거부되었습니다. 로그인 상태는 그대로이며 다시 시도해도 해결되지 않습니다.",
};

function Action({ state }: { state: DashboardState }) {
  switch (state) {
    case "first-visit":
      return (
        <Link className="button primary" href="/connect/github">
          새 프로젝트 연결
        </Link>
      );
    case "not-connected":
      return (
        <Link className="button" href="/connect/github">
          GitHub 연결 확인
        </Link>
      );
    case "error":
      // A plain anchor so the session and data are read again on a full reload.
      // eslint-disable-next-line @next/next/no-html-link-for-pages
      return <a className="button" href="/">다시 시도</a>;
    case "projects":
      return (
        <Link className="button" href="/connect/github">
          다른 저장소 연결
        </Link>
      );
    case "pending":
    case "no-recommendation":
      return null;
  }
}

// Repository names are not stored (contracts/github-projects.md #59), so the numeric ID labels it.
function ProjectEntry({ project }: { project: ListedProject }) {
  const href = `/projects/${encodeURIComponent(project.id)}`;
  switch (project.access) {
    case "available":
      return (
        <Link href={href}>
          저장소 #{project.repositoryId} · <code>{project.branch}</code>
        </Link>
      );
    case "blocked":
      return (
        <>
          <Link href={href}>접근 권한을 확인할 프로젝트</Link>{" "}
          <span className="note">저장소 연결 또는 권한을 다시 확인해야 열 수 있습니다.</span>
        </>
      );
    case "deletion_pending":
      return <span className="note">삭제 진행 중인 프로젝트</span>;
  }
}

export function Dashboard({
  login,
  notice,
  dashboard,
}: {
  login: string | null;
  notice: Notice;
  dashboard: DashboardResult;
}) {
  const state = dashboard.kind;
  const copy = DASHBOARD_COPY[state];
  return (
    <>
      <BrandBar>
        <div className="account">
          <span className="who">{login ?? "로그인됨"}</span>
          <Link href="/settings">설정</Link>
          <LogoutForm />
        </div>
      </BrandBar>
      <main>
        {notice ? (
          <p role="alert" className="problem">
            <strong>오류</strong> {NOTICES[notice]}
          </p>
        ) : null}
        <section
          aria-labelledby="dashboard-status"
          role={state === "error" ? "alert" : "status"}
        >
          <h1 id="dashboard-status">{copy.title}</h1>
          <p>{copy.body}</p>
          {dashboard.projects.length > 0 ? (
            <ul aria-label="프로젝트 목록">
              {dashboard.projects.map((project) => (
                <li key={project.id}>
                  <ProjectEntry project={project} />
                </li>
              ))}
            </ul>
          ) : null}
          {dashboard.truncated ? <p className="note">최근 프로젝트 100개까지만 표시합니다.</p> : null}
          {state === "pending" || state === "no-recommendation" ? null : (
            <p className="action">
              <Action state={state} />
            </p>
          )}
        </section>
      </main>
    </>
  );
}
