// [제안] Project Overview view model, pending the HTTP contract. Shapes follow
// crates/domain learning/path.rs, learning/progress.rs and analysis/review.rs.
import type { EvidenceLevel } from "@/entities/analysis-review";

export type NodeKind = "feature" | "technology" | "module";
export type ModuleRole = "evidenced" | "prerequisite" | "owned";

export interface AtlasNode {
  /** Module nodes use the path concept key, so map, paths and progress share one identity. */
  readonly id: string;
  readonly kind: NodeKind;
  readonly name: string;
  readonly summary: string;
  readonly evidence: EvidenceLevel;
  readonly references: number;
}

export interface AtlasEdge {
  readonly from: string;
  readonly to: string;
  readonly relation: "uses" | "learns" | "prerequisite";
  readonly verified: boolean;
}

export interface PathModule {
  readonly concept: string;
  readonly role: ModuleRole;
  readonly prerequisites: readonly string[];
}

export interface LearningPath {
  readonly kind: "feature" | "technology";
  /** Feature ID or technology key; also an Atlas node ID. */
  readonly subject: string;
  readonly modules: readonly PathModule[];
}

export interface ProjectOverviewView {
  readonly project: { readonly id: string; readonly name: string; readonly branch: string; readonly snapshotId: string; readonly targetSha: string };
  readonly coverage: "complete" | "partial" | "stale";
  readonly nodes: readonly AtlasNode[];
  readonly edges: readonly AtlasEdge[];
  readonly paths: readonly LearningPath[];
  /** Completed concept keys for this project only (progress.rs). */
  readonly completed: readonly string[];
}

// [확인] #240 owner comment (checked 2026-12-01), knowledge-atlas.md: provisional caps: 40 visible nodes, 80 edges before explicit expansion.
export const CAP = { nodes: 40, edges: 80 };
export const KINDS: readonly NodeKind[] = ["feature", "technology", "module"];
// [확인] #240 owner comment (checked 2026-12-01), D5: module nodes read "모듈", never "개념".
export const KIND_LABEL: Record<NodeKind, string> = { feature: "기능", technology: "기술", module: "모듈" };
const byName = (a: AtlasNode, b: AtlasNode) => a.name.localeCompare(b.name, "ko", { numeric: true }) || a.id.localeCompare(b.id);
export const LEVELS: readonly EvidenceLevel[] = ["direct", "partial", "insufficient"];

export interface AtlasFilter { readonly kinds: ReadonlySet<NodeKind>; readonly levels: ReadonlySet<EvidenceLevel> }

const parseSet = <T extends string>(raw: string | null, all: readonly T[]) => {
  const picked = all.filter((v) => raw?.split(",").includes(v));
  return new Set(picked.length === 0 ? all : picked);
};

/** D4 `kind` and `ev`: comma lists; a missing, empty or unknown list means "all". */
export function parseFilter(q: URLSearchParams): AtlasFilter {
  return { kinds: parseSet(q.get("kind"), KINDS), levels: parseSet(q.get("ev"), LEVELS) };
}

export const passes = (f: AtlasFilter, n: AtlasNode) => f.kinds.has(n.kind) && f.levels.has(n.evidence);

/** URL value for one filter group: null when every value is on, so the default URL stays clean. */
export function filterParam<T extends string>(on: ReadonlySet<T>, all: readonly T[], toggle: T) {
  const next = all.filter((v) => (v === toggle ? !on.has(v) : on.has(v)));
  return next.length === 0 ? undefined : next.length === all.length ? null : next.join(",");
}

/** Name or kind match, sorted by name. Search reads the map; it never changes the layout. */
export function searchNodes(view: ProjectOverviewView, query: string) {
  const q = query.trim().toLowerCase();
  return q ? view.nodes.filter((n) => n.name.toLowerCase().includes(q) || KIND_LABEL[n.kind].includes(q) || n.kind.includes(q)).sort(byName) : [];
}

