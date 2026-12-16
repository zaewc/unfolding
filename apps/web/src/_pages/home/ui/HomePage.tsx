import { cookies } from "next/headers";
import { readProjects } from "@/entities/project";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { dashboardFromList } from "../model/dashboard";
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
  const token = jar.get(SESSION_COOKIE)?.value;
  const session = await readSession(token);
  switch (session.kind) {
    case "signed-in": {
      const { notice } = await searchParams;
      const dashboard = dashboardFromList(await readProjects(token));
      return <Dashboard login={session.login} notice={readNotice(notice)} dashboard={dashboard} />;
    }
    case "signed-out": {
      const { login } = await searchParams;
      return <SignIn failure={readLoginFailure(login)} />;
    }
    case "unavailable":
      return <Unavailable />;
  }
}
