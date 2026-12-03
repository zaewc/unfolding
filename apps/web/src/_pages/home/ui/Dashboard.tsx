import Link from "next/link";
import { LogoutForm } from "@/features/logout";
import { BrandBar } from "@/widgets/brand-bar";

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
          <LogoutForm />
        </div>
      </BrandBar>
      <main>
        {notice ? (
          <p role="alert" className="problem">
            <strong>오류</strong> {NOTICES[notice]}
          </p>
        ) : null}
        <h1>연결된 프로젝트가 없습니다</h1>
        <p>GitHub 저장소 연결은 준비 중이며, 서버가 준비되지 않았다면 시작하지 못했다는 안내가 나옵니다.</p>
        <p className="action">
          <Link className="button primary" href="/connect/github">
            GitHub 연결
          </Link>
        </p>
      </main>
    </>
  );
}
