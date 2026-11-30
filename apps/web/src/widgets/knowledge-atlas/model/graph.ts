// Atlas graph access for the #198 prototype: the canonical fixture, or a synthetic scale fixture
// (?scale=1k|10k) generated in code at runtime. Visible scope, neighbor paging and search live
// here so the map and the list view read the same result.
import {
  edges as baseEdges, kindLabel, nodes as baseNodes,
  type EvidenceLevel, type NodeKind, type ProtoEdge, type ProtoNode,
} from "@/entities/knowledge-graph";

export interface Graph { nodes: ProtoNode[]; byId: Map<string, ProtoNode>; adj: Map<string, ProtoEdge[]>; total: number; scaled: boolean }
export type Expansion = [id: string, count: number];
export interface Point { x: number; y: number }

// [제안] knowledge-atlas.md: default 1-hop scope ≤ 40 nodes / 80 edges; explicit expansion up to 200.
export const PAGE = 20;
export const CAP = { nodes: 40, edges: 80 };
// ponytail: 400 edges after expansion (2 per node) is a prototype guess, not a product limit.
export const MAX = { nodes: 200, edges: 400 };
export const KINDS: NodeKind[] = ["feature", "technology", "module"];
export const LEVELS: EvidenceLevel[] = ["confirmed", "inferred", "unverified"];

function build(nodes: ProtoNode[], edges: ProtoEdge[], scaled: boolean): Graph {
  const adj = new Map<string, ProtoEdge[]>();
  for (const e of edges) {
    for (const id of [e.from, e.to]) {
      const list = adj.get(id);
      if (list) {
        list.push(e);
      } else {
        adj.set(id, [e]);
      }
    }
  }
  return { nodes, byId: new Map(nodes.map((n) => [n.id, n])), adj, total: nodes.length, scaled };
}

