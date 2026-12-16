// GET /projects (#59, contracts/github-projects.md "내 Project 목록"). No runtime
// imports so node tests can load it; read.ts supplies the origin and cookie.
const TIMEOUT_MS = 5000;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

/** Only an available entry carries metadata; the API sends none for the others. */
export type ListedProject =
  | { readonly id: string; readonly access: "available"; readonly repositoryId: number; readonly branch: string }
  | { readonly id: string; readonly access: "blocked" | "deletion_pending" };

/** "missing" is a server without the route yet (404): not connected, never an empty list. */
export type ProjectList =
  | { readonly kind: "listed"; readonly projects: readonly ListedProject[]; readonly truncated: boolean }
  | { readonly kind: "signed-out" | "missing" | "unavailable" };

const isId = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v > 0;

function entry(value: unknown): ListedProject | null {
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const v = value as Record<string, unknown>;
  if (typeof v.project_id !== "string" || !UUID.test(v.project_id)) {
    return null;
  }
  if (v.access === "blocked" || v.access === "deletion_pending") {
    return { id: v.project_id, access: v.access };
  }
  return v.access === "available" && isId(v.repository_id) && typeof v.branch === "string" && v.branch !== ""
    ? { id: v.project_id, access: "available", repositoryId: v.repository_id, branch: v.branch }
    : null;
}

/** Any malformed entry rejects the whole body: a partial list would read as fewer Projects. */
export function parseProjectList(body: unknown): ProjectList {
  if (typeof body !== "object" || body === null) {
    return { kind: "unavailable" };
  }
  const v = body as Record<string, unknown>;
  if (!Array.isArray(v.projects) || typeof v.truncated !== "boolean") {
    return { kind: "unavailable" };
  }
  const projects = v.projects.map(entry);
  return projects.every((p) => p !== null)
    ? { kind: "listed", projects: projects as ListedProject[], truncated: v.truncated }
    : { kind: "unavailable" };
}

export async function fetchProjects(url: string, cookie: string): Promise<ProjectList> {
  try {
    const response = await fetch(url, {
      headers: { cookie },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    switch (response.status) {
      case 200:
        return parseProjectList(await response.json());
      case 401:
        return { kind: "signed-out" };
      case 404:
      case 405:
        return { kind: "missing" };
      default:
        return { kind: "unavailable" };
    }
  } catch {
    return { kind: "unavailable" };
  }
}
