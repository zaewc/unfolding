import type { AnalysisScreen } from "@/entities/analysis-run";

/** The analysis job API is not connected yet; never fabricate a run. */
export function readAnalysisRun(): Promise<Exclude<AnalysisScreen, { kind: "loading" }>> {
  return Promise.resolve({ kind: "not-connected" });
}
