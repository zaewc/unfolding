import { cookies } from "next/headers";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { readDashboard } from "../model/dashboard";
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
      const dashboard = await readDashboard();
      return <Dashboard login={session.login} notice={readNotice(notice)} state={dashboard.kind} />;
    }
    case "signed-out": {
      const { login } = await searchParams;
      return <SignIn failure={readLoginFailure(login)} />;
    }
    case "unavailable":
      return <Unavailable />;
  }
}
