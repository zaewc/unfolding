import type { Metadata } from "next";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { FeatureDetailState } from "@/widgets/feature-detail-state";
import { featureReturn, readFeatureDetail } from "../model/feature";
import { isStep } from "../model/flow";
import { FlowTrace } from "./FlowTrace";

// Static on purpose: route params and project data are untrusted and stay out of the title.
export const metadata: Metadata = { title: "코드 흐름 · unfolding" };

export async function FeatureDetailPage({ params, searchParams }: {
  params: Promise<{ projectId: string; featureId: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  const { projectId, featureId } = await params;
  const raw = await searchParams;
  const back = featureReturn(projectId, raw.from);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <FeatureDetailState state="error" back={back} />;
    case "signed-in": break;
  }
  const result = await readFeatureDetail();
  if (result.kind !== "ready") {return <FeatureDetailState state={result.kind} back={back} />;}
  if (!result.flow.steps.some(isStep)) {return <FeatureDetailState state="empty" back={back} />;}
  const base = `/projects/${encodeURIComponent(projectId)}/features/${encodeURIComponent(featureId)}`;
  return <FlowTrace flow={result.flow} base={base} query={raw} back={back} lessonBase={`/projects/${encodeURIComponent(projectId)}/lesson/`} />;
}
