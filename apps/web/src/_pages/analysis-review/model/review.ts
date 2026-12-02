import type { ReviewScreen } from "@/entities/analysis-review";

/**
 * The analysis result and override store are not connected yet; never fabricate candidates.
 * When wiring a source, check project membership for `projectId` before reading anything.
 */
export function readAnalysisReview(projectId: string): Promise<Exclude<ReviewScreen, { kind: "loading" }>> {
  if (projectId.trim() === "") {
    return Promise.resolve({ kind: "error" });
  }
  return Promise.resolve({ kind: "not-connected" });
}
