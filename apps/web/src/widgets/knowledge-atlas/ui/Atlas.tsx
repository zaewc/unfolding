"use client";

import Link from "next/link";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";
import {
  evidenceLabel, evidenceText, kindLabel, lessonHref, project, relationLabel,
  type EvidenceLevel, type NodeKind, type ProtoEdge, type ProtoNode,
} from "@/entities/knowledge-graph";
import { FLOW_FEATURE, lessonByModule } from "@/entities/lesson";
import { ContextBar } from "@/shared/prototype";
import {
  CAP, formatExpansions, type Graph, graphFor, KINDS, layout, LEVELS, MAX, neighbors, nextCount,
  NODE, nodeOf, other, PAGE, parseExpansions, parseSet, type Point, visibleBlocks, visibleEdges,
} from "../model/graph";
import { missingNotice, recoverFocus } from "../model/recovery";
import { Filters, Search } from "./controls";

const VIEW_KEY = `proto:view:${project.id}:${project.snapshotId}`;
const { W, H } = NODE;
// ponytail: simulated neighbor-page latency; the real neighbor API is a follow-up issue.
const LATENCY = 300;
const RELATIONS_SHOWN = 20;
// Above this many visible nodes the map folds non-selected same-kind groups into cluster nodes.
const DENSE = 60;
const DASH: Record<EvidenceLevel, string | undefined> = { confirmed: undefined, inferred: "8 5", unverified: "1 6" };

interface View { x: number; y: number; zoom: number; mode: "map" | "list" }
interface Load { id: string; status: "loading" | "partial" | "cancelled" | "done" | "full" | "stale"; added: number; failed: number }
type Query = Record<string, string | null>;

// URL → exploration state. Render and the async expand response both read through this.
function derive(g: Graph, q: URLSearchParams) {
  const has = (id: string) => g.byId.has(id);
  const rawSel = q.get("sel");
  const { focus, trail, missing } = recoverFocus(q.get("focus"), (q.get("trail") ?? "").split(","), has);
  // A recovered focus takes the selection: the asked one belonged to the scope that is gone.
  const sel = missing && focus ? focus : rawSel !== null && has(rawSel) ? rawSel : null;
  const exp = parseExpansions(q.get("exp"), g);
  return {
    sel, focus, exp, trail,
    missingMsg: missingNotice(rawSel !== null && !sel, missing, focus && missing ? g.byId.get(focus)?.name : undefined),
    blocks: visibleBlocks(g, focus, sel ?? focus, exp),
  };
}

export function ClearView() {
  useEffect(() => {
    sessionStorage.removeItem(VIEW_KEY);
  }, []);
  return null;
}

function readView(): View {
  const saved = sessionStorage.getItem(VIEW_KEY);
  const narrow = matchMedia("(max-width: 767px)").matches;
  const fallback: View = { x: 0, y: 0, zoom: 1, mode: narrow ? "list" : "map" };
  try {
    return saved ? (JSON.parse(saved) as View) : fallback;
  } catch {
    return fallback; // A corrupt saved view must not break the map.
  }
}
const noop = () => () => undefined;

// Viewport lives in sessionStorage, so the map renders on the client only.
export function Atlas({ notice }: { notice?: ReactNode }) {
  const client = useSyncExternalStore(noop, () => true, () => false);
  return client ? <AtlasView notice={notice} /> : null;
}

