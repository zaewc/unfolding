import { SignInButton } from "@/features/sign-in";
import { BrandBar } from "@/widgets/brand-bar";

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
          <SignInButton />
        </p>
        <p className="note">
          로그인에는 GitHub 계정의 숫자 ID와 사용자 이름만 사용하고 GitHub 토큰은 저장하지
          않습니다.
        </p>
      </main>
    </>
  );
}
