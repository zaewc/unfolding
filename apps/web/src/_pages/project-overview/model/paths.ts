// GET /projects/{project_id}/learning-paths (contracts/learning-paths.md, v1). No runtime
// imports so node tests can load it; read.ts supplies the origin and cookie.
import type { LearningPath, PathModule } from "./view";

const TIMEOUT_MS = 5000;
export const SHA = /^[0-9a-f]{40}$/i;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export const isUuidText = (v: unknown): v is string => typeof v === "string" && UUID.test(v);

/** Status mapping is the same as fetchProject (entities/project, #404). */
export interface ReadFailure { readonly kind: "signed-out" | "not-found" | "revoked" | "deleting" | "unavailable" }

export type PathsRead =
  | { readonly kind: "ready"; readonly generation: number; readonly snapshotId: string; readonly targetSha: string; readonly paths: readonly LearningPath[]; readonly completed: readonly string[] }
  /** No published analysis yet: snapshot_id is null and paths is empty. Not an error. */
  | { readonly kind: "empty"; readonly generation: number }
  | ReadFailure;

type Body = Record<string, unknown>;
export const isObject = (v: unknown): v is Body => typeof v === "object" && v !== null && !Array.isArray(v);
export const isText = (v: unknown): v is string => typeof v === "string" && v !== "";
const isTexts = (v: unknown): v is string[] => Array.isArray(v) && v.every(isText);
export const isCount = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;

function readModule(v: unknown): PathModule | null {
  if (
    !isObject(v) || !isText(v.concept) ||
    (v.role !== "evidenced" && v.role !== "prerequisite" && v.role !== "owned") ||
    !isTexts(v.prerequisites) ||
    !isObject(v.links) || !isTexts(v.links.features) || !isTexts(v.links.technologies)
  ) {
    return null;
  }
  // links feed module navigation (#54) later; the overview does not use them yet.
  return { concept: v.concept, role: v.role, prerequisites: v.prerequisites };
}

function readPath(v: unknown): LearningPath | null {
  if (!isObject(v) || (v.kind !== "feature" && v.kind !== "technology") || !isText(v.subject) || !isCount(v.catalog_version) || !Array.isArray(v.modules)) {
    return null;
  }
  const modules = v.modules.map(readModule);
  return modules.includes(null) ? null : { kind: v.kind, subject: v.subject, modules: modules as PathModule[] };
}

/** Anything outside contract_version 1, including an unknown enum value, is unusable. */
export function readPaths(body: unknown, projectId: string): PathsRead {
  const unavailable = { kind: "unavailable" } as const;
  if (
    !isObject(body) || body.contract_version !== 1 ||
    typeof body.project_id !== "string" || body.project_id.toLowerCase() !== projectId.toLowerCase() ||
    !isCount(body.generation) || !Array.isArray(body.paths) ||
    !isObject(body.progress) || !isTexts(body.progress.completed_concepts) || !isTexts(body.progress.needs_reverification)
  ) {
    return unavailable;
  }
  if (body.snapshot_id === null && body.target_sha === null) {
    return body.paths.length === 0 ? { kind: "empty", generation: body.generation } : unavailable;
  }
  const paths = body.paths.map(readPath);
  if (!isUuidText(body.snapshot_id) || typeof body.target_sha !== "string" || !SHA.test(body.target_sha) || paths.includes(null)) {
    return unavailable;
  }
  return {
    kind: "ready",
    generation: body.generation,
    snapshotId: body.snapshot_id,
    targetSha: body.target_sha,
    paths: paths as LearningPath[],
    completed: body.progress.completed_concepts,
  };
}

async function errorCode(response: Response): Promise<unknown> {
  try {
    const body = (await response.json()) as { error?: { code?: unknown } } | null;
    return body?.error?.code;
  } catch {
    return null;
  }
}

/** One GET with the session cookie; 200 goes to `parse`, every other answer maps to a failure. */
export async function fetchRead<T>(url: string, cookie: string, parse: (body: unknown) => T): Promise<T | ReadFailure> {
  try {
    const response = await fetch(url, {
      headers: { cookie },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    switch (response.status) {
      case 200:
        return parse(await response.json());
      case 400:
      case 404:
        return { kind: "not-found" };
      case 401:
        return { kind: "signed-out" };
      // Stale (over 5 minutes) or revoked access: the screen guides re-authorization.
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

export const fetchLearningPaths = (url: string, cookie: string, projectId: string): Promise<PathsRead> =>
  fetchRead(url, cookie, (body) => readPaths(body, projectId));
