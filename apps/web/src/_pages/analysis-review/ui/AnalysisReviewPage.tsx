import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { AnalysisReview } from "@/widgets/analysis-review";
import { readAnalysisReview } from "../model/review";

export async function AnalysisReviewPage({ params }: { params: Promise<{ projectId: string }> }) {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <AnalysisReview screen={{ kind: "error" }} />;
    case "signed-in": break;
  }
  const { projectId } = await params;
  return <AnalysisReview screen={await readAnalysisReview(projectId)} />;
}
