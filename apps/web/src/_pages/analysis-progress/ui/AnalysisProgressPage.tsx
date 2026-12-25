import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readProject } from "@/entities/project";
import { apiOrigin, cookieHeader, isSessionToken, SESSION_COOKIE } from "@/shared/api";
import { AnalysisProgress } from "@/widgets/analysis-progress";
import { type AnalysisRead, fetchAnalysis } from "../model/analysis";

async function read(token: string, projectId: string): Promise<AnalysisRead> {
  // The Project answers why it cannot be shown, and holds the branch.
  const project = await readProject(token, projectId);
  switch (project.kind) {
    case "active":
      return fetchAnalysis(`${apiOrigin()}/projects/${projectId}/analysis`, cookieHeader(token), projectId, project.branch);
    case "unavailable": return { kind: "error" };
    default: return { kind: project.kind };
  }
}

export async function AnalysisProgressPage({ params }: { params: Promise<{ projectId: string }> }) {
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!isSessionToken(token)) {
    redirect("/");
  }
  const screen = await read(token, (await params).projectId);
  if (screen.kind === "signed-out") {
    redirect("/");
  }
  return <AnalysisProgress screen={screen} />;
}
