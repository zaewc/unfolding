import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { isSessionToken, readSession, SESSION_COOKIE } from "@/shared/api";
import { AnalysisReview } from "@/widgets/analysis-review";
import { decide } from "../model/decide";
import { readAnalysisReview } from "../model/review";

export async function AnalysisReviewPage({ params }: { params: Promise<{ projectId: string }> }) {
  const jar = await cookies();
  const token = jar.get(SESSION_COOKIE)?.value;
  const session = await readSession(token);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <AnalysisReview screen={{ kind: "error" }} />;
    case "signed-in": break;
  }
  if (!isSessionToken(token)) {
    redirect("/");
  }
  const { projectId } = await params;
  const screen = await readAnalysisReview(projectId, token);
  if (screen.kind === "signed-out") {
    redirect("/");
  }
  return <AnalysisReview screen={screen} onCommand={decide.bind(null, projectId)} />;
}
