import { cookies } from "next/headers";
import { readSession, SESSION_COOKIE } from "../lib/api";
import { Dashboard, type LoginFailure, type Notice, SignIn, Unavailable } from "./screens";

function readNotice(value: string | string[] | undefined): Notice {
  return value === "logout-failed" || value === "logout-refused" ? value : null;
}

// Only the four cause codes the API sends; anything else is ignored.
function readLoginFailure(value: string | string[] | undefined): LoginFailure {
  return value === "cancelled" ||
    value === "invalid" ||
    value === "rejected" ||
    value === "unavailable"
    ? value
    : null;
}

export default async function Home({
  searchParams,
}: {
  searchParams: Promise<{ notice?: string | string[]; login?: string | string[] }>;
}) {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  switch (session.kind) {
    case "signed-in": {
      const { notice } = await searchParams;
      return <Dashboard login={session.login} notice={readNotice(notice)} />;
    }
    case "signed-out": {
      const { login } = await searchParams;
      return <SignIn failure={readLoginFailure(login)} />;
    }
    case "unavailable":
      return <Unavailable />;
  }
}
