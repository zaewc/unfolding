import type { Metadata } from "next";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { LessonState } from "@/widgets/lesson-state";
import { lessonReturn, lessonSteps, readLesson } from "../model/lesson";
import { LessonContent } from "./LessonContent";

// Static on purpose: route params and project data are untrusted and stay out of the title.
export const metadata: Metadata = { title: "레슨 · unfolding" };

export async function LessonPage({ params, searchParams }: {
  params: Promise<{ projectId: string; lessonId: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  const { projectId } = await params;
  const raw = await searchParams;
  const back = lessonReturn(projectId, raw.from);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <LessonState state="error" back={back} />;
    case "signed-in": break;
  }
  const result = await readLesson();
  if (result.kind !== "ready") {return <LessonState state={result.kind} back={back} />;}
  const steps = lessonSteps(result.lesson);
  return steps ? <LessonContent lesson={result.lesson} steps={steps} back={back} /> : <LessonState state="partial" back={back} />;
}
