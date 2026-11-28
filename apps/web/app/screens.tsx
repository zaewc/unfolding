import { apiOrigin } from "../lib/api";
import { logout } from "./actions";

export function SignIn() {
  return (
    <main>
      <p className="wordmark">unfolding</p>
      <h1>GitHub로 로그인</h1>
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
  );
}

export function Unavailable() {
  return (
    <main>
      <p className="wordmark">unfolding</p>
      <h1>로그인 서버에 연결할 수 없습니다</h1>
      <p role="alert" className="problem">
        <strong>오류</strong> 서버가 응답하지 않아 로그인 상태를 확인하지 못했습니다. 잠시 뒤
        다시 시도해 주세요.
      </p>
      <p className="action">
        <a className="button" href="/">
          다시 시도
        </a>
      </p>
    </main>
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
      <header className="bar">
        <span className="wordmark">unfolding</span>
        <div className="account">
          <span className="who">{login ?? "로그인됨"}</span>
          <form action={logout}>
            <button className="button" type="submit">
              로그아웃
            </button>
          </form>
        </div>
      </header>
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
