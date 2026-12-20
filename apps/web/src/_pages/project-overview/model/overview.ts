import type { OverviewStateKind } from "@/widgets/project-overview-state";
import type { ProjectAccess } from "@/entities/project";
import { fetchAtlas, type AtlasRead } from "./atlas.ts";
import { fetchLearningPaths, type PathsRead, type ReadFailure } from "./paths.ts";
import type { ProjectOverviewView } from "./view";

export type OverviewResult =
  | { readonly kind: Exclude<OverviewStateKind, "loading"> | "signed-out" }
  | { readonly kind: "ready"; readonly view: ProjectOverviewView };

/** The active Project from #287 (entities/project). */
export interface ProjectAccessed { readonly branch: string; readonly generation: number }

// [확인] contracts/project-overview.md: the web uses this fixed label while display_name is null.
export const UNNAMED = "프로젝트";

/**
 * Joins the #287 Project, the overview and the learning paths. Returns null when they are not the
 * same published snapshot (project_id is checked by each reader): the caller reads again instead
 * of merging. An access failure wins over a mismatch; the overview's comes first.
 */
export function toOverview(project: ProjectAccessed, projectId: string, atlas: AtlasRead, paths: PathsRead): OverviewResult | null {
  const fail = (r: ReadFailure): OverviewResult => ({ kind: r.kind === "unavailable" ? "error" : r.kind });
  if (atlas.kind !== "ready" && atlas.kind !== "empty") {
    return fail(atlas);
  }
  if (paths.kind !== "ready" && paths.kind !== "empty") {
    return fail(paths);
  }
  if (atlas.kind === "empty" || paths.kind === "empty") {
    return atlas.kind === paths.kind && atlas.generation === project.generation && paths.generation === project.generation ? { kind: "empty" } : null;
  }
  if (
    atlas.generation !== project.generation || paths.generation !== project.generation ||
    atlas.snapshotId !== paths.snapshotId || atlas.targetSha.toLowerCase() !== paths.targetSha.toLowerCase()
  ) {
    return null;
  }
  return {
    kind: "ready",
    view: {
      project: { id: projectId, name: atlas.name ?? UNNAMED, branch: project.branch, snapshotId: atlas.snapshotId, targetSha: atlas.targetSha },
      coverage: atlas.coverage,
      nodes: atlas.nodes,
      edges: atlas.edges,
      paths: paths.paths,
      completed: paths.completed,
    },
  };
}

/**
 * Overview and paths are read together under `base` (…/projects/{id}). If they are not one
 * published snapshot, read the Project and both again once (its generation may have moved),
 * then give up with the error state (it asks to retry) rather than merge two snapshots.
 */
export async function readOverview(
  base: string, cookie: string, projectId: string, first: ProjectAccessed, reread: () => Promise<ProjectAccess>,
): Promise<OverviewResult> {
  let project = first;
  for (let attempt = 0; attempt < 2; attempt++) {
    if (attempt > 0) {
      const access = await reread();
      if (access.kind !== "active") {
        return { kind: access.kind === "unavailable" ? "error" : access.kind };
      }
      project = access;
    }
    const [atlas, paths] = await Promise.all([
      fetchAtlas(`${base}/overview`, cookie, projectId),
      fetchLearningPaths(`${base}/learning-paths`, cookie, projectId),
    ]);
    const result = toOverview(project, projectId, atlas, paths);
    if (result) {
      return result;
    }
  }
  return { kind: "error" };
}
