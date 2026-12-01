import type { OverviewStateKind } from "@/widgets/project-overview-state";

export interface OverviewResult { readonly kind: Exclude<OverviewStateKind, "loading"> }

export function readProjectOverview(): Promise<OverviewResult> {
  return Promise.resolve({ kind: "not-connected" });
}
