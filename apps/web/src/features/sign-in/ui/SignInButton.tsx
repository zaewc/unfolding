import { apiOrigin } from "@/shared/api";

export function SignInButton() {
  return (
    <a className="button primary" href={`${apiOrigin()}/auth/github/login`}>
      GitHub로 로그인
    </a>
  );
}
