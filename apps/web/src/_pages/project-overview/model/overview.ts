import type { OverviewStateKind } from "@/widgets/project-overview-state";
import type { PathsRead } from "./paths";
import type { ProjectOverviewView } from "./view";

export type OverviewResult =
  | { readonly kind: Exclude<OverviewStateKind, "loading"> | "signed-out" }
  | { readonly kind: "ready"; readonly view: ProjectOverviewView };

/**
 * Learning-path read mapped to the overview states. A successful read stays not-connected:
 * the view also needs Atlas nodes, coverage and display names, which wait for #476.
 */
export function toOverview(read: PathsRead): OverviewResult {
  switch (read.kind) {
    case "ready": return { kind: "not-connected" };
    case "unavailable": return { kind: "error" };
    default: return { kind: read.kind };
  }
}
