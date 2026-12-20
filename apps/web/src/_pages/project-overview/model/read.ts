import { apiOrigin, cookieHeader, isUuid } from "@/shared/api";
import { readOverview, type OverviewResult, type ProjectAccessed } from "./overview";

/** The page reads the Project (readProject) first; the UUID check keeps the URL safe on its own. */
export async function readProjectOverview(token: string, projectId: string, project: ProjectAccessed): Promise<OverviewResult> {
  return isUuid(projectId)
    ? readOverview(`${apiOrigin()}/projects/${projectId}`, cookieHeader(token), projectId, project)
    : { kind: "not-found" };
}
