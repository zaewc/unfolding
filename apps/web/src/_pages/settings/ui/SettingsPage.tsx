import { cookies } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";
import { TRANSFER_NOTICE_VERSION, TransferTerms } from "@/entities/transfer-notice";
import { GrantForm, WithdrawForm } from "@/features/code-consent";
import { SignInButton } from "@/features/sign-in";
import { type CodeConsent, isSessionToken, readCodeConsent, readSession, SESSION_COOKIE } from "@/shared/api";
import { BrandBar } from "@/widgets/brand-bar";
import { codeConsentView, type Message, resultMessage } from "../model/settings";

export async function SettingsPage({
  searchParams,
}: {
  searchParams: Promise<{ result?: string | string[] }>;
}) {
  const { result } = await searchParams;
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  const session = await readSession(token);
  const read =
    session.kind !== "signed-in"
      ? session
      : isSessionToken(token)
        ? await readCodeConsent(token)
        : ({ kind: "signed-out" } as const);

  if (read.kind === "signed-out") {
    return (
      <Shell login={null}>
        <p>설정을 보려면 먼저 로그인해야 합니다.</p>
        <p className="action">
          <SignInButton />
        </p>
      </Shell>
    );
  }
  const message = resultMessage(result, read.kind === "ok" ? read.consent.granted : null);
  if (read.kind !== "ok") {
    return (
      <Shell login={session.kind === "signed-in" ? session.login : null}>
        <Result message={message} />
        <p role="alert" className="problem">
          <strong>오류</strong> 서버가 응답하지 않아 동의 상태를 확인하지 못했습니다. 잠시 뒤 다시
          시도해 주세요.
        </p>
        <p className="action">
          {/* A plain anchor on purpose: a full reload asks the API again. */}
          <a className="button" href="/settings">
            다시 시도
          </a>
        </p>
        {/* A withdrawal does not depend on the read, so a failed one must not block it. */}
        <section aria-labelledby="code-consent">
          <h2 id="code-consent">외부 AI로 코드 전송</h2>
          <p>
            상태를 몰라도 동의 철회는 요청할 수 있습니다. 철회됐는지는 상태가 다시 보일 때 확인해 주세요.
          </p>
          <WithdrawEffect />
          <div className="action">
            <WithdrawForm />
          </div>
        </section>
      </Shell>
    );
  }

  return (
    <Shell login={session.kind === "signed-in" ? session.login : null}>
      <Result message={message} />
      <section aria-labelledby="code-consent">
        <h2 id="code-consent">외부 AI로 코드 전송</h2>
        <CodeConsentSection consent={read.consent} />
      </section>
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
      철회하면 모든 프로젝트에서 그 뒤에 시작하는 분석 단계부터 코드를 보내지 않습니다. 이미 시작된
      단계의 전송은 끝까지 진행될 수 있고, 이미 보낸 코드를 공급자가 삭제한다고 약속할 수 없습니다.
    </p>
  );
}

function CodeConsentSection({ consent }: { consent: CodeConsent }) {
  const view = codeConsentView(consent);
  switch (view) {
    case "granted":
    case "granted-off":
      return (
        <>
          <p>
            <strong>동의함</strong>
            {consent.noticeVersion === null ? null : ` · 동의한 안내 버전 ${String(consent.noticeVersion)}`}
          </p>
          {consent.noticeVersion === null || consent.noticeVersion === TRANSFER_NOTICE_VERSION ? null : (
            <p>
              동의한 뒤 안내가 바뀌었습니다. 아래에서 지금 안내를 확인하고, 원하지 않으면 철회할 수
              있습니다.
            </p>
          )}
          <p>
            {view === "granted"
              ? "프로젝트마다 따로 동의한 저장소의 코드만 외부 AI로 보냅니다."
              : "코드 전송 기능이 꺼져 있어 지금은 코드를 외부 AI로 보내지 않습니다."}
          </p>
          <WithdrawEffect />
          <div className="action">
            <WithdrawForm />
          </div>
          <details>
            <summary>안내 다시 보기</summary>
            <TransferTerms id="code-consent-terms" />
          </details>
        </>
      );
    case "open":
      return (
        <>
          <p>
            <strong>동의하지 않음</strong> · 코드를 외부 AI로 보내지 않습니다.
          </p>
          {consent.noticeVersion !== null ? (
            <p>
              다시 동의하면, 프로젝트별 동의를 철회하지 않은 프로젝트는 바로 다시 코드를 보낼 수 있게
              됩니다.
            </p>
          ) : null}
          <GrantForm />
        </>
      );
    case "unavailable":
      return (
        <>
          <p>
            <strong>준비 중</strong> · 지금은 동의를 받지 않으며 코드를 외부 AI로 보내지 않습니다.
          </p>
          <p className="note">아래는 임시 안내이고 동의를 받기 전에 바뀔 수 있습니다.</p>
          <TransferTerms id="code-consent-terms" />
        </>
      );
  }
}

function Shell({ login, children }: { login: string | null; children: ReactNode }) {
  return (
    <>
      <BrandBar>{login === null ? null : <span className="who">{login}</span>}</BrandBar>
      <main>
        <h1>설정</h1>
        {children}
        <p className="action">
          <Link href="/">처음 화면으로</Link>
        </p>
      </main>
    </>
  );
}