// mulberry32: deterministic, so the same ?scale= gives the same graph on every load.
function random(seed: number) {
  let s = seed;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// 10% features, 1% technologies (hubs with ~140 neighbors), the rest modules, plus the canonical 8.
function generate(total: number): Graph {
  const r = random(total);
  const level = (): EvidenceLevel => {
    const x = r();
    return x < 0.6 ? "confirmed" : x < 0.85 ? "inferred" : "unverified";
  };
  const nodes = [...baseNodes];
  const edges = [...baseEdges];
  const count: Record<NodeKind, number> = { feature: total / 10, technology: total / 100, module: 0 };
  count.module = total - baseNodes.length - count.feature - count.technology;
  const ids: Record<NodeKind, string[]> = { feature: [], technology: [], module: [] };
  const width = String(total).length;
  for (const kind of KINDS) {
    for (let i = 1; i <= count[kind]; i++) {
      const n = String(i).padStart(width, "0");
      const id = `g-${kind.charAt(0)}-${n}`;
      nodes.push({ id, kind, name: `${kindLabel[kind]} ${n}`, summary: `규모 측정용 합성 ${kindLabel[kind]}입니다. 설명 문장은 없습니다.`, evidence: level() });
      ids[kind].push(id);
    }
  }
  const pick = (list: string[]) => list[Math.floor(r() * list.length)] ?? "";
  for (const f of ids.feature) {
    for (const t of new Set(Array.from({ length: 5 }, () => pick(ids.technology)))) {
      edges.push({ from: f, to: t, relation: "uses", evidence: level() });
    }
  }
  ids.module.forEach((m, i) => {
    edges.push({ from: pick(ids.feature), to: m, relation: "learns", evidence: level() });
    edges.push({ from: pick(ids.technology), to: m, relation: "learns", evidence: level() });
    const prev = ids.module[i - 1];
    if (prev && r() < 0.3) {
      edges.push({ from: prev, to: m, relation: "prerequisite", evidence: level() });
    }
  });
  return build(nodes, edges, true);
}

const base = build(baseNodes, baseEdges, false);
const cache = new Map<string, Graph>();
export function graphFor(scale: string | null): Graph {
  if (scale !== "1k" && scale !== "10k") {
    return base;
  }
  let g = cache.get(scale);
  if (!g) {
    g = generate(scale === "1k" ? 1000 : 10000);
    cache.set(scale, g);
  }
  return g;
}

export function nodeOf(g: Graph, id: string): ProtoNode {
  const n = g.byId.get(id);
  if (!n) {
    throw new Error(`unknown atlas node ${id}`);
  }
  return n;
}
export const other = (e: ProtoEdge, id: string) => (e.from === id ? e.to : e.from);
export const neighbors = (g: Graph, id: string) => (g.adj.get(id) ?? []).map((e) => other(e, id));

export function parseExpansions(raw: string | null, g: Graph): Expansion[] {
  return (raw ?? "").split(",").flatMap((part): Expansion[] => {
    const [id = "", n = ""] = part.split("~");
    const count = Number(n);
    return g.byId.has(id) && count > 0 ? [[id, count]] : [];
  });
}
export const formatExpansions = (exp: Expansion[]) => exp.map(([id, n]) => `${id}~${n}`).join(",") || null;

export interface Block { kind: "scope" | "exp" | "near"; ids: string[] }

// Visible set as layout blocks: the scope, then one block per expansion page (claim order is
// prefix-stable, so a new page never reshuffles earlier ones), then the selection's 1-hop.
// ponytail: an expansion can claim a node that sat in the "near" block, which then moves; a
// per-session slot memory fixes that if it matters in review.
export function visibleBlocks(g: Graph, focus: string | null, anchor: string | null, exp: Expansion[]): Block[] {
  const scope = focus ? [focus, ...neighbors(g, focus)] : g.nodes.filter((n) => n.kind === "feature").map((n) => n.id);
  const ids = new Set<string>();
  const blocks: Block[] = [];
  const add = (kind: Block["kind"], list: string[], limit: number, chunk: number) => {
    let block: string[] = [];
    for (const id of list) {
      if (ids.size >= limit) {
        break;
      }
      if (!ids.has(id)) {
        ids.add(id);
        block.push(id);
        if (block.length === chunk) {
          blocks.push({ kind, ids: block });
          block = [];
        }
      }
    }
    if (block.length) {
      blocks.push({ kind, ids: block });
    }
  };
  add("scope", scope, CAP.nodes, Infinity);
  for (const [id, count] of exp) {
    add("exp", [id, ...neighbors(g, id).slice(0, count)], MAX.nodes, PAGE);
  }
  if (anchor) {
    // Selecting never expands: the selection's 1-hop only fills up to the default cap.
    add("near", [anchor, ...neighbors(g, anchor)], CAP.nodes, Infinity);
    if (!ids.has(anchor)) {
      const last = blocks.at(-1);
      if (last && ids.size >= MAX.nodes) {
        last.ids.pop();
      }
      blocks.push({ kind: "near", ids: [anchor] });
    }
  }
  return blocks.filter((b) => b.ids.length > 0);
}
export const visibleIds = (g: Graph, focus: string | null, anchor: string | null, exp: Expansion[]) =>
  visibleBlocks(g, focus, anchor, exp).flatMap((b) => b.ids);

// The next page = enough neighbor positions to reveal `want` neighbors not already visible.
export function nextCount(g: Graph, id: string, count: number, visible: Set<string>, want: number) {
  const list = neighbors(g, id);
  let i = count;
  let added = 0;
  while (i < list.length && added < want) {
    if (!visible.has(list[i] ?? "")) {
      added += 1;
    }
    i += 1;
  }
  return { count: i, added };
}

export function visibleEdges(g: Graph, ids: string[], hubs: string[], limit: number): ProtoEdge[] {
  const set = new Set(ids);
  const seen = new Set<string>();
  const out: ProtoEdge[] = [];
  for (const hub of hubs) {
    for (const e of g.adj.get(hub) ?? []) {
      const key = `${e.from}-${e.to}`;
      if (!seen.has(key) && set.has(e.from) && set.has(e.to)) {
        seen.add(key);
        out.push(e);
        if (out.length >= limit) {
          return out;
        }
      }
    }
  }
  return out;
}

// Canonical fixture keeps its hand-placed slots; the scale fixture fills a grid in visible order.
const W = 200;
const H = 72;
const COLUMN_X = { feature: 40, technology: 440, module: 440 };
const BAND_Y = { feature: 40, technology: 40, module: 380 };
const fixed = new Map<string, Point>();
for (const kind of KINDS) {
  baseNodes.filter((n) => n.kind === kind).forEach((n, i) => fixed.set(n.id, { x: COLUMN_X[kind], y: BAND_Y[kind] + i * (kind === "feature" ? 160 : 110) }));
}
export const NODE = { W, H };
export interface Slot extends Point { group: string | null }
const ROWS = 8;
const CW = 260;
const CH = 100;
const byName = (g: Graph) => (a: string, b: string) => nodeOf(g, a).name.localeCompare(nodeOf(g, b).name, "ko", { numeric: true });

// Scale fixture: a focused node sits in the middle with its features in columns to the left and
// technologies/modules to the right (kind, then name). Each expansion page gets its own columns
// further right and the selection's 1-hop goes below, so earlier slots never move or collide.
// `group` (block:kind) is what dense views fold into one cluster node.
export function layout(g: Graph, blocks: Block[], focus: string | null): Map<string, Slot> {
  const out = new Map<string, Slot>();
  if (!g.scaled) {
    blocks.flatMap((b) => b.ids).forEach((id, i) => out.set(id, { ...(fixed.get(id) ?? { x: 40 + i * CW, y: 680 }), group: null }));
    return out;
  }
  const cells: [id: string, col: number, row: number, group: string | null][] = [];
  const fill = (ids: string[], block: number, col: number, dir: 1 | -1, row0: number) => {
    let c = col;
    for (const kind of KINDS) {
      const group = ids.filter((id) => nodeOf(g, id).kind === kind).sort(byName(g));
      group.forEach((id, i) => cells.push([id, c + dir * Math.floor(i / ROWS), row0 + (i % ROWS), `${block}:${kind}`]));
      c += dir * Math.ceil(group.length / ROWS);
    }
    return c;
  };
  let right = 0;
  let left = 0;
  blocks.forEach((b, i) => {
    if (i === 0 && b.kind === "scope" && focus && b.ids[0] === focus) {
      cells.push([focus, 0, (ROWS - 1) / 2, null]);
      const rest = b.ids.slice(1);
      left = fill(rest.filter((id) => nodeOf(g, id).kind === "feature"), i, -1, -1, 0) + 1;
      right = fill(rest.filter((id) => nodeOf(g, id).kind !== "feature"), i, 1, 1, 0);
    } else if (b.kind === "near") {
      fill(b.ids, i, left, 1, ROWS + 1);
    } else {
      right = fill(b.ids, i, right, 1, 0);
    }
  });
  const minCol = Math.min(0, left);
  for (const [id, col, row, group] of cells) {
    out.set(id, { x: 40 + (col - minCol) * CW, y: 40 + row * CH, group });
  }
  return out;
}

export function search(g: Graph, query: string): ProtoNode[] {
  const q = query.trim().toLowerCase();
  return q ? g.nodes.filter((n) => n.name.toLowerCase().includes(q) || kindLabel[n.kind].includes(q) || n.kind.includes(q)) : [];
}

export function parseSet<T extends string>(raw: string | null, all: T[]): Set<T> {
  const picked = all.filter((v) => raw?.split(",").includes(v));
  return new Set(raw === null || picked.length === 0 ? all : picked);
}