function AtlasView({ notice }: { notice?: ReactNode }) {
  const router = useRouter();
  const pathname = usePathname();
  const params = useSearchParams();
  const g = graphFor(params.get("scale"));
  const { sel, focus, exp, missingMsg, trail, blocks } = derive(g, new URLSearchParams(params.toString()));
  const ids = blocks.flatMap((b) => b.ids);
  const kinds = parseSet(params.get("kind"), KINDS);
  const levels = parseSet(params.get("ev"), LEVELS);
  const expandError = params.get("state") === "expand-error";
  const [view, setView] = useState<View>(readView);
  const [load, setLoad] = useState<Load | null>(null);
  const [msg, setMsg] = useState("");
  const [opened, setOpened] = useState<string[]>([]);
  const [focusTarget, setFocusTarget] = useState<string | null>(null);
  const pushed = useRef(0);
  // Node to take keyboard focus once the pending URL change renders (the activated control may unmount).
  const refocus = useRef<string | null>(null);
  const ticket = useRef(0);
  const timer = useRef<number | undefined>(undefined);
  const canvas = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    sessionStorage.setItem(VIEW_KEY, JSON.stringify(view));
  }, [view]);
  useEffect(() => {
    if (focusTarget) {
      document.querySelector<HTMLElement>(`[data-node="${CSS.escape(focusTarget)}"]`)?.focus();
    }
  }, [focusTarget]);
  useEffect(() => {
    const id = refocus.current;
    if (id !== null) {
      refocus.current = null;
      (document.querySelector<HTMLElement>(`[data-node="${CSS.escape(id)}"]`) ?? document.getElementById("context-panel"))?.focus();
    }
  }, [params]);
  // A pending neighbor page must not land after the map unmounts.
  useEffect(() => () => {
    window.clearTimeout(timer.current);
    ticket.current += 1;
  }, []);

  const anchor = sel ?? focus;
  const pos = layout(g, blocks, focus);
  const at = (id: string): Point => pos.get(id) ?? { x: 0, y: 0 };
  const node = (id: string) => nodeOf(g, id);
  const pass = (n: ProtoNode) => kinds.has(n.kind) && levels.has(n.evidence);
  const visible = ids.map(node).filter(pass);
  const shownSet = new Set(visible.map((n) => n.id));
  const edgeLimit = exp.length ? MAX.edges : CAP.edges;
  const hubs = [...(anchor ? [anchor] : []), ...exp.map(([id]) => id)];
  const shown = visibleEdges(g, ids, hubs, edgeLimit).filter((e) => levels.has(e.evidence) && shownSet.has(e.from) && shownSet.has(e.to));
  const filteredOut = ids.length - visible.length;

  // Dense map: fold each layout group (block × kind) of non-selected nodes into one cluster node.
  // Opening a cluster is view state only; URL, list view and Context Panel are unchanged.
  const keep = new Set([anchor, focus, ...exp.map(([id]) => id)]);
  const groups = new Map<string, ProtoNode[]>();
  for (const n of visible.length > DENSE ? visible : []) {
    const group = pos.get(n.id)?.group;
    const key = `${focus ?? ""}|${group ?? ""}`;
    if (group && !keep.has(n.id) && !opened.includes(key)) {
      groups.set(key, [...(groups.get(key) ?? []), n]);
    }
  }
  const clusters = [...groups].filter(([, members]) => members.length > 1).map(([key, members]) => {
    const rep = members.reduce((a, b) => (at(b.id).x * 1e5 + at(b.id).y < at(a.id).x * 1e5 + at(a.id).y ? b : a));
    return { key, members, rep };
  });
  const clusterOf = new Map(clusters.flatMap((c) => c.members.map((n) => [n.id, c] as const)));
  const openCluster = (c: (typeof clusters)[number]) => {
    setOpened((o) => [...o, c.key]);
    setMsg(`${kindLabel[c.rep.kind]} ${c.members.length}개 묶음을 펼쳤습니다.`);
    setFocusTarget(c.rep.id);
  };
  // Labels only on the selection's relations and the focus path; other edges are thin and unlabeled
  // (their relation stays readable in the Context Panel and the list view).
  const path = [...trail, ...(focus ? [focus] : [])];
  const pathEdges = path.slice(1).flatMap((b, i) => (g.adj.get(path[i] ?? "") ?? []).filter((e) => other(e, path[i] ?? "") === b && shownSet.has(e.from) && shownSet.has(e.to) && levels.has(e.evidence)));
  const onPath = new Set(pathEdges);
  const seenEdge = new Set<string>();
  const mapEdges = [...pathEdges, ...shown].flatMap((e) => {
    const ca = clusterOf.get(e.from);
    const cb = clusterOf.get(e.to);
    const key = `${ca?.key ?? e.from}>${cb?.key ?? e.to}`;
    if (seenEdge.has(key) || (ca && ca === cb)) {
      return [];
    }
    seenEdge.add(key);
    const labeled = !ca && !cb && (e.from === anchor || e.to === anchor || onPath.has(e));
    const far = e.from === anchor || (onPath.has(e) && e.from === focus) ? e.to : e.from;
    return [{ key, edge: e, a: at(ca?.rep.id ?? e.from), b: at(cb?.rep.id ?? e.to), label: labeled ? at(far) : null }];
  });
  const selected = sel ? node(sel) : null;

  const href = (next: Query, base: { toString: () => string } = params) => {
    const q = new URLSearchParams(base.toString());
    for (const [key, value] of Object.entries(next)) {
      if (value) {
        q.set(key, value);
      } else {
        q.delete(key);
      }
    }
    return `${pathname}?${q}`;
  };
  const cancelLoad = () => {
    window.clearTimeout(timer.current);
    ticket.current += 1;
  };
  const select = (id: string) => { router.replace(href({ sel: id }), { scroll: false }); };
  // Focus (and entering a search result) is a history boundary; G10: the previous focus is the parent.
  const focusOn = (id: string) => {
    cancelLoad();
    setLoad(null);
    setMsg("");
    pushed.current += 1;
    router.push(href({ sel: id, focus: id, trail: [...trail, ...(focus ? [focus] : [])].join(","), exp: null }), { scroll: false });
    // The focus button disappears once focused; keep keyboard focus in the panel.
    document.getElementById("context-panel")?.focus();
  };
  const parent = trail.at(-1) ?? null;
  const collapse = () => {
    cancelLoad();
    setLoad(null);
    setMsg(`초점을 접고 ${parent ? node(parent).name : "전체 기능"} 범위로 돌아왔습니다.`);
    refocus.current = focus; // The collapse button may vanish; land on the node just left (else the panel).
    if (pushed.current > 0) {
      pushed.current -= 1;
      router.back();
    } else {
      router.replace(href({ sel: focus, focus: parent, trail: trail.slice(0, -1).join(","), exp: null }), { scroll: false });
    }
  };
  const setFilter = (next: { kind?: NodeKind[]; ev?: EvidenceLevel[] }) => {
    const q: Query = {};
    for (const [key, list, all] of [["kind", next.kind, KINDS], ["ev", next.ev, LEVELS]] as const) {
      if (list?.length === 0) {
        return; // At least one value per group stays checked.
      }
      if (list) {
        q[key] = list.length === all.length ? null : list.join(",");
      }
    }
    router.replace(href(q), { scroll: false });
  };

  // Expand = load the next neighbor page. Cancel and any newer request or scope change invalidate
  // the ticket, so a late response is ignored; ?state=expand-error delivers half a page first.
  const expand = (id: string, retry = 0) => {
    cancelLoad();
    const mine = ticket.current;
    const startFocus = focus;
    setLoad({ id, status: "loading", added: 0, failed: 0 });
    timer.current = window.setTimeout(() => {
      const now = new URLSearchParams(window.location.search);
      if (mine !== ticket.current || window.location.pathname !== pathname) {
        return;
      }
      const d = derive(g, now);
      if (d.focus !== startFocus) {
        setLoad({ id, status: "stale", added: 0, failed: 0 });
        return;
      }
      const seen = new Set(d.blocks.flatMap((b) => b.ids));
      const want = Math.min(retry || PAGE, MAX.nodes - seen.size);
      if (want <= 0) {
        setLoad({ id, status: "full", added: 0, failed: 0 });
        return;
      }
      const ask = expandError && !retry ? Math.ceil(want / 2) : want;
      const prev = d.exp.find(([x]) => x === id)?.[1] ?? 0;
      const { count, added } = nextCount(g, id, prev, seen, ask);
      const left = neighbors(g, id).filter((n) => !seen.has(n)).length - added;
      const nextExp = prev ? d.exp.map(([x, n]) => [x, x === id ? count : n] as [string, number]) : [...d.exp, [id, count] as [string, number]];
      router.replace(href({ exp: formatExpansions(nextExp) }, now), { scroll: false });
      const failed = Math.min(want - ask, left);
      setLoad({ id, status: failed > 0 ? "partial" : "done", added, failed });
    }, LATENCY);
  };
  const cancelExpand = () => {
    cancelLoad();
    setLoad((l) => l && { ...l, status: "cancelled" });
  };
  const collapseLinks = (id: string) => {
    cancelLoad();
    setLoad(null);
    setMsg(`${node(id).name}에서 펼친 이웃을 접었습니다. 다른 경로로 보인 대상은 유지됩니다.`);
    router.replace(href({ exp: formatExpansions(exp.filter(([x]) => x !== id)) }), { scroll: false });
  };

  const update = (patch: Partial<View>) => {
    setView((v) => ({ ...v, ...patch }));
  };
  const pan = (dx: number, dy: number) => {
    setView((v) => ({ ...v, x: v.x + dx, y: v.y + dy }));
  };
  const zoomTo = (zoom: number) => {
    if (!canvas.current) {
      return;
    }
    const z = Math.min(2, Math.max(0.5, zoom));
    const cx = canvas.current.clientWidth / 2;
    const cy = canvas.current.clientHeight / 2;
    update({ zoom: z, x: cx - ((cx - view.x) * z) / view.zoom, y: cy - ((cy - view.y) * z) / view.zoom });
  };
  const fit = () => {
    if (!canvas.current || visible.length === 0) {
      return;
    }
    // Fit what is drawn: cluster nodes plus unclustered nodes (hidden members keep reserved slots).
    const xs = visible.filter((n) => !clusterOf.has(n.id) || clusterOf.get(n.id)?.rep === n).map((n) => at(n.id));
    const minX = Math.min(...xs.map((p) => p.x)) - 24;
    const minY = Math.min(...xs.map((p) => p.y)) - 24;
    const w = Math.max(...xs.map((p) => p.x)) + W + 120 - minX;
    const h = Math.max(...xs.map((p) => p.y)) + H + 24 - minY;
    const { clientWidth: cw, clientHeight: ch } = canvas.current;
    const z = Math.min(2, Math.max(0.5, Math.min(cw / w, ch / h)));
    update({ zoom: z, x: (cw - w * z) / 2 - minX * z, y: (ch - h * z) / 2 - minY * z });
  };
  // Keyboard focus on a node outside the viewport moves the viewport (not the selection).
  const reveal = (id: string) => {
    if (!canvas.current) {
      return;
    }
    const p = at(id);
    const { clientWidth: cw, clientHeight: ch } = canvas.current;
    const sx = view.x + p.x * view.zoom;
    const sy = view.y + p.y * view.zoom;
    if (sx < 0 || sy < 0 || sx + W * view.zoom > cw || sy + H * view.zoom > ch) {
      update({ x: cw / 2 - (p.x + W / 2) * view.zoom, y: ch / 2 - (p.y + H / 2) * view.zoom });
    }
  };

  const from = `${pathname}?${params}`;
  const pathText = path.map((id) => node(id).name).join(" › ");
  const button = "min-h-11 rounded border border-muted bg-elevated px-3 text-sm font-semibold text-text hover:bg-selected";
  const hiddenNeighbors = sel ? neighbors(g, sel).filter((n) => !ids.includes(n)).length : 0;

  return (
    <>
      <ContextBar sticky>
        <dl className="m-0 flex flex-wrap gap-x-5 gap-y-1">
          <div className="flex gap-1"><dt className="text-muted">프로젝트</dt><dd className="m-0 font-semibold">{project.name}</dd></div>
          <div className="flex gap-1"><dt className="text-muted">branch</dt><dd className="m-0">{project.branch}</dd></div>
          <div className="flex gap-1"><dt className="text-muted">target SHA</dt><dd className="m-0"><code>{project.targetSha.slice(0, 7)}</code></dd></div>
          <div className="flex gap-1"><dt className="text-muted">초점 경로</dt><dd className="m-0">전체 기능{pathText && ` › ${pathText}`}</dd></div>
          <div className="flex gap-1"><dt className="text-muted">선택</dt><dd className="m-0" aria-live="polite">{selected?.name ?? "없음"}</dd></div>
          {view.mode === "map" && <div className="flex gap-1"><dt className="text-muted">배율</dt><dd className="m-0">{Math.round(view.zoom * 100)}%</dd></div>}
          <div className="flex gap-1"><dt className="text-muted">표시</dt><dd className="m-0" data-visible={visible.length}>{visible.length}개{g.scaled && ` / 합성 규모 fixture ${g.total.toLocaleString("ko-KR")}노드`}</dd></div>
        </dl>
      </ContextBar>
      {notice}
      <a href="#context-panel" className="sr-only focus:not-sr-only focus:inline-block focus:p-2">Context Panel로 건너뛰기</a>
      {/* Always mounted so screen readers announce it when Back/Forward reaches a stale URL. */}
      <div role="status" className={missingMsg ? "px-4 py-2 text-sm" : "sr-only"}>{missingMsg}</div>
      <div className="lg:grid lg:grid-cols-[1fr_320px]">
        <section aria-label="탐색" className="min-w-0">
          <div className="flex flex-wrap gap-2 border-b border-border px-4 py-2">
            <Search g={g} pass={pass} onEnter={focusOn} />
            <Filters kinds={kinds} levels={levels} onChange={setFilter} />
          </div>
          <div role="group" aria-label="지도 조작" className="flex flex-wrap gap-2 border-b border-border px-4 py-2">
            <button type="button" className={button} aria-pressed={view.mode === "map"} onClick={() => { update({ mode: "map" }); }}>지도</button>
            <button type="button" className={button} aria-pressed={view.mode === "list"} onClick={() => { update({ mode: "list" }); }}>목록</button>
            {view.mode === "map" && (
              <>
                <button type="button" className={button} onClick={() => { pan(0, 80); }} aria-label="위로 이동">↑</button>
                <button type="button" className={button} onClick={() => { pan(0, -80); }} aria-label="아래로 이동">↓</button>
                <button type="button" className={button} onClick={() => { pan(80, 0); }} aria-label="왼쪽으로 이동">←</button>
                <button type="button" className={button} onClick={() => { pan(-80, 0); }} aria-label="오른쪽으로 이동">→</button>
                <button type="button" className={button} onClick={() => { zoomTo(view.zoom - 0.25); }} aria-label="축소">−</button>
                <button type="button" className={button} onClick={() => { zoomTo(view.zoom + 0.25); }} aria-label="확대">+</button>
                <button type="button" className={button} onClick={() => { zoomTo(1); }}>100%</button>
                <button type="button" className={button} onClick={fit}>범위 맞춤</button>
              </>
            )}
            {focus && <button type="button" className={button} onClick={collapse}>초점 접기 (→ {parent ? node(parent).name : "전체 기능"})</button>}
          </div>
          <p role="status" className={msg || filteredOut ? "m-0 border-b border-border px-4 py-2 text-sm" : "sr-only"}>
            {msg}{msg && filteredOut ? " " : ""}{filteredOut ? `필터로 ${filteredOut}개를 숨겼습니다.` : ""}
          </p>
          {view.mode === "map" ? (
            <div
              ref={canvas}
              className="relative h-[calc(100vh-11rem)] min-h-[420px] cursor-grab touch-none overflow-clip bg-surface"
              onPointerDown={(e) => {
                if ((e.target as HTMLElement).closest("button")) {
                  return;
                }
                drag.current = { x: e.clientX, y: e.clientY };
                e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={(e) => {
                if (!drag.current) {
                  return;
                }
                pan(e.clientX - drag.current.x, e.clientY - drag.current.y);
                drag.current = { x: e.clientX, y: e.clientY };
              }}
              onPointerUp={() => {
                drag.current = null;
              }}
            >
              <div
                data-viewport
                className="absolute left-0 top-0 origin-top-left transition-transform duration-150 motion-reduce:transition-none"
                style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})` }}
              >
                <svg width={900} height={700} className="absolute left-0 top-0 overflow-visible" aria-hidden="true">
                  <defs>
                    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto">
                      <path d="M0,0 L10,5 L0,10 z" fill="var(--color-muted)" />
                    </marker>
                  </defs>
                  {mapEdges.map((m) => <EdgeLine key={m.key} edge={m.edge} a={m.a} b={m.b} label={m.label} />)}
                </svg>
                {clusters.map((c) => {
                  const p = at(c.rep.id);
                  return (
                    <button
                      key={c.key}
                      type="button"
                      data-cluster
                      aria-expanded={false}
                      onClick={() => { openCluster(c); }}
                      onFocus={() => { reveal(c.rep.id); }}
                      className="absolute rounded-lg border-2 border-muted bg-elevated px-3 text-left text-text shadow-[4px_4px_0_var(--color-border)] hover:bg-selected"
                      style={{ left: p.x, top: p.y, width: W, height: H }}
                    >
                      <span className="block text-xs text-muted">묶음 · 펼치기</span>
                      <span className="block text-base font-semibold leading-snug">{kindLabel[c.rep.kind]} {c.members.length}개</span>
                    </button>
                  );
                })}
                {visible.filter((n) => !clusterOf.has(n.id)).map((n) => {
                  const p = at(n.id);
                  const on = n.id === sel;
                  return (
                    <button
                      key={n.id}
                      type="button"
                      aria-pressed={on}
                      data-node={n.id}
                      onClick={() => { select(n.id); }}
                      onFocus={() => { reveal(n.id); }}
                      className={`absolute rounded-lg px-3 text-left text-text ${on ? "border-2 border-primary bg-selected" : "border border-muted bg-elevated hover:bg-selected"}`}
                      style={{ left: p.x, top: p.y, width: W, height: H }}
                    >
                      <span className={`block text-xs ${on ? "" : "text-muted"}`}>{kindLabel[n.kind]} · {evidenceText[n.evidence]}{on ? " · 선택됨" : ""}</span>
                      <span className="block text-base font-semibold leading-snug">{n.name}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          ) : (
            <div className="p-4">
              <h2 className="text-base">대상 {visible.length}개</h2>
              <ul className="m-0 list-none space-y-2 p-0">
                {visible.map((n) => (
                  <li key={n.id}>
                    <button type="button" aria-pressed={n.id === sel} data-node={n.id} onClick={() => { select(n.id); }} className={`${button} w-full text-left ${n.id === sel ? "border-2 border-primary bg-selected" : ""}`}>
                      {kindLabel[n.kind]} · {n.name} <span className="font-normal">({evidenceText[n.evidence]}){n.id === sel ? " · 선택됨" : ""}</span>
                    </button>
                  </li>
                ))}
              </ul>
              <h2 className="mt-4 text-base">관계 {shown.length}개</h2>
              {shown.length === 0 ? <p className="text-sm">대상을 선택하면 직접 연결된 관계가 나타납니다.</p> : (
                <ul className="m-0 space-y-1 pl-5 text-sm">
                  {shown.map((e) => <li key={`${e.from}-${e.to}`}>{`${node(e.from).name} → ${relationLabel[e.relation]}(${evidenceLabel(e)}) → ${node(e.to).name}`}</li>)}
                </ul>
              )}
            </div>
          )}
        </section>
        <aside id="context-panel" tabIndex={-1} aria-labelledby="panel-title" className="border-t border-border p-4 lg:border-l lg:border-t-0">
          <ContextPanel g={g} node={selected} focus={focus} from={from} onSelect={select} onFocus={focusOn}>
            {selected && !pass(selected) && (
              <p className="text-sm">
                이 대상은 현재 필터 때문에 지도와 목록에서 숨겨져 있습니다.{" "}
                <button type="button" className={button} onClick={() => { document.getElementById("context-panel")?.focus(); setFilter({ kind: KINDS, ev: LEVELS }); }}>필터 해제</button>
              </p>
            )}
            {selected && (
              <Expand
                hidden={hiddenNeighbors}
                full={ids.length >= MAX.nodes}
                expanded={exp.some(([x]) => x === selected.id)}
                load={load?.id === selected.id ? load : null}
                onExpand={(retry) => { expand(selected.id, retry); }}
                onCancel={cancelExpand}
                onCollapse={() => { collapseLinks(selected.id); }}
              />
            )}
          </ContextPanel>
        </aside>
      </div>
    </>
  );
}

const LOAD_TEXT: Record<Load["status"], (l: Load) => string> = {
  loading: () => "이웃을 불러오는 중입니다.",
  done: (l) => `이웃 ${l.added}개를 더 표시했습니다.`,
  partial: (l) => `이웃 ${l.added}개를 불러왔고 ${l.failed}개는 불러오지 못했습니다.`,
  cancelled: () => "불러오기를 취소했습니다. 이미 보이는 대상은 그대로입니다.",
  stale: () => "범위가 바뀌어 이전 요청의 응답을 무시했습니다.",
  full: () => `가시 한도 ${MAX.nodes}개에 도달했습니다. 초점을 좁히거나 필터를 사용하세요.`,
};

function Expand({ hidden, full, expanded, load, onExpand, onCancel, onCollapse }: {
  hidden: number; full: boolean; expanded: boolean; load: Load | null;
  onExpand: (retry?: number) => void; onCancel: () => void; onCollapse: () => void;
}) {
  const button = "min-h-11 rounded border border-muted bg-elevated px-3 text-sm font-semibold text-text hover:bg-selected";
  const loading = load?.status === "loading";
  return (
    <div className="mt-4">
      <p className="m-0 text-sm">숨은 이웃 {hidden}개 · 한 번에 {PAGE}개씩, 최대 {MAX.nodes}개까지 표시합니다.</p>
      <div className="mt-2 flex flex-wrap gap-2">
        {hidden > 0 && !full && (
          <button type="button" className={button} aria-disabled={loading} onClick={() => { if (!loading) { onExpand(); } }}>이웃 더 보기</button>
        )}
        {loading && <button type="button" className={button} onClick={onCancel}>불러오기 취소</button>}
        {load?.status === "partial" && <button type="button" className={button} onClick={() => { onExpand(load.failed); }}>나머지 {load.failed}개 다시 시도</button>}
        {expanded && <button type="button" className={button} onClick={onCollapse}>연결 접기</button>}
      </div>
      <p role="status" className="m-0 mt-2 text-sm">{load ? LOAD_TEXT[load.status](load) : full ? LOAD_TEXT.full({ id: "", status: "full", added: 0, failed: 0 }) : ""}</p>
    </div>
  );
}

function EdgeLine({ edge, a, b, label }: { edge: ProtoEdge; a: Point; b: Point; label: Point | null }) {
  let d: string;
  if (a.x === b.x) {
    // Same column: bow out to the right.
    const [x, y1, y2] = [a.x + W, a.y + H / 2, b.y + H / 2];
    const bow = 40 + Math.abs(y2 - y1) / 6;
    d = `M${x},${y1} C${x + bow},${y1} ${x + bow},${y2} ${x},${y2}`;
  } else {
    // Facing sides, so a column to the left is reached from the left side.
    const forward = b.x > a.x;
    const [x1, y1, x2, y2] = [forward ? a.x + W : a.x, a.y + H / 2, forward ? b.x : b.x + W, b.y + H / 2];
    const mid = (x1 + x2) / 2;
    d = `M${x1},${y1} C${mid},${y1} ${mid},${y2} ${x2},${y2}`;
  }
  return (
    <g>
      <path d={d} fill="none" stroke="var(--color-muted)" strokeWidth={label ? 2 : 1} strokeDasharray={DASH[edge.evidence]} strokeLinecap="round" markerEnd="url(#arrow)" />
      {/* Label sits in the gap above the far node: every node has its own slot, so labels never collide. */}
      {label && (
        <text x={label.x + W / 2} y={label.y - 8} textAnchor="middle" fontSize={12} fill="var(--color-text)" stroke="var(--color-surface)" strokeWidth={4} paintOrder="stroke">
          {relationLabel[edge.relation]} · {evidenceLabel(edge)}
        </text>
      )}
    </g>
  );
}

function ContextPanel({ g, node, focus, from, onSelect, onFocus, children }: {
  g: Graph; node: ProtoNode | null; focus: string | null; from: string; onSelect: (id: string) => void; onFocus: (id: string) => void; children?: ReactNode;
}) {
  if (!node) {
    return (
      <>
        <h2 id="panel-title">Context Panel</h2>
        <p>기능을 선택하면 직접 연결된 기술·모듈만 펼쳐집니다. 선택은 지도를 움직이지 않습니다.</p>
      </>
    );
  }
  const lesson = lessonByModule[node.id];
  const relations = g.adj.get(node.id) ?? [];
  return (
    <>
      <div className="text-sm text-muted">{kindLabel[node.kind]}</div>
      <h2 id="panel-title">{node.name}</h2>
      <div className="mb-4">{node.summary}</div>
      <p className="text-sm">근거 수준: <strong className="text-text">{evidenceText[node.evidence]}</strong> · snapshot {project.snapshotId} 기준</p>
      {children}
      <h3 className="mb-2 mt-4 text-sm font-semibold">관계 {relations.length > RELATIONS_SHOWN ? `${relations.length}개 중 ${RELATIONS_SHOWN}개` : `${relations.length}개`}</h3>
      <ul className="m-0 list-none space-y-2 p-0">
        {relations.slice(0, RELATIONS_SHOWN).map((e) => {
          const target = nodeOf(g, other(e, node.id));
          return (
            <li key={`${e.from}-${e.to}`}>
              <button type="button" onClick={() => { onSelect(target.id); }} className="min-h-11 w-full rounded border border-border bg-elevated px-3 text-left text-sm text-text hover:bg-selected">
                {e.from === node.id ? "→" : "←"} {relationLabel[e.relation]} · {evidenceLabel(e)} · {kindLabel[target.kind]} {target.name}
              </button>
            </li>
          );
        })}
      </ul>
      <div className="mt-4 flex flex-wrap gap-2">
        {focus !== node.id && <button type="button" onClick={() => { onFocus(node.id); }} className="button">이 대상으로 집중</button>}
        {lesson ? (
          <Link href={lessonHref(lesson, project.snapshotId, from)} className="button primary">이 모듈 배우기</Link>
        ) : node.kind === "module" ? <p className="text-sm">이 모듈의 레슨은 아직 없습니다.</p> : null}
        {node.id === FLOW_FEATURE && (
          <Link href={`/prototype/projects/${project.id}/features/${node.id}?${new URLSearchParams({ snapshot: project.snapshotId, from })}`} className="button">
            코드 흐름 보기
          </Link>
        )}
      </div>
    </>
  );
}
