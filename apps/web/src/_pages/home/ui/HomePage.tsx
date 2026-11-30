import { cookies } from "next/headers";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { readLoginFailure, readNotice } from "../model/search-params";
import { Dashboard } from "./Dashboard";
import { SignIn } from "./SignIn";
import { Unavailable } from "./Unavailable";

export async function HomePage({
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
