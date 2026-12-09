import { apiOrigin, cookieHeader, isSessionToken, isUuid } from "@/shared/api";
import { fetchProject, type ProjectAccess } from "./project.ts";

// Synthetic M1 development only: #287 follow-ups gate real user data, and nothing here turns it on.
export function readProject(token: string | undefined, projectId: string): Promise<ProjectAccess> {
  if (!isSessionToken(token)) {
    return Promise.resolve({ kind: "signed-out" });
  }
  return isUuid(projectId)
    ? fetchProject(`${apiOrigin()}/projects/${projectId}`, cookieHeader(token), projectId)
    : Promise.resolve({ kind: "not-found" });
}
