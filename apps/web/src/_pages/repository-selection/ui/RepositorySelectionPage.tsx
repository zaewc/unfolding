import { cookies } from "next/headers";
import Link from "next/link";
import { Suspense } from "react";
import { createProjectAction, SubmitButton, TransferNotice } from "@/features/create-project";
import { SignInButton } from "@/features/sign-in";
import { type CodeConsentRead, listRepositories, readCodeConsent, readSession, SESSION_COOKIE } from "@/shared/api";
import { BrandBar } from "@/widgets/brand-bar";
import {
  CONSENT_NOT_SAVED,
  CREATE_ERRORS,
  type ListProblem,
  listProblem,
  readCreateError,
  readCursor,
  readIntegration,
  retryPath,
} from "../model/selection";

export async function RepositorySelectionPage({
  params,
  searchParams,
}: {
  params: Promise<{ integrationId: string }>;
  searchParams: Promise<{ cursor?: string | string[]; error?: string | string[]; consent?: string | string[] }>;
}) {
  const integrationId = readIntegration((await params).integrationId);
  const query = await searchParams;
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  const session = await readSession(token);
  const here = integrationId === null ? "/connect/github" : `/connect/github/${integrationId}`;
  const cursor = readCursor(query.cursor);
  const consentRefused = query.error === CONSENT_NOT_SAVED.code;
  // Retry the page that failed, not the first page, and keep the refused consent on it.
  const retry = retryPath(here, cursor, consentRefused);

  if (session.kind !== "signed-in" || token === undefined || integrationId === null) {
    const problem =
      session.kind === "signed-out"
        ? listProblem({ kind: "signed-out" })
        : session.kind === "unavailable"
          ? listProblem({ kind: "unavailable" })
          : listProblem({ kind: "forbidden" });
    return <Problem {...problem} retry={retry} consentRefused={consentRefused} />;
  }

  // Runs alongside the list and never rejects; a slow or failed read only disables the boxes.
  const consent = readCodeConsent(token);
  const page = await listRepositories(token, integrationId, cursor);
  if (page.kind !== "ok") {
    return <Problem {...listProblem(page)} retry={retry} consentRefused={consentRefused} />;
  }

  const createError = readCreateError(query.error);
  const selectable = page.repositories.filter((r) => !r.private);
  return (
    <>
      <BrandBar>
        <span className="who">{session.login ?? "로그인됨"}</span>
      </BrandBar>
      <main>
        <h1>학습할 저장소 고르기</h1>
        {createError === null ? null : (
          <p role="alert" className="problem">
            <strong>프로젝트를 만들지 못했습니다</strong> {CREATE_ERRORS[createError]}{" "}
            {createError === "forbidden" || createError === "not-found" ? (
              <Link href="/connect/github">GitHub 연결 다시 확인하기</Link>
            ) : null}
          </p>
        )}
        {consentRefused ? <ConsentRefusal /> : null}
        {query.consent === "saved" ? (
          <Suspense fallback={null}>
            <ConsentSaved read={consent} />
          </Suspense>
        ) : null}
        {page.stale ? (
          <p role="status">
            목록이 최신이 아닐 수 있습니다. 고른 저장소에 지금도 접근할 수 있는지는 프로젝트를 만들 때 서버가 판단합니다.
          </p>
        ) : null}
        {page.complete ? null : (
          <p role="status">
            GitHub에서 저장소 일부만 불러왔습니다. 찾는 저장소가 없으면 잠시 뒤 다시 확인해 주세요.
          </p>
        )}
        {page.repositories.length === 0 && page.next !== null ? (
          <p>이 페이지에는 고를 수 있는 저장소가 없습니다. 다음 저장소를 확인해 주세요.</p>
        ) : null}
        {page.repositories.length === 0 && page.next === null ? (
          <>
            <p>
              이 연결로 고를 수 있는 저장소가 없습니다. GitHub 설치에서 저장소를 고르지 않았거나
              조직 관리자 승인을 기다리는 중일 수 있습니다.
            </p>
            <p>
              <Link href="/connect/github">GitHub 연결 화면으로</Link>
            </p>
          </>
        ) : null}
        {page.repositories.length === 0 ? null : (
          <form action={createProjectAction} className="choices">
            <input type="hidden" name="integration" value={integrationId} />
            <fieldset>
              <legend>저장소</legend>
              {page.repositories.map((repo) => (
                <label key={repo.id} className="choice">
                  <input
                    type="radio"
                    name="repository"
                    value={`${String(repo.id)}:${repo.defaultBranch}`}
                    required
                    disabled={repo.private}
                  />
                  <span>
                    <span className="choice-name">{repo.name}</span>
                    <span className="choice-meta">
                      {repo.private
                        ? "비공개 · 아직 연결할 수 없습니다"
                        : `공개 · 기본 브랜치 ${repo.defaultBranch}`}
                    </span>
                  </span>
                </label>
              ))}
            </fieldset>
            <label className="field">
              <span>다른 브랜치 (비워 두면 기본 브랜치)</span>
              <input name="branch" type="text" maxLength={255} autoComplete="off" spellCheck={false} />
            </label>
            <Suspense fallback={<TransferNotice read={null} />}>
              <ConsentNotice read={consent} />
            </Suspense>
            {selectable.length === 0 ? (
              <p>공개 저장소가 없어 지금은 프로젝트를 만들 수 없습니다.</p>
            ) : (
              <div className="action">
                <SubmitButton />
              </div>
            )}
          </form>
        )}
        {page.next === null ? null : (
          // Outside the form so an empty page with a continuation still offers it.
          <p>
            <Link href={`${here}?cursor=${encodeURIComponent(page.next)}`}>다음 저장소 보기</Link>
          </p>
        )}
        <p className="note">
          비공개 저장소는 데이터 보관·전송 승인 전이라 아직 연결할 수 없습니다. 프로젝트를 만들어도
          분석은 바로 시작되지 않으며, GitHub 설치는 AI로 코드를 보내는 데 동의한 것이 아닙니다.
        </p>
      </main>
    </>
  );
}

