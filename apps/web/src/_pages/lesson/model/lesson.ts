import type { LessonStateKind } from "@/widgets/lesson-state";

export interface LessonResult { readonly kind: Exclude<LessonStateKind, "loading"> }

export function readLesson(): Promise<LessonResult> {
  return Promise.resolve({ kind: "not-connected" });
}

const CONTEXT_KEYS = ["snapshot", "focus", "sel", "trail", "exp", "kind", "ev", "scale", "trace", "dir"] as const;

export function lessonReturn(projectId: string, from: string | string[] | undefined): string {
  const fallback = `/projects/${encodeURIComponent(projectId)}`;
  const first = Array.isArray(from) ? from[0] : from;
  if (!first?.startsWith("/") || first.startsWith("//") || !URL.canParse(first, "https://unfolding.invalid")) {
    return fallback;
  }
  const url = new URL(first, "https://unfolding.invalid");
  if (url.origin !== "https://unfolding.invalid" || url.pathname !== fallback) {
    return fallback;
  }
  const context = new URLSearchParams();
  for (const key of CONTEXT_KEYS) {
    const value = url.searchParams.get(key);
    if (value !== null) {context.set(key, value);}
  }
  // Preserve D4 hints, not authorization or verified IDs; the overview validates before restoring.
  const query = context.toString();
  return query ? `${fallback}?${query}` : fallback;
}
