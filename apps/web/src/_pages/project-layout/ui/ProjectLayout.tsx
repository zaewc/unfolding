import { cookies } from "next/headers";
import Link from "next/link";
import { Suspense, type ReactNode } from "react";
import { readProject } from "@/entities/project";
import { SESSION_COOKIE } from "@/shared/api";
import { BrandBar } from "@/widgets/brand-bar";

const NOTE = "m-0 text-sm text-muted";
const LINK = "inline-flex min-h-11 items-center";

function ConsentLink({ projectId }: { projectId: string }) {
  return <Link className={LINK} href={`/projects/${projectId}/consent`}>코드 전송 동의</Link>;
}

// Persistent project context for /projects/[projectId]/** (#70 R4). Shown only after the
// API confirms the Project: the id is the route's, the branch the API's, and the SHA row
// says plainly it is not available yet. The page under it explains every non-active state.
async function ProjectNav({ projectId }: { projectId: string }) {
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  const access = await readProject(token, projectId);
  if (access.kind === "revoked" || access.kind === "unavailable") {
    // The consent page needs no GitHub access, so withdrawing stays reachable here.
    return (
      <nav aria-label="현재 프로젝트" className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1">
        <p className={NOTE}>프로젝트 정보를 확인하지 못했습니다.</p>
        <ConsentLink projectId={projectId} />
      </nav>
    );
  }
  if (access.kind !== "active") {
    return <p className={NOTE}>프로젝트 정보를 확인하지 못했습니다.</p>;
  }
  return (
    <nav aria-label="현재 프로젝트" className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 [overflow-wrap:anywhere]">
      <Link className={LINK} href={`/projects/${projectId}`}>지식 지도</Link>
      <ConsentLink projectId={projectId} />
      <dl className="m-0 flex min-w-0 flex-wrap gap-x-3 gap-y-1 text-sm [&_dd]:min-w-0 [&_dt]:shrink-0">
        <div className="flex min-w-0 gap-1"><dt>프로젝트</dt><dd className="m-0"><code title={projectId}>{projectId.slice(0, 8)}</code></dd></div>
        <div className="flex min-w-0 gap-1"><dt>branch</dt><dd className="m-0"><code>{access.branch}</code></dd></div>
        {/* ponytail: GET /projects/{id} has no SHA; show it once analysis snapshots are connected. */}
        <div className="flex min-w-0 gap-1"><dt>SHA</dt><dd className="m-0">분석 연결 전이라 없음</dd></div>
      </dl>
    </nav>
  );
}

export async function ProjectLayout({ children, params }: {
  children: ReactNode;
  params: Promise<{ projectId: string }>;
}) {
  const { projectId } = await params;
  return (
    <>
      <BrandBar>
        {/* Suspense keeps each route's loading.tsx visible while the project is read. */}
        <Suspense fallback={<p className={NOTE} role="status">프로젝트 정보를 확인하는 중…</p>}>
          <ProjectNav projectId={projectId} />
        </Suspense>
      </BrandBar>
      {children}
    </>
  );
}
