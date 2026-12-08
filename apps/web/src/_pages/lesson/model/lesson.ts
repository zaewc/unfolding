import type { LessonStateKind } from "@/widgets/lesson-state";
import type { PracticeView, QuestionResult } from "./question";

// [제안] View shape pending the HTTP contract. Mirrors crates/domain/src/learning:
// lesson.rs (Step, Section, Lesson, LessonDraft.snapshot_sha/version) and mastery.rs (Stage,
// needs_reverification). `title` and `version` as a per-lesson id are guesses.
export type LessonStep = "discover" | "understand" | "practice" | "apply" | "review";
export type ProgressStage = "not_started" | "learning" | "practiced" | "verified";

export interface LessonView {
  readonly title: string;
  readonly version: string;
  readonly snapshotSha: string;
  readonly minutes: number;
  readonly sections: readonly { readonly step: LessonStep; readonly body: string; readonly references: readonly string[] }[];
  readonly progress: { readonly stage: ProgressStage; readonly needsReverification: boolean };
  // Guessed: #55 questions shown in the Practice step and their server results by question id.
  readonly practice?: PracticeView & { readonly results?: Readonly<Record<string, QuestionResult>> };
}

export type LessonResult =
  | { readonly kind: "ready"; readonly lesson: LessonView }
  | { readonly kind: Exclude<LessonStateKind, "loading"> };

export function readLesson(): Promise<LessonResult> {
  return Promise.resolve({ kind: "not-connected" });
}

export const STEP_ORDER: readonly LessonStep[] = ["discover", "understand", "practice", "apply", "review"];

export interface CodeReference { readonly path: string; readonly start: number; readonly end: number }

// Same rule as parse_reference in lesson.rs: `path:start-end`, digits only, 1-based, inclusive.
export function parseReference(reference: string): CodeReference | null {
  const match = /^(.+):(\d+)-(\d+)$/.exec(reference);
  if (!match) {return null;}
  const start = Number(match[2]);
  const end = Number(match[3]);
  return start >= 1 && start <= end ? { path: match[1], start, end } : null;
}

// The five steps in order with parsed references, or null when the lesson does not match the
// published shape. The caller then shows `partial` instead of guessing missing steps or code.
export function lessonSteps(lesson: LessonView) {
  if (lesson.sections.length !== STEP_ORDER.length) {return null;}
  const steps = [];
  for (const [index, section] of lesson.sections.entries()) {
    const references = section.references.map(parseReference);
    if (section.step !== STEP_ORDER[index] || !section.body.trim() || references.includes(null)) {return null;}
    steps.push({ step: section.step, body: section.body, references: references as CodeReference[] });
  }
  return steps;
}

const CONTEXT_KEYS = ["snapshot", "focus", "sel", "trail", "exp", "kind", "ev", "scale", "trace", "dir"] as const;

export function lessonReturn(projectId: string, from: string | string[] | undefined): string {
  const fallback = `/projects/${encodeURIComponent(projectId)}`;
  const first = Array.isArray(from) ? from[0] : from;
  if (!first?.startsWith("/") || first.startsWith("//") || !URL.canParse(first, "https://unfolding.invalid")) {
    return fallback;
  }
  const url = new URL(first, "https://unfolding.invalid");
  const featurePrefix = `${fallback}/features/`;
  const featureId = url.pathname.startsWith(featurePrefix) ? url.pathname.slice(featurePrefix.length) : "";
  if (url.origin !== "https://unfolding.invalid" || (url.pathname !== fallback && !/^[A-Za-z0-9_-]+$/.test(featureId))) {
    return fallback;
  }
  const context = new URLSearchParams();
  for (const key of CONTEXT_KEYS) {
    const value = url.searchParams.get(key);
    if (value !== null) {context.set(key, value);}
  }
  // A feature detail may carry its own overview return; keep it one level deep so returns cannot nest.
  const nestedFrom = url.searchParams.get("from");
  if (featureId && nestedFrom) {
    const nested = lessonReturn(projectId, nestedFrom);
    if (new URL(nested, "https://unfolding.invalid").pathname === fallback) {context.set("from", nested);}
  }
  // Preserve D4 hints, not authorization or verified IDs; the destination validates before restoring.
  const query = context.toString();
  return query ? `${url.pathname}?${query}` : url.pathname;
}
