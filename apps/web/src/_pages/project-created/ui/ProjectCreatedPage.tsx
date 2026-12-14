import { cookies } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";
import { readProject } from "@/entities/project";
import { SignInButton } from "@/features/sign-in";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { BrandBar } from "@/widgets/brand-bar";
import { readProjectId, readResult, RESULT_COPY } from "../model/result";

type Query = string | string[] | undefined;

export async function ProjectCreatedPage({
  params,
  searchParams,
}: {
  params: Promise<{ integrationId: string }>;
  searchParams: Promise<{ project?: Query; result?: Query }>;
}) {
  const { integrationId } = await params;
  const query = await searchParams;
  const projectId = readProjectId(query.project);
  const result = readResult(query.result);
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  const session = await readSession(token);
  const select = `/connect/github/${encodeURIComponent(integrationId)}`;
  const here = `${select}/created?${new URLSearchParams({
    project: projectId ?? "",
    result: result ?? "",
  }).toString()}`;

  if (session.kind === "signed-out") {
    return <SignedOut />;
  }
  if (session.kind === "unavailable") {
    return <Retry here={here} />;
  }
  if (projectId === null || result === null) {
    return (
      <Problem title="프로젝트를 찾을 수 없습니다" body="주소가 올바르지 않습니다. 저장소를 다시 골라 주세요.">
        <Link className="button" href={select}>
          저장소 고르기
        </Link>
      </Problem>
    );
  }

  // The create call's answer is only a hand-off; the API's own read decides what is shown.
  const project = await readProject(token, projectId);
  switch (project.kind) {
    case "active": {
      const copy = RESULT_COPY[result];
      return (
        <>
          <BrandBar>
            <span className="who">{session.login ?? "로그인됨"}</span>
          </BrandBar>
          <main>
            <h1>{copy.title}</h1>
            <p role="status">{copy.body}</p>
            <p>
              브랜치 <strong>{project.branch}</strong>
            </p>
            <p className="note">
              분석은 아직 시작되지 않았습니다. 프로젝트를 만든 것만으로는 코드를 가져오거나 AI로
              보내지 않으며, 분석 결과도 없습니다.
            </p>
            <p className="action">
              <Link className="button primary" href={`/projects/${projectId}/analysis`}>
                분석 화면으로
              </Link>
              <Link className="button" href={select}>
                다른 저장소 고르기
              </Link>
            </p>
          </main>
        </>
      );
    }
    case "signed-out":
      return <SignedOut />;
    case "not-found":
      return (
        <Problem
          title="프로젝트를 찾을 수 없습니다"
          body="없거나 삭제되었거나 내 계정의 프로젝트가 아닙니다. 저장소를 다시 골라 주세요."
        >
          <Link className="button" href={select}>
            저장소 고르기
          </Link>
        </Problem>
      );
    case "revoked":
      return (
        <Problem
          title="프로젝트에 접근할 수 없습니다"
          body="접근 확인이 만료되었거나 연결이 멈췄습니다. GitHub 연결을 다시 확인(재인증)해 주세요."
        >
          <Link className="button" href="/connect/github">
            GitHub 연결 다시 확인하기
          </Link>
        </Problem>
      );
    case "deleting":
      return (
        <Problem title="프로젝트를 삭제하는 중입니다" body="삭제 중인 프로젝트는 열 수 없습니다.">
          <Link className="button" href={select}>
            저장소 고르기
          </Link>
        </Problem>
      );
    case "unavailable":
      return <Retry here={here} />;
  }
}

function SignedOut() {
  return (
    <Problem title="로그인이 필요합니다" body="프로젝트를 보려면 먼저 로그인해야 합니다.">
      <SignInButton />
    </Problem>
  );
}

function Retry({ here }: { here: string }) {
  return (
    <Problem
      title="프로젝트를 확인하지 못했습니다"
      body="서버가 응답하지 않았습니다. 프로젝트는 만들어졌을 수 있으니 잠시 뒤 다시 확인해 주세요."
    >
      {/* A plain anchor on purpose: a full reload asks the API again. */}
      <a className="button" href={here}>
        다시 시도
      </a>
    </Problem>
  );
}

function Problem({ title, body, children }: { title: string; body: string; children: ReactNode }) {
  return (
    <>
      <BrandBar />
      <main>
        <h1>{title}</h1>
        <p role="alert" className="problem">
          <strong>안내</strong> {body}
        </p>
        <p className="action">{children}</p>
      </main>
    </>
  );
}
