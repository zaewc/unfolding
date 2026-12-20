// GET /projects/{project_id} (#287, contracts/github-projects.md). No runtime
// imports so node tests can load it; read.ts supplies the origin and cookie.
const TIMEOUT_MS = 5000;

/** not-found also covers other users' and deleted Projects: the API answers them alike. */
export type ProjectAccess =
  | { readonly kind: "active"; readonly branch: string; readonly generation: number }
  | { readonly kind: "signed-out" | "not-found" | "revoked" | "deleting" | "unavailable" };

const isCount = (v: unknown) => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;

/** projectId is already a UUID (read.ts), so matching it validates the body's id. */
export function isActiveProject(body: unknown, projectId: string): body is { branch: string; generation: number } {
  if (typeof body !== "object" || body === null) {
    return false;
  }
  const v = body as Record<string, unknown>;
  return (
    typeof v.project_id === "string" &&
    v.project_id.toLowerCase() === projectId.toLowerCase() &&
    isCount(v.repository_id) && v.repository_id !== 0 &&
    typeof v.branch === "string" && v.branch !== "" &&
    isCount(v.generation) &&
    v.connection_state === "active"
  );
}

async function errorCode(response: Response): Promise<unknown> {
  try {
    const body = (await response.json()) as { error?: { code?: unknown } } | null;
    return body?.error?.code;
  } catch {
    return null;
  }
}

export async function fetchProject(url: string, cookie: string, projectId: string): Promise<ProjectAccess> {
  try {
    const response = await fetch(url, {
      headers: { cookie },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    switch (response.status) {
      case 200: {
        const body: unknown = await response.json();
        return isActiveProject(body, projectId)
          ? { kind: "active", branch: body.branch, generation: body.generation }
          : { kind: "unavailable" };
      }
      case 400:
      case 404:
        return { kind: "not-found" };
      case 401:
        return { kind: "signed-out" };
      case 403:
        return { kind: "revoked" };
      case 503:
        return (await errorCode(response)) === "deletion_pending" ? { kind: "deleting" } : { kind: "unavailable" };
      default:
        return { kind: "unavailable" };
    }
  } catch {
    return { kind: "unavailable" };
  }
}
