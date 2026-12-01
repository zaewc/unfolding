import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { AnalysisProgress } from "@/widgets/analysis-progress";
import { readAnalysisRun } from "../model/analysis";

export async function AnalysisProgressPage() {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <AnalysisProgress screen={{ kind: "error" }} />;
    case "signed-in": break;
  }
  return <AnalysisProgress screen={await readAnalysisRun()} />;
}
