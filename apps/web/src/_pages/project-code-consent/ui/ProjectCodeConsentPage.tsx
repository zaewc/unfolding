import type { Metadata } from "next";
import { cookies } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";
import { TRANSFER_NOTICE_VERSION, TransferTerms } from "@/entities/transfer-notice";
import { ProjectGrantForm, ProjectWithdrawForm } from "@/features/code-consent";
import { SignInButton } from "@/features/sign-in";
import {
  isSessionToken,
  isUuid,
  type ProjectConsent,
  type ProjectConsentRead,
  readProjectConsent,
  SESSION_COOKIE,
} from "@/shared/api";
import { type Message, PROBLEMS, projectConsentView, resultMessage } from "../model/consent";

export const metadata: Metadata = { title: "코드 전송 동의 · unfolding" };

function read(token: string | undefined, projectId: string): Promise<ProjectConsentRead> {
  if (!isSessionToken(token)) {
    return Promise.resolve({ kind: "signed-out" });
  }
  return isUuid(projectId) ? readProjectConsent(token, projectId) : Promise.resolve({ kind: "not-found" });
}

// Stored state only, so it works while GitHub is down or the repository is disconnected.
export async function ProjectCodeConsentPage({
  params,
  searchParams,
}: {
  params: Promise<{ projectId: string }>;
  searchParams: Promise<{ result?: string | string[] }>;
}) {
  const { projectId } = await params;
  const { result } = await searchParams;
  const state = await read((await cookies()).get(SESSION_COOKIE)?.value, projectId);

  const message = resultMessage(result, state.kind === "ok" ? state.consent.granted : null);

  if (state.kind !== "ok") {
    return (
      <Shell>
        {state.kind === "unavailable" ? <Result message={message} /> : null}
        {state.kind === "unavailable" ? (
          <p role="alert" className="problem">
            <strong>오류</strong> {PROBLEMS[state.kind]}
          </p>
        ) : (
          <p role="status">{PROBLEMS[state.kind]}</p>
        )}
        <p className="action">
          {state.kind === "signed-out" ? <SignInButton /> : null}
          {state.kind === "unavailable" ? (
            // A plain anchor on purpose: a full reload asks the API again.
            <a className="button" href={`/projects/${projectId}/consent`}>
              다시 시도
            </a>
          ) : null}
        </p>
        {state.kind === "unavailable" ? (
          // A withdrawal does not depend on the read, so a failed one must not block it.
          <>
            <p>
              상태를 몰라도 철회는 요청할 수 있습니다. 철회됐는지는 상태가 다시 보일 때 확인해 주세요.
            </p>
            <WithdrawEffect />
            <div className="action">
              <ProjectWithdrawForm projectId={projectId} />
            </div>
          </>
        ) : null}
      </Shell>
    );
  }

  return (
    <Shell>
      <Result message={message} />
      <Consent projectId={projectId} consent={state.consent} />
    </Shell>
  );
}

function Result({ message }: { message: Message | null }) {
  return message === null ? null : (
    <p role={message.tone} className={message.tone === "alert" ? "problem" : undefined}>
      {message.tone === "alert" ? <strong>오류</strong> : null} {message.text}
    </p>
  );
}

function WithdrawEffect() {
  return (
    <p>
      철회하면 이 프로젝트에서 그 뒤에 시작하는 분석 단계부터 코드를 보내지 않습니다. 이미 시작된 단계의
      전송은 끝까지 진행될 수 있고, 이미 보낸 코드를 공급자가 삭제한다고 약속할 수 없습니다.
    </p>
  );
}

function Consent({ projectId, consent }: { projectId: string; consent: ProjectConsent }) {
  const view = projectConsentView(consent);
  switch (view) {
    case "granted":
    case "granted-blocked":
      return (
        <>
          <p>
            <strong>동의함</strong>
            {consent.noticeVersion === null ? null : ` · 동의한 안내 버전 ${String(consent.noticeVersion)}`}
          </p>
          {view === "granted" ? (
            <p>분석할 때 이 프로젝트의 코드를 외부 AI로 보낼 수 있습니다.</p>
          ) : (
            <p>
              지금은 이 프로젝트의 코드를 외부 AI로 보내지 않습니다. <Link href="/settings">설정</Link>의
              코드 전송 동의가 없거나 전송 기능이 꺼져 있기 때문입니다. 둘 다 갖춰지면 다시 보낼 수 있게
              되니, 원하지 않으면 여기서 철회해 주세요.
            </p>
          )}
          {consent.noticeVersion === TRANSFER_NOTICE_VERSION ? null : (
            <p>동의한 뒤 안내가 바뀌었습니다. 아래에서 지금 안내를 확인할 수 있습니다.</p>
          )}
          <WithdrawEffect />
          <div className="action">
            <ProjectWithdrawForm projectId={projectId} />
          </div>
          <details>
            <summary>안내 다시 보기</summary>
            <TransferTerms id="project-consent-terms" />
          </details>
        </>
      );
    case "open":
      return (
        <>
          <p>
            <strong>동의하지 않음</strong> · 이 프로젝트의 코드를 외부 AI로 보내지 않습니다.
          </p>
          <ProjectGrantForm projectId={projectId} />
        </>
      );
    case "needs-user-consent":
      return (
        <>
          <p>
            <strong>동의하지 않음</strong> · 이 프로젝트의 코드를 외부 AI로 보내지 않습니다.
          </p>
          <p>
            지금은 이 프로젝트의 동의를 받을 수 없습니다. 설정의 코드 전송 동의가 없거나 전송 기능이
            아직 꺼져 있기 때문입니다. 어느 쪽인지는 설정에서 확인할 수 있습니다.
          </p>
          <p className="action">
            <Link className="button" href="/settings">
              설정으로
            </Link>
          </p>
        </>
      );
  }
}

function Shell({ children }: { children: ReactNode }) {
  return (
    <main>
      <h1>이 프로젝트의 외부 AI 코드 전송</h1>
      {children}
    </main>
  );
}

export function ProjectCodeConsentLoading() {
  return (
    <Shell>
      <p role="status">동의 상태를 확인하는 중입니다.</p>
    </Shell>
  );
}
