"use client";

import { type KeyboardEvent, useId, useState } from "react";
import { evidenceText, kindLabel, type EvidenceLevel, type NodeKind, type ProtoNode } from "@/entities/knowledge-graph";
import { type Graph, KINDS, LEVELS, search } from "../model/graph";

const RESULTS = 20;
const button = "min-h-11 rounded border border-muted bg-elevated px-3 text-sm font-semibold text-text hover:bg-selected";

// Arrow keys move between result buttons; Escape returns to the input. Typing never triggers shortcuts.
function moveFocus(e: KeyboardEvent<HTMLElement>, input: string) {
  const items = [...(e.currentTarget.closest("[data-search]")?.querySelectorAll<HTMLElement>("[data-result]") ?? [])];
  const i = items.indexOf(e.target as HTMLElement);
  const go = (el: HTMLElement | null | undefined) => {
    e.preventDefault();
    el?.focus();
  };
  if (e.key === "ArrowDown") {
    go(items[i + 1]);
  } else if (e.key === "ArrowUp") {
    go(i > 0 ? items[i - 1] : document.getElementById(input));
  } else if (e.key === "Escape" && i >= 0) {
    go(document.getElementById(input));
  }
}

export function Search({ g, pass, onEnter }: { g: Graph; pass: (n: ProtoNode) => boolean; onEnter: (id: string) => void }) {
  const [q, setQ] = useState("");
  const input = useId();
  const all = search(g, q);
  const passed = all.filter(pass);
  const items = passed.slice(0, RESULTS);
  const enter = (id: string) => {
    setQ("");
    onEnter(id);
  };
  return (
    <div data-search className="relative min-w-0 grow basis-60" onKeyDown={(e) => { moveFocus(e, input); }}>
      <label htmlFor={input} className="sr-only">대상 검색 (이름 또는 유형)</label>
      <input
        id={input}
        type="search"
        value={q}
        placeholder="이름·유형으로 검색"
        autoComplete="off"
        onChange={(e) => { setQ(e.target.value); }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && items[0]) {
            e.preventDefault();
            enter(items[0].id);
          }
        }}
        className="min-h-11 w-full rounded border border-muted bg-background px-3 text-text"
      />
      <p role="status" className={q.trim() ? "m-0 mt-1 text-sm" : "sr-only"}>
        {!q.trim() ? "" : all.length === 0 ? `‘${q.trim()}’와 일치하는 대상이 없습니다.` : `결과 ${passed.length}개${passed.length > RESULTS ? ` 중 ${RESULTS}개 표시` : ""}${all.length > passed.length ? ` · 필터로 ${all.length - passed.length}개 숨김` : ""}`}
      </p>
      {items.length > 0 && (
        <ul aria-label="검색 결과" className="m-0 mt-1 max-h-80 list-none space-y-1 overflow-auto p-0">
          {items.map((n) => (
            <li key={n.id}>
              <button type="button" data-result onClick={() => { enter(n.id); }} className={`${button} w-full text-left`}>
                {kindLabel[n.kind]} · {n.name} <span className="font-normal">({evidenceText[n.evidence]}) · 집중</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function Filters({ kinds, levels, onChange }: {
  kinds: Set<NodeKind>; levels: Set<EvidenceLevel>; onChange: (next: { kind?: NodeKind[]; ev?: EvidenceLevel[] }) => void;
}) {
  const active = kinds.size < KINDS.length || levels.size < LEVELS.length;
  const toggle = <T extends string>(set: Set<T>, all: T[], v: T) => all.filter((x) => (x === v ? !set.has(x) : set.has(x)));
  return (
    <details className="w-full">
      <summary className="inline-flex min-h-11 cursor-pointer items-center text-sm font-semibold">필터{active ? " (적용 중)" : ""}</summary>
      <div className="flex flex-wrap items-start gap-4 py-2 text-sm">
        <fieldset className="m-0 flex flex-wrap gap-3 border-0 p-0">
          <legend className="mb-1 font-semibold">유형</legend>
          {KINDS.map((k) => (
            <label key={k} className="inline-flex min-h-11 items-center gap-2">
              <input type="checkbox" checked={kinds.has(k)} onChange={() => { onChange({ kind: toggle(kinds, KINDS, k) }); }} />
              {kindLabel[k]}
            </label>
          ))}
        </fieldset>
        <fieldset className="m-0 flex flex-wrap gap-3 border-0 p-0">
          <legend className="mb-1 font-semibold">근거 수준 (노드·관계)</legend>
          {LEVELS.map((l) => (
            <label key={l} className="inline-flex min-h-11 items-center gap-2">
              <input type="checkbox" checked={levels.has(l)} onChange={() => { onChange({ ev: toggle(levels, LEVELS, l) }); }} />
              {evidenceText[l]}
            </label>
          ))}
        </fieldset>
        {active && <button type="button" className={button} onClick={() => { onChange({ kind: KINDS, ev: LEVELS }); }}>필터 초기화</button>}
      </div>
    </details>
  );
}
