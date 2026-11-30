import { logout } from "../model/logout";

export function LogoutForm() {
  return (
    <form action={logout}>
      <button className="button" type="submit">
        로그아웃
      </button>
    </form>
  );
}
