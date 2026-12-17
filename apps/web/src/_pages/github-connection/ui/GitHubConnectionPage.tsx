import { cookies } from "next/headers";
import Link from "next/link";
import { redirect } from "next/navigation";
import { InstallForm } from "@/features/github-install";
import { SignInButton } from "@/features/sign-in";
import { apiOrigin, listIntegrations, readSession, SESSION_COOKIE } from "@/shared/api";
import { BrandBar } from "@/widgets/brand-bar";
import { canonicalPath, pathFor, readIntegration, readResult, viewFor } from "../model/result";

export async function GitHubConnectionPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const query = await searchParams;
  const canonical = canonicalPath(query);
  if (canonical !== null) {
    redirect(canonical);
  }
  const result = readResult(query.result);
  const integration = readIntegration(result, query.integration);
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);

  if (session.kind === "unavailable") {
    return (
      <>
        <BrandBar />
        <main>
          <h1>로그인 서버에 연결할 수 없습니다</h1>
          <p role="alert" className="problem">
            <strong>오류</strong> 서버가 응답하지 않아 로그인 상태를 확인하지 못했습니다. 잠시 뒤
            다시 시도해 주세요.
          </p>
          <p className="action">
            {/* A plain anchor on purpose: a full reload re-reads the session from the API. */}
            <a className="button" href={pathFor(result, integration)}>
              다시 시도
            </a>
          </p>
        </main>
      </>
    );
  }

  if (session.kind === "signed-out") {
    return (
      <>
        <BrandBar />
        <main>
          <h1>GitHub 저장소 연결</h1>
          <p>저장소를 연결하려면 먼저 로그인해야 합니다.</p>
          <p className="action">
            <SignInButton />
          </p>
        </main>
      </>
    );
  }

  // Without a result code this is a plain visit: show an existing connection instead of
  // asking to install again. The list is stored state; the repository page re-checks access.
  const connected =
    result === null ? await listIntegrations(jar.get(SESSION_COOKIE)?.value ?? "") : null;
  const existing =
    connected?.kind === "ok" ? connected.integrations.filter((i) => i.status !== "pending") : [];
  if (existing.length > 0) {
    return (
      <>
        <BrandBar>
          <span className="who">{session.login ?? "로그인됨"}</span>
        </BrandBar>
        <main>
          <h1>GitHub에 연결되어 있습니다</h1>
          <ul>
            {existing.map((item) => (
              <li key={item.id}>
                {item.accountType === "Organization" ? "조직" : "개인 계정"} ·{" "}
                {item.repositorySelection === "all" ? "모든 저장소" : "고른 저장소"}
                {item.status === "suspended" ? " · 일시 중지됨" : ""}{" "}
                <Link className="button primary" href={`/connect/github/${item.id}`}>
                  저장소 고르기
                </Link>
              </li>
            ))}
          </ul>
          <p className="note">
            이 목록은 저장된 연결 상태입니다. 저장소 목록을 불러올 때 서버가 GitHub 접근을 다시
            확인합니다. 새 계정이나 조직을 연결하려면 아래에서 GitHub App을 설치하세요.
          </p>
          <div className="action">
            <InstallForm label="다른 계정 연결" />
          </div>
          <p>
            <Link href="/">처음 화면으로</Link>
          </p>
        </main>
      </>
    );
  }

  const view = viewFor(result);
  return (
    <>
      <BrandBar>
        <span className="who">{session.login ?? "로그인됨"}</span>
      </BrandBar>
      <main>
        <h1>{view.title}</h1>
        {view.tone === "alert" ? (
          <p role="alert" className="problem">
            <strong>연결하지 못했습니다</strong> {view.body}
          </p>
        ) : (
          <p role="status">{view.body}</p>
        )}
        {integration === null ? null : (
          <p className="action">
            <Link className="button primary" href={`/connect/github/${integration}`}>
              저장소 고르기
            </Link>
          </p>
        )}
        {view.reconnect === undefined ? null : (
          <p className="action">
            {/* A plain anchor on purpose: the API redirects the browser to GitHub's authorization. */}
            <a className="button primary" href={`${apiOrigin()}/integrations/github/reconnect`}>
              {view.reconnect}
            </a>
          </p>
        )}
        {view.action === null ? null : (
          <div className="action">
            <InstallForm label={view.action} />
          </div>
        )}
        <p className="note">
          연결 과정에서 GitHub 토큰이나 설치 번호를 브라우저에 저장하지 않습니다. 비공개 저장소의
          코드 분석은 아직 승인 전이라 사용할 수 없습니다.
        </p>
        <p>
          <Link href="/">처음 화면으로</Link>
        </p>
      </main>
    </>
  );
}
