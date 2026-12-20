// GET /projects/{project_id}/overview (contracts/project-overview.md, v1). No runtime
// imports so node tests can load it; read.ts supplies the origin and cookie.
import type { EvidenceLevel } from "@/entities/analysis-review";
import { fetchRead, isCount, isObject, isText, isUuidText, SHA, type ReadFailure } from "./paths.ts";
import type { AtlasEdge, AtlasNode, ProjectOverviewView } from "./view";

export type AtlasRead =
  | {
    readonly kind: "ready";
    readonly generation: number;
    /** display_name; null until the server stores repository names. */
    readonly name: string | null;
    readonly snapshotId: string;
    readonly targetSha: string;
    readonly coverage: ProjectOverviewView["coverage"];
    readonly nodes: readonly AtlasNode[];
    readonly edges: readonly AtlasEdge[];
  }
  /** No published snapshot: ids and coverage are null, nodes and edges are empty. */
  | { readonly kind: "empty"; readonly generation: number }
  | ReadFailure;

const KINDS: readonly AtlasNode["kind"][] = ["feature", "technology", "module"];
const LEVELS: readonly EvidenceLevel[] = ["direct", "partial", "insufficient"];
const RELATIONS: readonly AtlasEdge["relation"][] = ["uses", "learns", "prerequisite"];
const COVERAGE: readonly ProjectOverviewView["coverage"][] = ["complete", "partial", "stale"];
const oneOf = <T extends string>(all: readonly T[], v: unknown): v is T => (all as readonly unknown[]).includes(v);

function readNode(v: unknown): AtlasNode | null {
  if (
    !isObject(v) || !isText(v.id) || !oneOf(KINDS, v.kind) || !isText(v.name) ||
    typeof v.summary !== "string" || !oneOf(LEVELS, v.evidence) || !isCount(v.references)
  ) {
    return null;
  }
  return { id: v.id, kind: v.kind, name: v.name, summary: v.summary, evidence: v.evidence, references: v.references };
}

function readEdge(v: unknown, ids: ReadonlySet<string>): AtlasEdge | null {
  if (
    !isObject(v) || !isText(v.from) || !isText(v.to) || !ids.has(v.from) || !ids.has(v.to) ||
    !oneOf(RELATIONS, v.relation) || typeof v.verified !== "boolean"
  ) {
    return null;
  }
  return { from: v.from, to: v.to, relation: v.relation, verified: v.verified };
}

/** Anything outside contract_version 1, including an unknown enum value, is unusable. The graph is never truncated here. */
export function readAtlas(body: unknown, projectId: string): AtlasRead {
  const unavailable = { kind: "unavailable" } as const;
  if (
    !isObject(body) || body.contract_version !== 1 ||
    typeof body.project_id !== "string" || body.project_id.toLowerCase() !== projectId.toLowerCase() ||
    !isCount(body.generation) || (body.display_name !== null && !isText(body.display_name)) ||
    !Array.isArray(body.nodes) || !Array.isArray(body.edges)
  ) {
    return unavailable;
  }
  if (body.snapshot_id === null && body.target_sha === null && body.coverage === null) {
    return body.nodes.length === 0 && body.edges.length === 0 ? { kind: "empty", generation: body.generation } : unavailable;
  }
  const nodes = body.nodes.map(readNode);
  if (
    !isUuidText(body.snapshot_id) || typeof body.target_sha !== "string" || !SHA.test(body.target_sha) ||
    !oneOf(COVERAGE, body.coverage) || nodes.includes(null)
  ) {
    return unavailable;
  }
  const valid = nodes as AtlasNode[];
  const ids = new Set(valid.map((n) => n.id));
  const edges = body.edges.map((e) => readEdge(e, ids));
  // Node IDs are unique across kinds (the server closes a collision with 500); edges must land on known nodes.
  if (ids.size !== nodes.length || edges.includes(null)) {
    return unavailable;
  }
  return {
    kind: "ready",
    generation: body.generation,
    name: body.display_name,
    snapshotId: body.snapshot_id,
    targetSha: body.target_sha,
    coverage: body.coverage,
    nodes: valid,
    edges: edges as AtlasEdge[],
  };
}

export const fetchAtlas = (url: string, cookie: string, projectId: string): Promise<AtlasRead> =>
  fetchRead(url, cookie, (body) => readAtlas(body, projectId));
