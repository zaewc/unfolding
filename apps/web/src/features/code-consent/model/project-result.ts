import type { ProjectConsentWrite } from "@/shared/api";

/** What the project consent page says after a submit. Never the state itself. */
export type ProjectConsentResult =
  | "granted"
  | "withdrawn"
  | "unchecked"
  | "user-consent"
  | "no-access"
  | "unknown";

export function projectConsentPath(projectId: string, result: ProjectConsentResult | null = null): string {
  const base = `/projects/${projectId}/consent`;
  return result === null ? base : `${base}?result=${result}`;
}

export function afterProjectWrite(
  projectId: string,
  action: "grant" | "withdraw",
  outcome: ProjectConsentWrite,
): string {
  switch (outcome) {
    case "saved":
      return projectConsentPath(projectId, action === "grant" ? "granted" : "withdrawn");
    case "user-consent":
    case "no-access":
    case "unknown":
      // A withdrawal needs neither, so a refusal there has no reason worth showing.
      return projectConsentPath(projectId, action === "grant" ? outcome : "unknown");
    case "signed-out":
    case "not-found":
    case "deleting":
      // The page reads the project again and says which one it is.
      return projectConsentPath(projectId);
  }
}
