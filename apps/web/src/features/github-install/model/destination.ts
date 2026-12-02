import type { InstallStart } from "@/shared/api";

export const CONNECTION_PAGE = "/connect/github";

/** Where the browser goes after asking the API to start an install. */
export function destination(outcome: InstallStart | "no-session"): string {
  if (outcome === "no-session") {
    return CONNECTION_PAGE;
  }
  switch (outcome.kind) {
    case "redirect":
      return outcome.location;
    case "signed-out":
      return CONNECTION_PAGE;
    case "refused":
      return `${CONNECTION_PAGE}?result=refused`;
    case "unavailable":
      return `${CONNECTION_PAGE}?result=app-unavailable`;
  }
}
