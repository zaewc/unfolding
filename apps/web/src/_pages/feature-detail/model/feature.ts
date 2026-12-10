import type { FeatureDetailStateKind } from "@/widgets/feature-detail-state";
import type { FeatureFlow } from "./flow";

// 400 and 404 (unknown, foreign, insufficient or never-analyzed feature) are one `not-found` state.
export type FeatureResult =
  | { readonly kind: Exclude<FeatureDetailStateKind, "loading"> }
  | { readonly kind: "ready"; readonly flow: FeatureFlow };

export function readFeatureDetail(): Promise<FeatureResult> {
  return Promise.resolve({ kind: "not-connected" });
}

const CONTEXT_KEYS = ["snapshot", "focus", "sel", "trail", "exp", "kind", "ev", "scale", "trace", "dir"] as const;

export function featureReturn(projectId: string, from: string | string[] | undefined): string {
  const fallback = `/projects/${encodeURIComponent(projectId)}`;
  const first = Array.isArray(from) ? from[0] : from;
  if (!first?.startsWith("/") || first.startsWith("//") || !URL.canParse(first, "https://unfolding.invalid")) {
    return fallback;
  }
  const url = new URL(first, "https://unfolding.invalid");
  const lessonPrefix = `${fallback}/lesson/`;
  const lessonId = url.pathname.startsWith(lessonPrefix) ? url.pathname.slice(lessonPrefix.length) : "";
  if (url.origin !== "https://unfolding.invalid" || (url.pathname !== fallback && !/^[A-Za-z0-9_-]+$/.test(lessonId))) {
    return fallback;
  }
  const context = new URLSearchParams();
  for (const key of CONTEXT_KEYS) {
    const value = url.searchParams.get(key);
    if (value !== null) {context.set(key, value);}
  }
  const nestedFrom = url.searchParams.get("from");
  if (lessonId && nestedFrom?.startsWith("/") && !nestedFrom.startsWith("//") && URL.canParse(nestedFrom, "https://unfolding.invalid")) {
    const nested = new URL(nestedFrom, "https://unfolding.invalid");
    if (nested.origin === "https://unfolding.invalid" && nested.pathname === fallback) {
      nested.searchParams.delete("from");
      context.set("from", featureReturn(projectId, `${nested.pathname}${nested.search}`));
    }
  }
  const query = context.toString();
  return query ? `${url.pathname}?${query}` : url.pathname;
}
