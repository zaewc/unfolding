// Server-side calls for contracts/analysis-review.md. The API is the authority on
// membership and validation; anything that does not match the contract is "error".
import type { Override } from "@/entities/analysis-review";
import { apiOrigin, cookieHeader, isUuid, webOrigin } from "@/shared/api";
import { readResponse, toRequest, type ReviewRead, type ReviewWrite } from "./response";

const TIMEOUT_MS = 5000;

async function call(projectId: string, token: string, path: string, post?: Override): Promise<ReviewWrite> {
  if (!isUuid(projectId)) {
    return { kind: "error" };
  }
  try {
    const response = await fetch(`${apiOrigin()}/projects/${projectId}/analysis-review${path}`, {
      ...(post && {
        method: "POST",
        headers: { cookie: cookieHeader(token), origin: webOrigin(), "content-type": "application/json" },
        body: JSON.stringify(toRequest(post)),
      }),
      ...(!post && { headers: { cookie: cookieHeader(token) } }),
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    return await readResponse(projectId, response, post !== undefined);
  } catch {
    return { kind: "error" };
  }
}

export function readAnalysisReview(projectId: string, token: string): Promise<ReviewRead> {
  return call(projectId, token, "") as Promise<ReviewRead>;
}

/** Success answers with the same shape as a read, so the screen refreshes from it. */
export function writeOverride(projectId: string, token: string, override: Override): Promise<ReviewWrite> {
  return call(projectId, token, "/overrides", override);
}
