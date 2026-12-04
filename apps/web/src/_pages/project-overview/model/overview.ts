import type { OverviewStateKind } from "@/widgets/project-overview-state";
import type { ProjectOverviewView } from "./view";

export type OverviewResult =
  | { readonly kind: Exclude<OverviewStateKind, "loading"> }
  | { readonly kind: "ready"; readonly view: ProjectOverviewView };

// No data source until the HTTP API exists: never a fetch or fixture here.
export function readProjectOverview(): Promise<OverviewResult> {
  return Promise.resolve({ kind: "not-connected" });
}
