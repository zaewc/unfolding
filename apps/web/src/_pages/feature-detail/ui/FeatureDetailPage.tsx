import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { FeatureDetailState } from "@/widgets/feature-detail-state";
import { featureReturn, readFeatureDetail } from "../model/feature";

export async function FeatureDetailPage({ params, searchParams }: {
  params: Promise<{ projectId: string; featureId: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  const { projectId } = await params;
  const raw = await searchParams;
  const back = featureReturn(projectId, raw.from);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <FeatureDetailState state="error" back={back} />;
    case "signed-in": break;
  }
  const result = await readFeatureDetail();
  return <FeatureDetailState state={result.kind} back={back} />;
}
