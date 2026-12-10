import assert from "node:assert/strict";
import { test } from "node:test";
import { atlasColumns, collapseExpansion, filterParam, KINDS, labelOffsets, parseFilter, passes, pathProgress, resolveContext, searchNodes, type AtlasNode, type ProjectOverviewView } from "./view.ts";

const node = (id: string, kind: AtlasNode["kind"]): AtlasNode => ({ id, kind, name: id, summary: "", evidence: "direct", references: 1 });
const view: ProjectOverviewView = {
  project: { id: "p", name: "p", branch: "main", snapshotId: "s", targetSha: "0000000" },
  coverage: "complete",
  nodes: [node("f-b", "feature"), node("f-a", "feature"), node("t", "technology"), node("m", "module")],
  edges: [{ from: "f-a", to: "t", relation: "uses", verified: true }, { from: "t", to: "m", relation: "learns", verified: false }],
  paths: [],
  completed: [],
};
const ids = (c: ReturnType<typeof atlasColumns>) => [...c.columns.feature, ...c.columns.technology, ...c.columns.module].map((n) => n.id);

test("selection appends its 1-hop without moving scope nodes", () => {
  assert.deepEqual(ids(atlasColumns(view, null, null)), ["f-a", "f-b"]);
  const picked = atlasColumns(view, null, "f-a");
  assert.deepEqual(picked.columns.feature.map((n) => n.id), ["f-a", "f-b"]);
  assert.deepEqual(picked.columns.technology.map((n) => n.id), ["t"]);
  assert.equal(picked.edges.length, 1);
});

test("focus scopes to the node and its neighbors; an unknown focus falls back to all features", () => {
  assert.deepEqual(ids(atlasColumns(view, "t", null)), ["f-a", "t", "m"]);
  assert.deepEqual(ids(atlasColumns(view, "missing", null)), ["f-a", "f-b"]);
});

test("a selection is kept when the scope already fills the cap", () => {
  const features = Array.from({ length: 40 }, (_, i) => node(`f-${String(i).padStart(2, "0")}`, "feature"));
  const full = { ...view, nodes: [...features, node("m", "module")], edges: [] };
  const picked = atlasColumns(full, null, "m");
  assert.equal(picked.count, 40);
  assert.deepEqual(picked.columns.module.map((n) => n.id), ["m"]);
  assert.equal(picked.columns.feature.length, 39);
});

test("path progress matches progress.rs: next waits for prerequisites", () => {
  const modules = [
    { concept: "a", role: "evidenced" as const, prerequisites: [] },
    { concept: "b", role: "prerequisite" as const, prerequisites: ["a"] },
  ];
  assert.deepEqual(pathProgress(modules, new Set()), { completed: 0, total: 2, next: "a" });
  assert.deepEqual(pathProgress(modules, new Set(["a"])), { completed: 1, total: 2, next: "b" });
  assert.deepEqual(pathProgress(modules, new Set(["a", "b"])), { completed: 2, total: 2, next: null });
});

test("an unknown selection keeps a valid focus and says only the selection was cleared", () => {
  const r = resolveContext(view, new URLSearchParams("focus=t&sel=missing"));
  assert.equal(r.focus, "t");
  assert.equal(r.sel, null);
  assert.match(r.notice ?? "", /선택을 해제/);
});

test("an unknown focus returns to the nearest remaining parent and the notice names it", () => {
  const r = resolveContext(view, new URLSearchParams("focus=missing&sel=missing&trail=f-a,gone,t"));
  assert.deepEqual([r.focus, r.sel, r.trail], ["t", "t", ["f-a"]]);
  assert.match(r.notice ?? "", /상위 범위 't'/);
  assert.doesNotMatch(r.notice ?? "", /전체 기능/);
});

test("an unknown focus with no remaining ancestor falls back to all features and keeps a valid selection (#441)", () => {
  const r = resolveContext(view, new URLSearchParams("focus=missing&sel=f-a&trail=gone"));
  assert.deepEqual([r.focus, r.sel, r.trail], [null, "f-a", []]);
  assert.match(r.notice ?? "", /전체 기능/);
  assert.doesNotMatch(r.notice ?? "", /선택을 해제/);
  const gone = resolveContext(view, new URLSearchParams("focus=missing&sel=missing"));
  assert.equal(gone.sel, null);
  assert.match(gone.notice ?? "", /선택을 해제/);
  assert.equal(resolveContext(view, new URLSearchParams("focus=t&sel=m")).notice, null);
});

test("labels sharing a far node get separate slots", () => {
  assert.deepEqual(labelOffsets(["m", "t", "m"], 72), [-6, -6, 88]);
});

test("kind and ev parse as sets; missing, empty or unknown values mean all", () => {
  const f = parseFilter(new URLSearchParams("kind=module,bogus&ev="));
  assert.deepEqual([...f.kinds], ["module"]);
  assert.equal(f.levels.size, 3);
  assert.equal(parseFilter(new URLSearchParams("kind=bogus")).kinds.size, 3);
});

test("filter toggles keep one value on and drop the param when all are on", () => {
  const all = new Set(KINDS);
  assert.equal(filterParam(all, KINDS, "module"), "feature,technology");
  assert.equal(filterParam(new Set(["feature", "technology"] as const), KINDS, "module"), null);
  assert.equal(filterParam(new Set(["module"] as const), KINDS, "module"), undefined);
});

