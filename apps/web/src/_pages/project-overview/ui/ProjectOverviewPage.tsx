import type { Metadata } from "next";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readProject } from "@/entities/project";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { readProjectOverview } from "../model/read";
import { OverviewState } from "@/widgets/project-overview-state";
import { OverviewContent } from "./OverviewContent";

const CONTEXT_KEYS = ["snapshot", "focus", "sel", "trail", "exp", "kind", "ev", "scale", "trace", "dir", "from"] as const;

// Static on purpose: route params and project data are untrusted and stay out of the title.
export const metadata: Metadata = { title: "프로젝트 지식 지도 · unfolding" };

export async function ProjectOverviewPage({ params, searchParams }: {
  params: Promise<{ projectId: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const jar = await cookies();
  const token = jar.get(SESSION_COOKIE)?.value;
  const session = await readSession(token);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <OverviewState state="error" />;
    case "signed-in": break;
  }
  const { projectId } = await params;
  const access = await readProject(token, projectId);
  switch (access.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <OverviewState state="error" />;
    case "not-found":
    case "revoked":
    case "deleting": return <OverviewState state={access.kind} />;
    case "active": break;
  }
  const raw = await searchParams;
  const context = new URLSearchParams();
  for (const key of CONTEXT_KEYS) {
    const value = raw[key];
    const first = Array.isArray(value) ? value[0] : value;
    if (first !== undefined) {
      context.set(key, first);
    }
  }
  // D4 context stays in the URL; no restore, redirect or ID claim before authorized data exists.
  if (!token) { redirect("/"); }
  const result = await readProjectOverview(token, projectId, access);
  if (result.kind === "signed-out") { redirect("/"); }
  return result.kind === "ready" ? <OverviewContent view={result.view} context={context} /> : <OverviewState state={result.kind} />;
}
