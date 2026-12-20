// Project Overview view model, filled from contracts/project-overview.md and learning-paths.md
// (model/overview.ts). Shapes follow crates/domain learning/path.rs, learning/progress.rs and analysis/review.rs.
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
// [확인] #240 owner comment (checked 2026-12-01), knowledge-atlas.md: explicit expansion caps 200 nodes, 400 edges.
export const MAX = { nodes: 200, edges: 400 };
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

export const neighbors = (view: ProjectOverviewView, id: string) =>
  view.edges.flatMap((e) => (e.from === id ? [e.to] : e.to === id ? [e.from] : []));

/**
 * Visible nodes per column. The scope (focus + 1-hop, or every feature) comes first, then one
 * block per expansion in `exp` order, then the selection's 1-hop, so selecting or expanding
 * never moves a node already shown: a block lists the same name-sorted neighbors the 1-hop
 * listed, so the nodes shown before keep their rows and the new ones follow. Focus and selection
 * are reserved first, so a full scope never drops them.
 * ponytail: collapsing an earlier expansion shifts later blocks up; per-session slot memory fixes that.
 */
export function atlasColumns(view: ProjectOverviewView, focus: string | null, sel: string | null, pass: (n: AtlasNode) => boolean = () => true, exp: readonly string[] = [], withNear = true) {
  const known = new Map(view.nodes.map((n) => [n.id, n]));
  const pick = (ids: string[]) => ids.flatMap((id) => known.get(id) ?? []).sort(byName);
  const ok = (id: string | null): id is string => { const n = id === null ? undefined : known.get(id); return n !== undefined && pass(n); };
  const hub = (id: string) => [known.get(id), ...pick(neighbors(view, id))];
  const scope = focus && known.has(focus) ? hub(focus) : view.nodes.filter((n) => n.kind === "feature").sort(byName);
  // A selection or expansion hidden by the filter brings no neighbors; the panel explains why.
  const hubs = exp.filter(ok);
  const near = withNear && ok(sel) && sel !== focus ? hub(sel) : [];
  // #240: 40/80 by default, 200/400 after an explicit expansion. The 1-hop never goes past 40.
  const blocks = [{ list: scope, cap: CAP.nodes }, ...hubs.map((id) => ({ list: hub(id), cap: MAX.nodes })), { list: near, cap: CAP.nodes }];
  const seen = new Set([focus, sel].filter(ok));
  const columns: Record<NodeKind, AtlasNode[]> = { feature: [], technology: [], module: [] };
  const placed = new Set<string>();
  // One pass: a node is placed in the block that admits it, so a later block never inserts a
  // node into an earlier block's rows. Reserved focus and selection sit where they first appear.
  for (const { list, cap } of blocks) {
    for (const n of list) {
      if (!n || !pass(n)) { continue; }
      if (seen.size < cap) { seen.add(n.id); }
      if (seen.has(n.id) && !placed.has(n.id)) {
        placed.add(n.id);
        columns[n.kind].push(n);
      }
    }
  }
  const ends = [focus, sel, ...hubs];
  const edges = view.edges.filter((e) => seen.has(e.from) && seen.has(e.to) && ends.some((id) => id && (e.from === id || e.to === id))).slice(0, hubs.length ? MAX.edges : CAP.edges);
  return { columns, edges, count: seen.size, visible: seen as ReadonlySet<string>, hubs };
}

/**
 * Collapse drops one expansion. A selection that only that expansion exposed moves to its parent.
 * A filter-hidden expansion exposed nothing, and a filter-hidden selection is not on the map, so
 * neither moves the selection.
 */
export function collapseExpansion(view: ProjectOverviewView, focus: string | null, sel: string | null, exp: readonly string[], id: string, pass: (n: AtlasNode) => boolean = () => true) {
  const next = exp.filter((x) => x !== id);
  const hidden = (x: string) => { const n = view.nodes.find((m) => m.id === x); return !n || !pass(n); };
  const keep = !sel || sel === id || hidden(id) || hidden(sel) || atlasColumns(view, focus, null, pass, next).visible.has(sel);
  return { exp: next, sel: keep ? sel : id, moved: !keep };
}

/**
 * D4 context from the URL. An unknown focus returns to the nearest remaining parent, the last
 * trail entry the snapshot still has, and selects it (#441); with no ancestor left it drops back
 * to all features and keeps a selection the snapshot still has (owner decision on #441). An
 * unknown selection only clears the selection. Same focus rule as widgets/knowledge-atlas/model/recovery.ts;
 * the atlas prototype keeps a valid selection the same way.
 */
export function resolveContext(view: ProjectOverviewView, q: URLSearchParams) {
  const known = new Map(view.nodes.map((n) => [n.id, n]));
  const read = (key: string) => { const id = q.get(key); return id && known.has(id) ? id : null; };
  const focusMissing = q.has("focus") && !read("focus");
  const selMissing = q.has("sel") && !read("sel");
  const trail = (q.get("trail") ?? "").split(",").filter((id) => known.has(id));
  // [제안] `exp` is a comma list of expanded node IDs; unknown ones are dropped with a notice.
  const asked = (q.get("exp") ?? "").split(",").filter(Boolean);
  const exp = [...new Set(asked)].filter((id) => known.has(id));
  const dropped = exp.length < asked.length ? "요청한 확장 대상 일부가 이 snapshot에 없어 제외했습니다." : null;
  const join = (...notes: (string | null)[]) => notes.filter(Boolean).join(" ") || null;
  const selNote = selMissing ? "요청한 선택 대상이 이 snapshot에 없어 선택을 해제했습니다." : null;
  if (focusMissing) {
    const parent = trail.at(-1) ?? null;
    if (!parent) {
      return { focus: null, sel: read("sel"), trail, exp, notice: join("요청한 초점이 이 snapshot에 없어 전체 기능 범위로 표시합니다.", selNote, dropped) };
    }
    const scope = `가장 가까운 남은 상위 범위 '${known.get(parent)?.name ?? parent}'로`;
    return { focus: parent, sel: parent, trail: trail.slice(0, -1), exp, notice: join(`요청한 초점이 이 snapshot에 없어 ${scope} 표시합니다.`, dropped) };
  }
  return { focus: read("focus"), sel: read("sel"), trail, exp, notice: join(selNote, dropped) };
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