const neighbors = (view: ProjectOverviewView, id: string) =>
  view.edges.flatMap((e) => (e.from === id ? [e.to] : e.to === id ? [e.from] : []));

/**
 * Visible nodes per column. The scope (focus + 1-hop, or every feature) comes first and the
 * selection's 1-hop is appended after it, so selecting never moves a scope node. Focus and
 * selection are reserved first, so a full scope never drops them.
 */
export function atlasColumns(view: ProjectOverviewView, focus: string | null, sel: string | null, pass: (n: AtlasNode) => boolean = () => true) {
  const known = new Map(view.nodes.map((n) => [n.id, n]));
  const pick = (ids: string[]) => ids.flatMap((id) => known.get(id) ?? []).sort(byName);
  const ok = (id: string | null): id is string => { const n = id === null ? undefined : known.get(id); return n !== undefined && pass(n); };
  const scope = focus && known.has(focus) ? [known.get(focus), ...pick(neighbors(view, focus))] : view.nodes.filter((n) => n.kind === "feature").sort(byName);
  // A selection hidden by the filter brings no neighbors; the panel explains why it is hidden.
  const near = ok(sel) && sel !== focus ? [known.get(sel), ...pick(neighbors(view, sel))] : [];
  // Focus and selection always get a slot; neighbors fill what is left of the cap.
  const seen = new Set([focus, sel].filter(ok));
  for (const n of [...scope, ...near]) {
    if (n && pass(n) && seen.size < CAP.nodes) {
      seen.add(n.id);
    }
  }
  const columns: Record<NodeKind, AtlasNode[]> = { feature: [], technology: [], module: [] };
  const placed = new Set<string>();
  for (const n of [...scope, ...near]) {
    if (n && seen.has(n.id) && !placed.has(n.id)) {
      placed.add(n.id);
      columns[n.kind].push(n);
    }
  }
  const edges = view.edges.filter((e) => seen.has(e.from) && seen.has(e.to) && [focus, sel].some((id) => id && (e.from === id || e.to === id))).slice(0, CAP.edges);
  return { columns, edges, count: seen.size };
}

/**
 * D4 context from the URL. An unknown focus drops back to all features (and the selection with
 * it, since its 1-hop no longer has a scope); an unknown selection only clears the selection.
 */
export function resolveContext(view: ProjectOverviewView, q: URLSearchParams) {
  const known = new Set(view.nodes.map((n) => n.id));
  const read = (key: string) => { const id = q.get(key); return id && known.has(id) ? id : null; };
  const focusMissing = q.has("focus") && !read("focus");
  const selMissing = q.has("sel") && !read("sel");
  const trail = (q.get("trail") ?? "").split(",").filter((id) => known.has(id));
  if (focusMissing) {
    return { focus: null, sel: null, trail: [], notice: "요청한 초점이 이 snapshot에 없어 전체 기능 범위로 표시합니다." };
  }
  return { focus: read("focus"), sel: read("sel"), trail, notice: selMissing ? "요청한 선택 대상이 이 snapshot에 없어 선택을 해제했습니다." : null };
}

/** Label slots per far node: the first label sits above the node, the rest below it. */
export function labelOffsets(fars: readonly string[], height: number) {
  const seen = new Map<string, number>();
  return fars.map((id) => {
    const i = seen.get(id) ?? 0;
    seen.set(id, i + 1);
    return i === 0 ? -6 : height + 2 + i * 14;
  });
}

/** progress.rs path_progress: completed modules and the first one whose prerequisites are done. */
export function pathProgress(modules: readonly PathModule[], completed: ReadonlySet<string>) {
  return {
    completed: modules.filter((m) => completed.has(m.concept)).length,
    total: modules.length,
    next: modules.find((m) => !completed.has(m.concept) && m.prerequisites.every((p) => completed.has(p)))?.concept ?? null,
  };
}
