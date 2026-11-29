import Link from "next/link";
import type { ReactNode } from "react";
import { apiOrigin } from "../lib/api";
import { logout } from "./actions";

function BrandBar({ children }: { children?: ReactNode }) {
  return (
    <header className="brandbar">
      <div className="brandbar-inner">
        <Link className="brand" href="/">
          <picture>
            <source media="(prefers-color-scheme: dark)" srcSet="/logo-wordmark.png" />
            <img src="/logo-wordmark-dark.png" width={136} height={30} alt="unfolding" />
          </picture>
        </Link>
        {children}
      </div>
    </header>
  );
}

export type LoginFailure = "cancelled" | "invalid" | "rejected" | "unavailable" | null;

const LOGIN_FAILURES: Record<Exclude<LoginFailure, null>, string> = {
  cancelled: "GitHub에서 승인하지 않아 로그인하지 않았습니다. 준비되면 다시 로그인해 주세요.",
  invalid:
    "로그인 요청을 확인하지 못했습니다. 로그인 창을 오래 열어 두었거나 주소가 바뀌었을 수 있습니다. 처음부터 다시 로그인해 주세요.",
  rejected: "GitHub가 로그인 승인을 받아들이지 않았습니다. 다시 로그인해 주세요.",
  unavailable:
    "로그인을 마치지 못했습니다. GitHub 또는 서버가 응답하지 않았습니다. 잠시 뒤 다시 시도해 주세요.",
};

export function SignIn({ failure = null }: { failure?: LoginFailure }) {
  return (
    <>
      <BrandBar />
      <main>
        <h1>GitHub로 로그인</h1>
        {failure ? (
          <p role="alert" className="problem">
            <strong>로그인하지 못했습니다</strong> {LOGIN_FAILURES[failure]}
          </p>
        ) : null}
        <p>
          연결한 저장소의 코드를 근거로 학습하는 환경을 준비하고 있습니다. 저장소 연결과 학습
          기능은 아직 사용할 수 없습니다.
        </p>
        <p className="action">
          <a className="button primary" href={`${apiOrigin()}/auth/github/login`}>
            GitHub로 로그인
          </a>
        </p>
        <p className="note">
          로그인에는 GitHub 계정의 숫자 ID와 사용자 이름만 사용하고 GitHub 토큰은 저장하지
          않습니다.
        </p>
      </main>
    </>
  );
}

export function Unavailable() {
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
          {/* A plain anchor on purpose: a full reload guarantees the session is re-read from
            the API; a client-side navigation to the same route might reuse the router cache. */}
        {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
        <a className="button" href="/">
            다시 시도
          </a>
        </p>
      </main>
    </>
  );
}

export type Notice = "logout-failed" | "logout-refused" | null;

const NOTICES: Record<Exclude<Notice, null>, string> = {
  "logout-failed":
    "로그아웃하지 못했습니다. 로그인 상태는 그대로입니다. 잠시 뒤 다시 시도해 주세요.",
  "logout-refused":
    "로그아웃 요청이 거부되었습니다. 로그인 상태는 그대로이며 다시 시도해도 해결되지 않습니다.",
};

export function Dashboard({ login, notice }: { login: string | null; notice: Notice }) {
  return (
    <>
      <BrandBar>
        <div className="account">
          <span className="who">{login ?? "로그인됨"}</span>
          <form action={logout}>
            <button className="button" type="submit">
              로그아웃
            </button>
          </form>
        </div>
      </BrandBar>
      <main>
        {notice ? (
          <p role="alert" className="problem">
            <strong>오류</strong> {NOTICES[notice]}
          </p>
        ) : null}
        <h1>연결된 프로젝트가 없습니다</h1>
        <p>저장소 연결은 준비 중입니다.</p>
      </main>
    </>
  );
}
