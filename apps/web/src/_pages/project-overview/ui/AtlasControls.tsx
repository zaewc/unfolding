"use client";

import { type KeyboardEvent, useId, useState } from "react";
import { EVIDENCE_LABEL } from "@/entities/analysis-review";
import { filterParam, KIND_LABEL, KINDS, LEVELS, passes, searchNodes, type AtlasFilter, type ProjectOverviewView } from "../model/view";

const RESULTS = 20;
const button = "min-h-11 rounded border border-muted bg-elevated px-3 text-sm font-semibold text-text hover:bg-selected";

/** Search text stays in component state, out of the URL. Results only list matches; choosing one is a focus entry. */
export function AtlasSearch({ view, filter, onEnter }: { view: ProjectOverviewView; filter: AtlasFilter; onEnter: (id: string) => void }) {
  const [q, setQ] = useState("");
  const input = useId();
  const all = searchNodes(view, q);
  const passed = all.filter((n) => passes(filter, n));
  const items = passed.slice(0, RESULTS);
  const enter = (id: string) => { setQ(""); onEnter(id); };
  // Arrow keys move between results; Escape goes back to the input, and in the input clears the query.
  // Key handling stays inside this box; the Atlas registers no document-level shortcuts.
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    const box = e.currentTarget;
    const list = [...box.querySelectorAll<HTMLElement>("[data-result]")];
    const i = list.indexOf(e.target as HTMLElement);
    const field = box.querySelector("input");
    const go = (el: HTMLElement | null | undefined) => { e.preventDefault(); el?.focus(); };
    if (e.key === "ArrowDown") { go(list[i + 1]); }
    else if (e.key === "ArrowUp") { go(i > 0 ? list[i - 1] : field); }
    else if (e.key === "Escape") { if (i >= 0) { go(field); } else if (q) { e.preventDefault(); setQ(""); } }
    else if (e.key === "Enter" && i < 0 && items[0]) { e.preventDefault(); enter(items[0].id); }
  };
  const hidden = all.length - passed.length;
  return (
    <div className="min-w-0 grow basis-60" onKeyDown={keys}>
      <label htmlFor={input} className="text-sm font-semibold">지도에서 찾기 (이름·유형)</label>
      <input id={input} type="search" value={q} autoComplete="off" onChange={(e) => { setQ(e.target.value); }}
        className="min-h-11 w-full rounded border border-muted bg-background px-3 text-base text-text" />
      <p role="status" className={q.trim() ? "m-0 mt-1 text-sm" : "sr-only"}>
        {!q.trim() ? "" : all.length === 0 ? `‘${q.trim()}’와 일치하는 대상이 없습니다.`
          : `결과 ${passed.length}개${passed.length > RESULTS ? ` 중 ${RESULTS}개 표시` : ""}${hidden > 0 ? ` · 필터로 ${hidden}개 숨김` : ""}`}
      </p>
      {items.length > 0 && (
        <ul aria-label="검색 결과" className="m-0 mt-1 max-h-80 list-none space-y-1 overflow-auto p-0">
          {items.map((n) => (
            <li key={n.id}>
              <button type="button" data-result onClick={() => { enter(n.id); }} className={`${button} w-full text-left`}>
                {KIND_LABEL[n.kind]} · {n.name} <span className="font-normal">({EVIDENCE_LABEL[n.evidence]}) · 집중</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** D4 `kind`/`ev` filters. One value per group stays on; null in onChange removes the param. */
export function AtlasFilters({ filter, onChange }: { filter: AtlasFilter; onChange: (next: Record<string, string | null>) => void }) {
  const active = filter.kinds.size < KINDS.length || filter.levels.size < LEVELS.length;
  const set = (key: string, value: string | null | undefined) => { if (value !== undefined) { onChange({ [key]: value }); } };
  return (
    // Escape closes this temporary surface and returns focus to its summary.
    <details className="w-full" onKeyDown={(e) => {
      if (e.key === "Escape" && e.currentTarget.open) {
        e.currentTarget.open = false;
        e.currentTarget.querySelector("summary")?.focus();
      }
    }}>
      <summary className="inline-flex min-h-11 min-w-11 cursor-pointer items-center text-sm font-semibold">필터{active ? " (적용 중)" : ""}</summary>
      <div className="flex flex-wrap items-start gap-4 py-2 text-sm">
        <fieldset className="m-0 flex flex-wrap gap-3 border-0 p-0">
          <legend className="mb-1 font-semibold">유형</legend>
          {KINDS.map((k) => (
            <label key={k} className="inline-flex min-h-11 items-center gap-2">
              <input type="checkbox" checked={filter.kinds.has(k)} onChange={() => { set("kind", filterParam(filter.kinds, KINDS, k)); }} />
              {KIND_LABEL[k]}
            </label>
          ))}
        </fieldset>
        <fieldset className="m-0 flex flex-wrap gap-3 border-0 p-0">
          <legend className="mb-1 font-semibold">근거 수준</legend>
          {LEVELS.map((l) => (
            <label key={l} className="inline-flex min-h-11 items-center gap-2">
              <input type="checkbox" checked={filter.levels.has(l)} onChange={() => { set("ev", filterParam(filter.levels, LEVELS, l)); }} />
              {EVIDENCE_LABEL[l]}
            </label>
          ))}
        </fieldset>
        {active && <button type="button" className={button} onClick={() => { onChange({ kind: null, ev: null }); }}>필터 초기화</button>}
      </div>
    </details>
  );
}
