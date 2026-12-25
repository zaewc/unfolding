// GET /projects/{project_id}/analysis (contracts/github-projects.md #69). No runtime imports
// so node tests can load it; the page supplies the origin, the cookie and the branch.
import type { AnalysisRun, AnalysisScreen, FailureReason, WaitReason } from "@/entities/analysis-run";

const TIMEOUT_MS = 5000;
const SHA = /^[0-9a-f]{40}$/;

export type AnalysisRead = Exclude<AnalysisScreen, { kind: "loading" }> | { readonly kind: "signed-out" };

const WAITS: Readonly<Record<string, WaitReason>> = {
  queue: "queue", budget: "budget", daily_limit: "daily-limit", user_limit: "user-limit", retry: "retry",
};
const FAILURES: Readonly<Record<string, FailureReason>> = {
  limit: "limit", scope_exceeded: "scope-exceeded", permission_lost: "permission-lost",
  commit_not_found: "commit-not-found", consent_required: "consent-required",
  source_unavailable: "source-unavailable", source_unsupported: "source-unsupported",
  verification_failed: "verification-failed", provider_unavailable: "provider-unavailable", internal: "internal",
};

type Body = Record<string, unknown>;
const isObject = (v: unknown): v is Body => typeof v === "object" && v !== null && !Array.isArray(v);
const pick = <T>(map: Readonly<Record<string, T>>, key: unknown): T | undefined =>
  typeof key === "string" && Object.hasOwn(map, key) ? map[key] : undefined;

function readRun(v: unknown, branch: string): AnalysisRun | null {
  if (!isObject(v) || typeof v.target_sha !== "string" || !SHA.test(v.target_sha) || typeof v.ai !== "boolean") {
    return null;
  }
  const base = { targetSha: v.target_sha, branch };
  switch (v.state) {
    case "queued": {
      const wait = pick(WAITS, v.wait);
      if (v.resumes_at === undefined) {
        return wait ? { ...base, kind: "queued", wait } : null;
      }
      const valid = typeof v.resumes_at === "string" && !Number.isNaN(Date.parse(v.resumes_at));
      return wait && valid ? { ...base, kind: "queued", wait, resumesAt: v.resumes_at as string } : null;
    }
    case "running": return { ...base, kind: "running" };
    case "cancel_requested": return { ...base, kind: "cancel-requested" };
    case "cancelled": return { ...base, kind: "cancelled" };
    case "failed": {
      const reason = pick(FAILURES, v.failure);
      return reason ? { ...base, kind: "failed", reason } : null;
    }
    case "succeeded": return { ...base, kind: v.ai ? "awaiting-review" : "done-without-ai" };
    default: return null;
  }
}

/** Anything outside the contract is an error, never a guessed state. */
export function readScreen(body: unknown, projectId: string, branch: string): AnalysisRead {
  if (!isObject(body) || body.run === undefined) {
    return { kind: "error" };
  }
  if (body.run === null) {
    return { kind: "none" };
  }
  const run = readRun(body.run, branch);
  return run ? { kind: "run", projectId, run } : { kind: "error" };
}

async function errorCode(response: Response): Promise<unknown> {
  try {
    const body = (await response.json()) as { error?: { code?: unknown } } | null;
    return body?.error?.code;
  } catch {
    return null;
  }
}

/**
 * Call it for a Project that was just read as active: a 404 then means the route is off, or
 * rarely that the Project went away in between. The screen names both.
 */
export async function fetchAnalysis(url: string, cookie: string, projectId: string, branch: string): Promise<AnalysisRead> {
  try {
    const response = await fetch(url, { headers: { cookie }, cache: "no-store", signal: AbortSignal.timeout(TIMEOUT_MS) });
    switch (response.status) {
      case 200: return readScreen(await response.json(), projectId, branch);
      case 401: return { kind: "signed-out" };
      case 403: return { kind: "revoked" };
      case 404: return { kind: "not-connected" };
      case 503: return (await errorCode(response)) === "deletion_pending" ? { kind: "deleting" } : { kind: "error" };
      default: return { kind: "error" };
    }
  } catch {
    return { kind: "error" };
  }
}
