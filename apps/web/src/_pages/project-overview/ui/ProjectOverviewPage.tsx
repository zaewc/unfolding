import type { Metadata } from "next";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { readProjectOverview } from "../model/overview";
import { OverviewState } from "@/widgets/project-overview-state";
import { OverviewContent } from "./OverviewContent";

const CONTEXT_KEYS = ["snapshot", "focus", "sel", "trail", "exp", "kind", "ev", "scale", "trace", "dir", "from"] as const;

// Static on purpose: route params and project data are untrusted and stay out of the title.
export const metadata: Metadata = { title: "프로젝트 지식 지도 · unfolding" };

export async function ProjectOverviewPage({ searchParams }: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <OverviewState state="error" />;
    case "signed-in": break;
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
  const result = await readProjectOverview();
  return result.kind === "ready" ? <OverviewContent view={result.view} context={context} /> : <OverviewState state={result.kind} />;
}
