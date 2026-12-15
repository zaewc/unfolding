// contracts/analysis-review.md response mapping. Type-only imports keep it
// runnable under `node --test`; the fetch itself lives in review.ts.
import type { Candidate, Override, ReviewScreen } from "@/entities/analysis-review";

export type ReviewRead = Exclude<ReviewScreen, { kind: "loading" }> | { readonly kind: "signed-out" };

/** invalid is 400: the server's validation refused the decision and stored nothing. */
export type ReviewWrite = ReviewRead | { readonly kind: "invalid" };

type Body = Record<string, unknown>;
const isObject = (v: unknown): v is Body => typeof v === "object" && v !== null && !Array.isArray(v);
const isText = (v: unknown): v is string => typeof v === "string" && v !== "";

function readCandidate(v: unknown): Candidate | null {
  if (
    !isObject(v) || !isText(v.id) || typeof v.name !== "string" ||
    (v.kind !== "feature" && v.kind !== "technology") ||
    (v.evidence !== "direct" && v.evidence !== "partial" && v.evidence !== "insufficient") ||
    typeof v.references !== "number" || !Number.isSafeInteger(v.references) || v.references < 0
  ) {
    return null;
  }
  return { id: v.id, kind: v.kind, name: v.name, evidence: v.evidence, references: v.references };
}

/** The API nests the decision; the web model keeps it flat. */
function readOverride(v: unknown): Override | null {
  if (!isObject(v) || !isText(v.targetId) || typeof v.seenName !== "string" || !isObject(v.decision)) {
    return null;
  }
  const base = { targetId: v.targetId, seenName: v.seenName };
  const d = v.decision;
  switch (d.kind) {
    case "rename": return typeof d.name === "string" ? { ...base, kind: "rename", name: d.name } : null;
    case "merge": return isText(d.intoId) ? { ...base, kind: "merge", intoId: d.intoId } : null;
    case "wrong": return typeof d.note === "string" ? { ...base, kind: "wrong", note: d.note } : null;
    case "accept": case "hide": case "restore": return { ...base, kind: d.kind };
    default: return null;
  }
}

export function toRequest(o: Override): Body {
  const { targetId, seenName, ...decision } = o;
  return { targetId, seenName, decision };
}

/** No published snapshot yet (snapshot_id null) is not an empty analysis. */
export function readScreen(projectId: string, body: unknown): ReviewRead {
  if (!isObject(body) || body.contract_version !== 1 || !Array.isArray(body.candidates) || !Array.isArray(body.overrides)) {
    return { kind: "error" };
  }
  if (body.snapshot_id === null) {
    return { kind: "not-connected" };
  }
  const candidates = body.candidates.map(readCandidate);
  const overrides = body.overrides.map(readOverride);
  if (!isText(body.snapshot_id) || !isText(body.target_sha) || candidates.includes(null) || overrides.includes(null)) {
    return { kind: "error" };
  }
  return {
    kind: "review",
    projectId,
    snapshot: { snapshotId: body.snapshot_id, targetSha: body.target_sha, candidates: candidates as Candidate[] },
    overrides: overrides as Override[],
  };
}

// ponytail: 403/404/503 all show the existing error state; split them when the screen gets per-cause copy.
/** 401 is signed-out; a 400 on a write is a validation refusal that stored nothing. */
export async function readResponse(projectId: string, response: Response, write: boolean): Promise<ReviewWrite> {
  if (response.status === 401) {
    return { kind: "signed-out" };
  }
  if (response.status === 400 && write) {
    return { kind: "invalid" };
  }
  return response.ok ? readScreen(projectId, await response.json()) : { kind: "error" };
}
