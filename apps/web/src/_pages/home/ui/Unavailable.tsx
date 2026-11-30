import { BrandBar } from "@/widgets/brand-bar";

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
