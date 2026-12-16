import { cache } from "react";
import { apiOrigin, cookieHeader, isSessionToken, isUuid } from "@/shared/api";
import { fetchProjects, type ProjectList } from "./list.ts";
import { fetchProject, type ProjectAccess } from "./project.ts";

// Synthetic M1 development only: #287 follow-ups gate real user data, and nothing here turns it on.
// cache() lets the /projects layout and the page share one API call per request.
export const readProject = cache((token: string | undefined, projectId: string): Promise<ProjectAccess> => {
  if (!isSessionToken(token)) {
    return Promise.resolve({ kind: "signed-out" });
  }
  return isUuid(projectId)
    ? fetchProject(`${apiOrigin()}/projects/${projectId}`, cookieHeader(token), projectId)
    : Promise.resolve({ kind: "not-found" });
});

/** The signed-in user's Projects for the Dashboard (#59). */
export const readProjects = cache((token: string | undefined): Promise<ProjectList> =>
  isSessionToken(token)
    ? fetchProjects(`${apiOrigin()}/projects`, cookieHeader(token))
    : Promise.resolve({ kind: "signed-out" }),
);
