"use client";

import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { EVIDENCE_LABEL } from "@/entities/analysis-review";
import { atlasColumns, collapseExpansion, KIND_LABEL, KINDS, labelOffsets, LEVELS, neighbors, parseFilter, passes, resolveContext, type AtlasEdge, type AtlasNode, type ProjectOverviewView } from "../model/view";
import { AtlasFilters, AtlasSearch } from "./AtlasControls";

const RELATION: Record<AtlasEdge["relation"], string> = { uses: "사용", learns: "학습", prerequisite: "선수" };
const W = 200;
const H = 72;
const at = (col: number, row: number) => ({ x: 24 + col * 280, y: 24 + row * 96 });
const button = "min-h-11 rounded border border-muted bg-elevated px-3 text-sm font-semibold text-text hover:bg-selected";

// em in a media query follows the browser's text size, so enlarging text fires a change event
// (48em = 768px at the default 16px; at 200% text the map needs 1536px).
const wideQuery = "(min-width: 48em)";
const subscribe = (fn: () => void) => {
  const mq = matchMedia(wideQuery);
  mq.addEventListener("change", fn);
  return () => { mq.removeEventListener("change", fn); };
};

export function Atlas({ view }: { view: ProjectOverviewView }) {
  const router = useRouter();
  const pathname = usePathname();
  const params = useSearchParams();
  // Auto mode: the list on narrow screens or enlarged text, where fixed map slots would overflow.
  const wide = useSyncExternalStore(subscribe, () => matchMedia(wideQuery).matches, () => true);
  const [mode, setMode] = useState<"map" | "list" | null>(null);
  // Viewport is component state: URL selection changes re-render without remounting, so it stays.
  const [vp, setVp] = useState({ x: 0, y: 0, zoom: 1 });
  const drag = useRef<{ x: number; y: number } | null>(null);
  // URLs this Atlas pushed for focus; collapse goes back only while the current URL is the top one.
  const pushed = useRef<string[]>([]);
  // Expand/collapse result, read out in a live region that stays mounted.
  const [said, setSaid] = useState("");
  const query = params.toString();
  const lastQuery = useRef(query);
  // A replace can unmount the focused control (a collapse button); the browser then drops focus to
  // <body>. Move it to the panel. Only a query change triggers this, so arrival never takes focus.
  useEffect(() => {
    if (lastQuery.current === query) { return; }
    lastQuery.current = query;
    if (document.activeElement === document.body) { document.getElementById("atlas-panel")?.focus(); }
  }, [query]);

  const known = new Map(view.nodes.map((n) => [n.id, n]));
  const { focus, sel, trail, exp, notice } = resolveContext(view, new URLSearchParams(query));
  const filter = parseFilter(params);
  const filtered = filter.kinds.size < KINDS.length || filter.levels.size < LEVELS.length;
  const pass = (n: AtlasNode) => passes(filter, n);
  const { columns, edges, count } = atlasColumns(view, focus, sel, pass, exp);
  const slot = new Map(KINDS.flatMap((k, col) => columns[k].map((n, row) => [n.id, at(col, row)] as const)));
  const shown = KINDS.flatMap((k) => columns[k]);
  const selected = sel ? known.get(sel) : undefined;
  const current = mode ?? (wide ? "map" : "list");
  const name = (id: string) => known.get(id)?.name ?? id;

  const href = (next: Record<string, string | null>) => {
    const q = new URLSearchParams(params.toString());
    for (const [k, v] of Object.entries(next)) {
      if (v) { q.set(k, v); } else { q.delete(k); }
    }
    return `${pathname}?${q}`;
  };
  // D4: selection is replace, focus is push; neither touches the viewport.
  // Any other navigation clears the last expand/collapse message, so it never reads as current.
  const select = (id: string) => { setSaid(""); router.replace(href({ sel: id }), { scroll: false }); };
  const focusOn = (id: string) => {
    // A new focus is a new scope: expansions stay in the pushed-from URL, so Back restores them.
    const to = href({ sel: id, focus: id, trail: [...trail, ...(focus ? [focus] : [])].join(",") || null, exp: null });
    setSaid("");
    pushed.current.push(to);
    router.push(to, { scroll: false });
  };
  // D4: filter changes are replace; a search result is a focus entry (push) and moves keyboard focus to the panel.
  const setFilter = (next: Record<string, string | null>) => { router.replace(href(next), { scroll: false }); };
  const enter = (id: string) => { if (id === focus) { select(id); } else { focusOn(id); } document.getElementById("atlas-panel")?.focus(); };
  const parent = trail.at(-1) ?? null;
  const collapse = () => {
    // After browser Back the current URL is no longer the last push: replace instead of leaving.
    if (pushed.current.at(-1) === `${pathname}?${params}`) {
      pushed.current.pop();
      router.back();
    } else {
      pushed.current = [];
      router.replace(href({ sel: focus, focus: parent, trail: trail.slice(0, -1).join(",") || null, exp: null }), { scroll: false });
    }
  };
  // D4: expansion is replace. All neighbors are in the view data, so there is nothing to load yet.
  const expand = (id: string) => {
    const next = [...exp, id];
    // Count what the 200-node cap actually admits, and say how many it left out.
    const after = atlasColumns(view, focus, sel, pass, next, false).visible;
    const added = around.filter((n) => after.has(n.id) && !base.has(n.id)).length;
    router.replace(href({ exp: next.join(",") }), { scroll: false });
    setSaid(`‘${name(id)}’ 연결 ${added}개를 펼쳤습니다.${added < more ? ` 표시 상한 때문에 ${more - added}개는 표시하지 않았습니다.` : ""} 기존 대상의 위치는 그대로입니다.`);
  };
  const fold = (id: string) => {
    const next = collapseExpansion(view, focus, sel, exp, id, pass);
    router.replace(href({ exp: next.exp.join(",") || null, sel: next.sel }), { scroll: false });
    setSaid(`‘${name(id)}’ 연결을 접었습니다.${next.moved ? ` 선택한 대상이 숨겨져 선택을 ‘${name(id)}’에 두었습니다.` : ""}`);
    if (next.moved) { document.getElementById("atlas-panel")?.focus(); }
  };
  const farOf = (e: AtlasEdge) => (e.from === sel || (e.to !== sel && e.from === focus) ? e.to : e.from);
  const labelY = labelOffsets(edges.map(farOf), H);
  const pan = (dx: number, dy: number) => { setVp((v) => ({ ...v, x: v.x + dx, y: v.y + dy })); };
  const zoom = (z: number) => { setVp((v) => ({ ...v, zoom: Math.min(2, Math.max(0.5, z)) })); };

  // Neighbors an expansion keeps on the map once the selection moves on, and those a filter hides.
  const around = selected ? [...new Set(neighbors(view, selected.id))].flatMap((id) => known.get(id) ?? []) : [];
  // Same selection reservation as the map, without the selection's automatic 1-hop.
  const base = atlasColumns(view, focus, sel, pass, exp, false).visible;
  const more = around.filter((n) => !base.has(n.id) && pass(n)).length;
  const blocked = around.filter((n) => !pass(n)).length;
  const open = selected !== undefined && exp.includes(selected.id);

  const nodeButton = (id: string, extra = "") => {
    const n = known.get(id);
    if (!n) { return null; }
    const on = id === sel;
    return (
      <button type="button" aria-pressed={on} onClick={() => { select(id); }}
        className={`rounded-lg px-3 text-left text-text ${on ? "border-2 border-primary bg-selected" : "border border-muted bg-elevated hover:bg-selected"} ${extra}`}>
        <span className="block text-xs">{KIND_LABEL[n.kind]} · {EVIDENCE_LABEL[n.evidence]}{on ? " · 선택됨" : ""}</span>
        <span className="block text-base font-semibold leading-snug">{n.name}</span>
      </button>
    );
  };

  return (
    <section aria-labelledby="atlas-title" className="lg:grid lg:grid-cols-[1fr_320px]">
      <div className="min-w-0">
        <h2 id="atlas-title" className="px-4">지식 지도</h2>
        <p className="m-0 px-4 text-sm">초점: 전체 기능{[...trail, ...(focus ? [focus] : [])].map((id) => ` › ${name(id)}`).join("")} · 표시 {count}개{filtered ? " · 필터 적용 중" : ""}</p>
        <p role="status" className={notice ? "m-0 px-4 text-sm" : "sr-only"}>{notice}</p>
        <p role="status" className="m-0 px-4 text-sm">{said}</p>
        {exp.length > 0 && (
          <div role="group" aria-label="펼친 연결" className="flex flex-wrap items-center gap-2 px-4 pt-2 text-sm">
            <span>펼친 연결 {exp.length}개:</span>
            {exp.map((id) => <button key={id} type="button" className={button} onClick={() => { fold(id); }}>연결 접기 · {name(id)}</button>)}
          </div>
        )}
        {count === 0 && filtered && <p role="status" className="m-0 px-4 text-sm">현재 필터에 맞는 대상이 없습니다. 필터를 초기화하면 다시 표시됩니다.</p>}
        <div className="flex flex-wrap items-end gap-x-4 gap-y-2 px-4 pt-2">
          <a href="#atlas-panel" className="sr-only focus:not-sr-only">선택한 대상으로 건너뛰기</a>
          <AtlasSearch view={view} filter={filter} onEnter={enter} />
          <AtlasFilters filter={filter} onChange={setFilter} />
        </div>
        <div role="group" aria-label="지도 조작" className="flex flex-wrap gap-2 border-b border-border px-4 py-2">
          <button type="button" className={button} aria-pressed={current === "map"} onClick={() => { setMode("map"); }}>지도</button>
          <button type="button" className={button} aria-pressed={current === "list"} onClick={() => { setMode("list"); }}>목록</button>
          {current === "map" && (
            <>
              <button type="button" className={button} aria-label="위로 이동" onClick={() => { pan(0, 96); }}>↑</button>
              <button type="button" className={button} aria-label="아래로 이동" onClick={() => { pan(0, -96); }}>↓</button>
              <button type="button" className={button} aria-label="왼쪽으로 이동" onClick={() => { pan(96, 0); }}>←</button>
              <button type="button" className={button} aria-label="오른쪽으로 이동" onClick={() => { pan(-96, 0); }}>→</button>
              <button type="button" className={button} aria-label="축소" onClick={() => { zoom(vp.zoom - 0.25); }}>−</button>
              <button type="button" className={button} aria-label="확대" onClick={() => { zoom(vp.zoom + 0.25); }}>+</button>
              <button type="button" className={button} onClick={() => { setVp({ x: 0, y: 0, zoom: 1 }); }}>처음 위치 · {Math.round(vp.zoom * 100)}%</button>
            </>
          )}
          {focus && <button type="button" className={button} onClick={collapse}>초점 접기 (→ {parent ? name(parent) : "전체 기능"})</button>}
        </div>
        {current === "map" ? (
          <div
            className="relative h-[480px] cursor-grab touch-none overflow-clip bg-surface"
            onPointerDown={(e) => {
              if ((e.target as HTMLElement).closest("button")) { return; }
              drag.current = { x: e.clientX, y: e.clientY };
              e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerMove={(e) => {
              if (!drag.current) { return; }
              pan(e.clientX - drag.current.x, e.clientY - drag.current.y);
              drag.current = { x: e.clientX, y: e.clientY };
            }}
            onPointerUp={() => { drag.current = null; }}
          >
            <div className="absolute left-0 top-0 origin-top-left transition-transform duration-150 motion-reduce:transition-none"
              style={{ transform: `translate(${vp.x}px, ${vp.y}px) scale(${vp.zoom})` }}>
              <svg width={1} height={1} className="absolute left-0 top-0 overflow-visible" aria-hidden="true">
                {edges.map((e, i) => {
                  const a = slot.get(e.from);
                  const b = slot.get(e.to);
                  if (!a || !b) { return null; }
                  const [l, r] = a.x <= b.x ? [a, b] : [b, a];
                  const x1 = l.x + W;
                  const x2 = l.x === r.x ? r.x + W : r.x;
                  const bow = l.x === r.x ? x1 + 48 : (x1 + x2) / 2;
                  const far = farOf(e) === e.to ? b : a;
                  return (
                    <g key={`${e.from}-${e.to}`}>
                      <path d={`M${x1},${l.y + H / 2} C${bow},${l.y + H / 2} ${bow},${r.y + H / 2} ${x2},${r.y + H / 2}`}
                        fill="none" stroke="var(--color-muted)" strokeWidth={2} strokeDasharray={e.verified ? undefined : "8 5"} />
                      {/* Each far node has its own label slots, so labels sharing a node never overlap. */}
                      <text x={far.x + W / 2} y={far.y + (labelY[i] ?? -6)} textAnchor="middle" fontSize={12}
                        fill="var(--color-text)" stroke="var(--color-surface)" strokeWidth={4} paintOrder="stroke">
                        {RELATION[e.relation]} · {e.verified ? "근거 확인" : "추론"}
                      </text>
                    </g>
                  );
                })}
              </svg>
              {shown.map((n) => {
                const p = slot.get(n.id);
                return p && <div key={n.id} className="absolute" style={{ left: p.x, top: p.y, width: W, height: H }}>{nodeButton(n.id, "h-full w-full")}</div>;
              })}
            </div>
          </div>
        ) : (
          <div className="p-4">
            {KINDS.filter((k) => columns[k].length > 0).map((k) => (
              <div key={k}>
                <h3 className="text-base">{KIND_LABEL[k]} {columns[k].length}개</h3>
                <ul className="m-0 list-none space-y-2 p-0">{columns[k].map((n) => <li key={n.id}>{nodeButton(n.id, "min-h-11 w-full py-1")}</li>)}</ul>
              </div>
            ))}
            <h3 className="text-base">관계 {edges.length}개</h3>
            {edges.length === 0 ? <p className="text-sm">대상을 선택하면 직접 연결된 관계가 나타납니다.</p> : (
              <ul className="m-0 space-y-1 pl-5 text-sm">
                {edges.map((e) => <li key={`${e.from}-${e.to}`}>{name(e.from)} → {RELATION[e.relation]}({e.verified ? "근거 확인" : "추론"}) → {name(e.to)}</li>)}
              </ul>
            )}
          </div>
        )}
      </div>
      <aside id="atlas-panel" tabIndex={-1} aria-labelledby="panel-title" className="border-t border-border p-4 lg:border-l lg:border-t-0">
        {!selected ? (
          <>
            <h2 id="panel-title">선택한 대상</h2>
            <p>기능을 선택하면 직접 연결된 기술·모듈만 펼쳐집니다. 선택은 지도를 움직이지 않습니다.</p>
          </>
        ) : (
          <>
            <p className="m-0 text-sm">{KIND_LABEL[selected.kind]}</p>
            <h2 id="panel-title">{selected.name}</h2>
            {!passes(filter, selected) && (
              <p className="text-sm">
                이 대상은 현재 필터 때문에 지도와 목록에서 숨겨져 있습니다.{" "}
                <button type="button" className={button} onClick={() => { setFilter({ kind: null, ev: null }); }}>필터 해제</button>
              </p>
            )}
            <p>{selected.summary}</p>
            <p className="text-sm">{EVIDENCE_LABEL[selected.evidence]} · 코드 근거 {selected.references}개 · snapshot {view.project.snapshotId} 기준</p>
            <ul className="m-0 list-none space-y-2 p-0">
              {view.edges.filter((e) => e.from === selected.id || e.to === selected.id).map((e) => {
                const other = e.from === selected.id ? e.to : e.from;
                return (
                  <li key={`${e.from}-${e.to}`}>
                    <button type="button" className={`${button} w-full text-left font-normal`} onClick={() => { select(other); }}>
                      {e.from === selected.id ? "→" : "←"} {RELATION[e.relation]} · {e.verified ? "근거 확인" : "추론"} · {name(other)}
                    </button>
                  </li>
                );
              })}
            </ul>
            {passes(filter, selected) && (open || more > 0 || blocked > 0) && (
              <p className="text-sm">
                {/* One toggle keeps keyboard focus across expand and collapse. */}
                {(open || more > 0) && (
                  <button type="button" className={button} onClick={() => { if (open) { fold(selected.id); } else { expand(selected.id); } }}>
                    {open ? "연결 접기" : `연결 더 보기 (${more}개)`}
                  </button>
                )}
                {blocked > 0 && <span> 필터로 {blocked}개 숨김</span>}
              </p>
            )}
            {focus !== selected.id && <button type="button" className="button mt-4" onClick={() => { focusOn(selected.id); }}>이 대상으로 집중</button>}
          </>
        )}
      </aside>
    </section>
  );
}