/** Streamed on its own so a slow consent read never holds back the repository form. */
async function ConsentNotice({ read }: { read: Promise<CodeConsentRead> }) {
  return <TransferNotice read={await read} />;
}

/** The query only asks for the line; the state read from the API decides whether it is true. */
async function ConsentSaved({ read }: { read: Promise<CodeConsentRead> }) {
  const state = await read;
  return state.kind === "ok" && state.consent.granted ? (
    <p role="status">
      프로젝트보다 먼저 저장한 외부 AI 전송 동의는 그대로 남아 있습니다.{" "}
      <Link href="/settings">설정</Link>에서 철회할 수 있습니다.
    </p>
  ) : null;
}

function ConsentRefusal() {
  return (
    <p role="alert" className="problem">
      <strong>{CONSENT_NOT_SAVED.title}</strong> {CONSENT_NOT_SAVED.body}
    </p>
  );
}

function Problem({
  title,
  body,
  next,
  retry,
  consentRefused,
}: ListProblem & { retry: string; consentRefused: boolean }) {
  return (
    <>
      <BrandBar />
      <main>
        <h1>{title}</h1>
        <p role="alert" className="problem">
          <strong>오류</strong> {body}
        </p>
        {consentRefused ? <ConsentRefusal /> : null}
        <p className="action">
          {next === "sign-in" ? <SignInButton /> : null}
          {next === "reconnect" ? (
            <Link className="button" href="/connect/github">
              GitHub 연결 화면으로
            </Link>
          ) : null}
          {next === "retry" ? (
            // A plain anchor on purpose: a full reload asks the API again.
            <a className="button" href={retry}>
              다시 시도
            </a>
          ) : null}
        </p>
      </main>
    </>
  );
}
