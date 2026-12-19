// GET /projects/{project_id}/features/{feature_id}/flow (contracts/code-flow.md, v1). No runtime
// imports so node tests can load it; read.ts supplies the origin and cookie.
import type { Evidence, FeatureFlow, FlowGap, FlowStep, Relation, SourceRef, StepRole } from "./flow";

const TIMEOUT_MS = 5000;
const SHA = /^[0-9a-f]{40}$/i;
const ROLES: readonly string[] = ["entry", "processing", "storage", "external", "response"];
const RELATIONS: readonly string[] = ["call", "return", "data"];
const EVIDENCE: readonly string[] = ["confirmed", "inferred", "unresolved"];

/** Status mapping follows fetchProject (#404); 429 is the contract's `limit` state. */
export type FlowRead =
  | { readonly kind: "ready"; readonly flow: FeatureFlow; readonly stale: boolean; readonly partial: boolean }
  | { readonly kind: "signed-out" | "not-found" | "revoked" | "limit" | "deleting" | "error" };

type Body = Record<string, unknown>;
const isObject = (v: unknown): v is Body => typeof v === "object" && v !== null && !Array.isArray(v);
const isText = (v: unknown): v is string => typeof v === "string" && v !== "";
const isNullableText = (v: unknown): v is string | null => v === null || typeof v === "string";
const isTexts = (v: unknown): v is string[] => Array.isArray(v) && v.every((t) => typeof t === "string");
const isCount = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
const isLine = (v: unknown): v is number => isCount(v) && v >= 1;

function readRef(v: unknown): SourceRef | null {
  if (
    !isObject(v) || typeof v.commit_sha !== "string" || !SHA.test(v.commit_sha) || !isText(v.path) ||
    typeof v.blob_sha !== "string" || !SHA.test(v.blob_sha) || !isLine(v.start_line) || !isLine(v.end_line) ||
    !isNullableText(v.symbol) || !isNullableText(v.excerpt)
  ) {
    return null;
  }
  return { commitSha: v.commit_sha, path: v.path, blobSha: v.blob_sha, symbol: v.symbol, startLine: v.start_line, endLine: v.end_line, excerpt: v.excerpt };
}

function readEdge(v: unknown): FlowStep["edgeIn"] | undefined {
  if (v === null) {return null;}
  if (!isObject(v) || !RELATIONS.includes(v.kind as string) || typeof v.label !== "string" || !EVIDENCE.includes(v.evidence as string)) {return undefined;}
  return { kind: v.kind as Relation, label: v.label, evidence: v.evidence as Evidence };
}

function readStep(v: Body, id: string): FlowStep | null {
  const edge = readEdge(v.edge_in);
  const refs = Array.isArray(v.refs) ? v.refs.map(readRef) : null;
  const branches = Array.isArray(v.branches) ? v.branches : null;
  const mod = v.module;
  if (
    !isText(v.title) || (v.evidence !== "confirmed" && v.evidence !== "inferred") || !refs || refs.length === 0 || refs.includes(null) ||
    edge === undefined || !isText(v.target_id) || !(v.role === null || ROLES.includes(v.role as string)) ||
    !isNullableText(v.does) || !isTexts(v.inputs) || !isTexts(v.outputs) || !branches ||
    !branches.every((b) => isObject(b) && typeof b.condition === "string" && typeof b.outcome === "string") ||
    !(mod === null || (isObject(mod) && isText(mod.name) && (mod.lesson_id === undefined || isText(mod.lesson_id)))) ||
    !isNullableText(v.async_before) || !isNullableText(v.loop) || !isNullableText(v.stop_after)
  ) {
    return null;
  }
  const lessonId = isObject(mod) && isText(mod.lesson_id) ? mod.lesson_id : undefined;
  return {
    kind: "step", id, role: v.role as StepRole | null, title: v.title, does: v.does, inputs: v.inputs, outputs: v.outputs,
    evidence: v.evidence, refs: refs as SourceRef[], targetId: v.target_id,
    module: isObject(mod) ? { name: mod.name as string, ...(lessonId ? { lessonId } : {}) } : null,
    edgeIn: edge, branches: branches as { condition: string; outcome: string }[],
    asyncBefore: v.async_before, loop: v.loop, stopAfter: v.stop_after,
  };
}

/** Anything outside code-flow/1, or a body for another Project or feature, is unusable. */
export function readFlow(body: unknown, projectId: string, featureId: string): FlowRead {
  const error = { kind: "error" } as const;
  if (
    !isObject(body) || body.contract_version !== "code-flow/1" ||
    typeof body.project_id !== "string" || body.project_id.toLowerCase() !== projectId.toLowerCase() ||
    body.feature_id !== featureId || !isObject(body.snapshot) || !isObject(body.feature) || !isObject(body.coverage) ||
    !Array.isArray(body.steps)
  ) {
    return error;
  }
  const { snapshot, feature, coverage } = body;
  if (
    !isText(snapshot.snapshot_id) || typeof snapshot.target_sha !== "string" || !SHA.test(snapshot.target_sha) ||
    !isText(snapshot.branch) || (snapshot.state !== "current" && snapshot.state !== "stale") || !isText(feature.name) ||
    (coverage.state !== "complete" && coverage.state !== "partial") || typeof coverage.scope !== "string"
  ) {
    return error;
  }
  const steps: (FlowStep | FlowGap)[] = [];
  for (const raw of body.steps) {
    if (!isObject(raw) || !isText(raw.step_id) || !isCount(raw.order)) {return error;}
    if (raw.kind === "gap") {
      steps.push({ kind: "gap", id: raw.step_id });
      continue;
    }
    const step = raw.kind === "step" ? readStep(raw, raw.step_id) : null;
    if (!step) {return error;}
    steps.push(step);
  }
  return {
    kind: "ready",
    stale: snapshot.state === "stale",
    partial: coverage.state === "partial",
    flow: {
      featureName: feature.name, projectName: "프로젝트", branch: snapshot.branch, snapshotId: snapshot.snapshot_id,
      targetSha: snapshot.target_sha, scope: coverage.scope, steps,
    },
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

export async function fetchFlow(url: string, cookie: string, projectId: string, featureId: string): Promise<FlowRead> {
  try {
    const response = await fetch(url, { headers: { cookie }, cache: "no-store", signal: AbortSignal.timeout(TIMEOUT_MS) });
    switch (response.status) {
      case 200: return readFlow(await response.json(), projectId, featureId);
      case 400:
      case 404: return { kind: "not-found" };
      case 401: return { kind: "signed-out" };
      case 403: return { kind: "revoked" };
      case 429: return { kind: "limit" };
      case 503: return (await errorCode(response)) === "deletion_pending" ? { kind: "deleting" } : { kind: "error" };
      default: return { kind: "error" };
    }
  } catch {
    return { kind: "error" };
  }
}