test("a filter hides nodes and their edges; a hidden selection brings no neighbors", () => {
  const noTech = parseFilter(new URLSearchParams("kind=feature,module"));
  const pass = (n: AtlasNode) => passes(noTech, n);
  const c = atlasColumns(view, null, "f-a", pass);
  assert.deepEqual(ids(c), ["f-a", "f-b"]);
  assert.equal(c.edges.length, 0);
  const hidden = atlasColumns(view, null, "t", pass);
  assert.deepEqual(ids(hidden), ["f-a", "f-b"]);
});

test("search matches name or kind, sorted by name", () => {
  assert.deepEqual(searchNodes(view, " F- ").map((n) => n.id), ["f-a", "f-b"]);
  assert.deepEqual(searchNodes(view, "모듈").map((n) => n.id), ["m"]);
  assert.deepEqual(searchNodes(view, "  "), []);
});

test("expansion goes past the 40 cap and keeps every node already shown in its row", () => {
  const features = Array.from({ length: 38 }, (_, i) => node(`f-${String(i).padStart(2, "0")}`, "feature"));
  const modules = Array.from({ length: 5 }, (_, i) => node(`m-${i}`, "module"));
  const wide = { ...view, nodes: [...features, ...modules], edges: modules.map((m) => ({ from: "f-00", to: m.id, relation: "learns" as const, verified: true })) };
  const before = atlasColumns(wide, null, "f-00");
  assert.deepEqual(before.columns.module.map((n) => n.id), ["m-0", "m-1"]);
  const after = atlasColumns(wide, null, "f-00", undefined, ["f-00"]);
  assert.deepEqual(after.columns.feature, before.columns.feature);
  assert.deepEqual(after.columns.module.map((n) => n.id), ["m-0", "m-1", "m-2", "m-3", "m-4"]);
  assert.equal(after.edges.length, 5);
});

test("an expansion stays after the selection moves; a filter-hidden neighbor stays hidden", () => {
  assert.deepEqual(ids(atlasColumns(view, null, "f-b", undefined, ["t"])), ["f-a", "f-b", "t", "m"]);
  const noModule = parseFilter(new URLSearchParams("kind=feature,technology"));
  assert.deepEqual(ids(atlasColumns(view, null, null, (n) => passes(noModule, n), ["t"])), ["f-a", "f-b", "t"]);
});

test("collapse hides only what that expansion exposed and moves a hidden selection to its parent", () => {
  assert.deepEqual(collapseExpansion(view, null, "m", ["t", "m"], "t"), { exp: ["m"], sel: "m", moved: false });
  assert.deepEqual(collapseExpansion(view, null, "m", ["t"], "t"), { exp: [], sel: "t", moved: true });
  assert.deepEqual(collapseExpansion(view, null, "f-a", ["t"], "t"), { exp: [], sel: "f-a", moved: false });
  assert.equal(atlasColumns(view, null, null, undefined, ["m"]).visible.has("t"), true);
  const noTech = parseFilter(new URLSearchParams("kind=feature,module"));
  assert.deepEqual(collapseExpansion(view, null, "m", ["t"], "t", (n) => passes(noTech, n)), { exp: [], sel: "m", moved: false });
  const noModule = parseFilter(new URLSearchParams("kind=feature,technology"));
  assert.deepEqual(collapseExpansion(view, null, "m", ["t"], "t", (n) => passes(noModule, n)).moved, false);
});

test("exp drops unknown and repeated IDs with a notice", () => {
  const r = resolveContext(view, new URLSearchParams("exp=t,missing,t"));
  assert.deepEqual(r.exp, ["t"]);
  assert.match(r.notice ?? "", /확장 대상/);
  assert.match(resolveContext(view, new URLSearchParams("exp=t,t")).notice ?? "", /확장 대상/);
  assert.equal(resolveContext(view, new URLSearchParams("exp=t")).notice, null);
});

test("a node an expansion admits never takes a row in an earlier block", () => {
  const modules = Array.from({ length: 45 }, (_, i) => node(`m${String(i).padStart(2, "0")}`, "module"));
  const edges = [...modules.map((m) => ({ from: "t", to: m.id, relation: "learns" as const, verified: true })),
    { from: "m44", to: "m38", relation: "prerequisite" as const, verified: true }, { from: "m44", to: "m39", relation: "prerequisite" as const, verified: true }];
  const hub = { ...view, nodes: [node("t", "technology"), ...modules], edges };
  const before = atlasColumns(hub, "t", "m44").columns.module.map((n) => n.id);
  assert.equal(before.at(-1), "m44");
  const after = atlasColumns(hub, "t", "m44", undefined, ["m44"]).columns.module.map((n) => n.id);
  assert.deepEqual(after.slice(0, before.length), before);
  assert.deepEqual(after.slice(before.length), ["m38", "m39"]);
  // The persistent base keeps the selection's slot, so m38 still counts as hidden.
  assert.equal(atlasColumns(hub, "t", "m44", undefined, [], false).visible.has("m38"), false);
});
