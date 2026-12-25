// Server-side calls for repository selection (#284) and Project creation (#286).
// The response shapes follow the drafts in those issues and are not yet in
// contracts/github-projects.md; anything that does not match is "unavailable".
import { apiOrigin, cookieHeader, webOrigin } from "./api.ts";

const TIMEOUT_MS = 5000;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const CURSOR = /^[A-Za-z0-9_=-]{1,256}$/;

export function isUuid(value: unknown): value is string {
  return typeof value === "string" && UUID.test(value);
}

export function isCursor(value: unknown): value is string {
  return typeof value === "string" && CURSOR.test(value);
}

export interface Repository {
  id: number;
  name: string;
  private: boolean;
  defaultBranch: string;
}

/**
 * forbidden is 403: access is stale or revoked and re-authorizing can fix it. not-found
 * is 404: the API answers the same for another user's, missing or deleting resources.
 * rate-limited is a 503 with Retry-After: the provider asked us to wait.
 */
export type Failure =
  | { kind: "signed-out" }
  | { kind: "forbidden" }
  | { kind: "not-found" }
  | { kind: "rate-limited" }
  | { kind: "invalid" }
  | { kind: "deleting" }
  | { kind: "unavailable" };

export type RepositoryPage =
  | { kind: "ok"; repositories: Repository[]; next: string | null; complete: boolean; stale: boolean }
  | Failure;

/**
 * created is 201. existing is 200: the same project again. reactivated is 200 with a
 * generation above 1: a suspended project came back and needs re-analysis (an active
 * project reactivated earlier also reads this way, so the wording stays hedged).
 * consent-required: the project exists, but the code transfer consent sent with it was
 * not saved. The error body has no project id.
 */
export type ProjectCreation =
  | { kind: "created" | "existing" | "reactivated"; projectId: string }
  | { kind: "consent-required" }
  | Failure;

async function errorCode(response: Response): Promise<string | null> {
  try {
    const body: unknown = await response.json();
    if (typeof body === "object" && body !== null && "error" in body) {
      const { error } = body;
      if (typeof error === "object" && error !== null && "code" in error) {
        return typeof error.code === "string" ? error.code : null;
      }
    }
  } catch {
    // Not JSON: treated like any other unusable answer.
  }
  return null;
}

async function failure(response: Response): Promise<Failure> {
  switch (response.status) {
    case 400:
      return { kind: "invalid" };
    case 401:
      return { kind: "signed-out" };
    case 403:
      return { kind: "forbidden" };
    case 404:
      return { kind: "not-found" };
    case 503:
      if ((await errorCode(response)) === "deletion_pending") {
        return { kind: "deleting" };
      }
      return response.headers.has("retry-after") ? { kind: "rate-limited" } : { kind: "unavailable" };
    default:
      return { kind: "unavailable" };
  }
}

function readRepository(value: unknown): Repository | null {
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const v = value as Record<string, unknown>;
  if (
    typeof v.id !== "number" ||
    !Number.isSafeInteger(v.id) ||
    v.id <= 0 ||
    typeof v.name !== "string" ||
    typeof v.private !== "boolean" ||
    typeof v.default_branch !== "string" ||
    v.default_branch === ""
  ) {
    return null;
  }
  return { id: v.id, name: v.name, private: v.private, defaultBranch: v.default_branch };
}

export async function listRepositories(
  token: string,
  integrationId: string,
  cursor: string | null,
): Promise<RepositoryPage> {
  const query = cursor === null ? "" : `?cursor=${encodeURIComponent(cursor)}`;
  try {
    const response = await fetch(
      `${apiOrigin()}/integrations/github/${integrationId}/repositories${query}`,
      {
        headers: { cookie: cookieHeader(token) },
        cache: "no-store",
        signal: AbortSignal.timeout(TIMEOUT_MS),
      },
    );
    if (!response.ok) {
      return await failure(response);
    }
    const body = (await response.json()) as Record<string, unknown> | null;
    const items = body?.repositories;
    if (!Array.isArray(items) || typeof body?.complete !== "boolean" || typeof body.stale !== "boolean") {
      return { kind: "unavailable" };
    }
    const repositories = items.map(readRepository);
    if (repositories.some((r) => r === null)) {
      return { kind: "unavailable" };
    }
    const next = isCursor(body.next_cursor) ? body.next_cursor : null;
    return {
      kind: "ok",
      repositories: repositories as Repository[],
      next,
      complete: body.complete,
      stale: body.stale,
    };
  } catch {
    return { kind: "unavailable" };
  }
}

export async function createProject(
  token: string,
  input: {
    integrationId: string;
    repositoryId: number;
    branch: string;
    /** The notice the user agreed to, or null when the user did not check the box. */
    noticeVersion: number | null;
  },
): Promise<ProjectCreation> {
  try {
    const response = await fetch(`${apiOrigin()}/projects`, {
      method: "POST",
      headers: {
        cookie: cookieHeader(token),
        origin: webOrigin(),
        "content-type": "application/json",
      },
      body: JSON.stringify({
        integration_id: input.integrationId,
        repository_id: input.repositoryId,
        branch: input.branch,
        ...(input.noticeVersion === null
          ? {}
          : { code_transfer_consent: { notice_version: input.noticeVersion } }),
      }),
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 403 && (await errorCode(response)) === "code_transfer_consent_required") {
      return { kind: "consent-required" };
    }
    // 201 new or 200 for the same owner+repository+branch: both hand off the same id.
    if (response.status !== 200 && response.status !== 201) {
      return await failure(response);
    }
    const body = (await response.json()) as Record<string, unknown> | null;
    if (!isUuid(body?.project_id)) {
      return { kind: "unavailable" };
    }
    if (response.status === 201) {
      return { kind: "created", projectId: body.project_id };
    }
    const reactivated = typeof body.generation === "number" && body.generation > 1;
    return { kind: reactivated ? "reactivated" : "existing", projectId: body.project_id };
  } catch {
    return { kind: "unavailable" };
  }
}
