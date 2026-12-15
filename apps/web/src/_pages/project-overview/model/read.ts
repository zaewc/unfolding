import { apiOrigin, cookieHeader, isUuid } from "@/shared/api";
import { toOverview, type OverviewResult } from "./overview";
import { fetchLearningPaths } from "./paths";

/** The page reads the Project (readProject) first; the UUID check keeps the URL safe on its own. */
export async function readProjectOverview(token: string, projectId: string): Promise<OverviewResult> {
  if (!isUuid(projectId)) {
    return { kind: "not-found" };
  }
  return toOverview(await fetchLearningPaths(`${apiOrigin()}/projects/${projectId}/learning-paths`, cookieHeader(token), projectId));
}
