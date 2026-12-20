import { fetchProject } from "@/entities/project";
import { apiOrigin, cookieHeader, isUuid } from "@/shared/api";
import { readOverview, type OverviewResult, type ProjectAccessed } from "./overview";

/** The page reads the Project (readProject) first; the UUID check keeps the URL safe on its own. */
export async function readProjectOverview(token: string, projectId: string, project: ProjectAccessed): Promise<OverviewResult> {
  if (!isUuid(projectId)) {
    return { kind: "not-found" };
  }
  const base = `${apiOrigin()}/projects/${projectId}`;
  const cookie = cookieHeader(token);
  // A retry re-reads the Project uncached: readProject's per-request cache would repeat the old generation.
  return readOverview(base, cookie, projectId, project, () => fetchProject(base, cookie, projectId));
}
