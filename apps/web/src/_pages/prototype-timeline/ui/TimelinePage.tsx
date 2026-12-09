import Link from "next/link";
import { connection } from "next/server";
import { Fragment, type ReactNode } from "react";
import { ContextBar, one, pickState, requirePrototype, StateSwitcher } from "@/shared/prototype";
import { ReturnFocus } from "./ReturnFocus";
import { type Claim, compare, displayPeriod, type Entry, group, LARGE, overlap, periodLabel, placeBar, type ProjectCase, SMALL, type Sort } from "../model/timeline";

type Query = Record<string, string | string[] | undefined>;
const BASE = "/prototype/timeline";
const KEYS = ["set", "view", "sort", "tech", "win", "sel", "cmp", "ev", "state"] as const;
const STATES = [{ slug: "retracted", label: "접근 철회(sample-shop)" }, { slug: "claim-deleted", label: "선택한 Claim 삭제" }];
const WINDOW = 8;
const AXES: [keyof Claim["axes"], string][] = [["self_report", "자기보고"], ["repository_observation", "저장소 관찰"], ["attribution", "기여"], ["claim_support", "명제 근거"], ["conflict", "상충"]];
const link = "text-primary underline";
const chip = "inline-flex min-h-11 items-center rounded px-2";

function hrefOf(q: Record<string, string>, patch: Record<string, string>) {
  const next = new URLSearchParams(Object.entries({ ...q, ...patch }).filter(([, v]) => v));
  const s = next.toString();
  return s ? `${BASE}?${s}` : BASE;
}

// Withdrawn access removes the evidence and every count/label that implies it; self-reports stay.
function applyState(entries: Entry[], state: string | null) {
  if (state === "retracted") {
    return entries.map((e) => (e.cases.some((c) => c.access === "ok" && c.project === "sample-shop")
      ? { ...e, codeObserved: undefined, conflict: "none" as const, cases: e.cases.map((c): ProjectCase => (c.access === "ok" && c.project === "sample-shop" ? { access: "unavailable" } : c)), claims: e.claims.map((c) => ({ ...c, axes: { self_report: c.axes.self_report } })) }
      : e));
  }
  if (state === "claim-deleted") return entries.map((e) => ({ ...e, claims: e.claims.filter((c) => c.id !== "c1") }));
  return entries;
}

function Cases({ cases }: { cases: ProjectCase[] }) {
  if (!cases.length) return <p className="text-muted">연결된 프로젝트 사례 없음</p>;
  return <ul>{cases.map((c, i) => <li key={i}>{c.access === "ok" ? <>{c.project} · <code>{c.sha.slice(0, 7)}</code>{c.subpath ? ` · ${c.subpath}` : ""}</> : "접근할 수 없음 — 저장소 설치 범위를 확인하면 다시 볼 수 있습니다"}</li>)}</ul>;
}

function Axes({ claim }: { claim: Claim }) {
  return (
    <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-3 text-sm">
      {AXES.map(([axis, label]) => <Fragment key={axis}><dt className="text-muted">{label}</dt><dd className="m-0">{claim.axes[axis] ?? (axis === "conflict" ? "없음" : "근거 미확인")}</dd></Fragment>)}
    </dl>
  );
}

function Item({ e, href, selected }: { e: Entry; href: string; selected: boolean }) {
  const p = displayPeriod(e);
  const flags = [e.correction && "정정됨", e.conflict === "open" && "상충, 두 값 보기", !p && e.aiCandidate && "AI 기간 후보만 있음(검토 전)"].filter(Boolean);
  return (
    <Link data-entry={e.id} href={href} aria-current={selected ? "true" : undefined} className={`block min-h-11 rounded px-2 py-1 text-text no-underline ${selected ? "bg-selected font-semibold" : "hover:bg-selected"}`}>
      {e.title}
      <span className={`block text-sm ${selected ? "text-text" : "text-muted"}`}>{periodLabel(p)} · {e.tech.join(", ")}{e.claims.length ? ` · Claim ${e.claims.length}개` : ""}{flags.length ? ` · ${flags.join(" · ")}` : ""}</span>
    </Link>
  );
}

export async function TimelinePage({ searchParams }: { searchParams: Promise<Query> }) {
  await connection();
  requirePrototype();
  const raw = await searchParams;
  const q = Object.fromEntries(KEYS.map((k) => [k, one(raw[k]) ?? ""])) as Record<(typeof KEYS)[number], string>;
  const state = pickState(q.state, STATES.map((s) => s.slug));
  const all = applyState(q.set === "l" ? LARGE : SMALL, state);
  const sort: Sort = q.sort === "recent" || q.sort === "project" ? q.sort : "time";
  const view = q.view === "list" ? "list" : "timeline";
  const shown = q.tech ? all.filter((e) => e.tech.includes(q.tech)) : all;
  const groups = group(shown, sort);
  const to = (patch: Record<string, string>) => hrefOf(q, patch);

  // Selection survives view/filter changes; a deleted claim falls back to its experience, then to the start.
  let notice: ReactNode = null;
  let selected = all.find((e) => e.id === q.sel || e.claims.some((c) => c.id === q.sel));
  if (q.sel && !selected) {
    selected = q.sel === "c1" ? all.find((e) => e.id === "e1") : undefined;
    notice = selected ? "선택한 Claim이 삭제되어 상위 경험으로 이동했습니다." : "선택한 항목을 찾을 수 없어 처음으로 돌아왔습니다.";
  } else if (selected && !shown.includes(selected)) {
    notice = <>선택한 경험이 필터로 숨겨졌습니다. <Link className={link} href={to({ tech: "" })}>필터 해제</Link></>;
  }
  const evidence = selected?.claims.find((c) => c.id === q.ev);
  const itemHref = (e: Entry) => `${to({ sel: e.id, ev: "" })}#detail`;

  const years = shown.flatMap((e) => { const p = displayPeriod(e); return [p?.start?.year, p?.end !== "ongoing" ? p?.end?.year : undefined]; }).filter((y): y is number => !!y);
  const max = Math.max(...years, 2024);
  const min = Math.min(...years, max);
  const from = Math.min(Math.max(Number(q.win) || max - WINDOW + 1, min), max - WINDOW + 1);
  const ticks = Array.from({ length: WINDOW }, (_, i) => from + i);
  const placed = [...groups.years.flatMap((g) => g.entries), ...groups.partial].map((e) => ({ e, bar: placeBar(displayPeriod(e), from, from + WINDOW - 1) }));

  const unknownGroup = (
    <details open className="mt-4 rounded border border-border p-2">
      <summary className="min-h-11 cursor-pointer py-2 font-semibold">기간 알 수 없음 ({groups.unknown.length}) — 시간축에 배치하지 않음</summary>
      <ul className="m-0 list-none p-0">{groups.unknown.map((e) => <li key={e.id}><Item e={e} href={itemHref(e)} selected={e === selected} /></li>)}</ul>
    </details>
  );
  const list = (
    <div className={view === "timeline" ? "md:hidden" : undefined}>
      {groups.years.map((g) => <section key={g.year} aria-label={`${g.year}년 시작`}><h3 className="mb-1 mt-4 text-base">{g.year}년 시작</h3><ul className="m-0 list-none p-0">{g.entries.map((e) => <li key={e.id}><Item e={e} href={itemHref(e)} selected={e === selected} /></li>)}</ul></section>)}
      {groups.partial.length ? <section aria-label="시작만 또는 끝만 알려짐"><h3 className="mb-1 mt-4 text-base">시작만/끝만 알려짐</h3><ul className="m-0 list-none p-0">{groups.partial.map((e) => <li key={e.id}><Item e={e} href={itemHref(e)} selected={e === selected} /></li>)}</ul></section> : null}
    </div>
  );
  const axis = view === "timeline" && (
    <div className="hidden md:block">
      <nav aria-label="구간 이동" className="flex gap-4 text-sm">
        {from > min ? <Link className={`${chip} ${link}`} href={to({ win: String(from - WINDOW) })}>이전 구간</Link> : null}
        <span className={chip}>{from}–{from + WINDOW - 1}년 구간</span>
        {from + WINDOW - 1 < max ? <Link className={`${chip} ${link}`} href={to({ win: String(from + WINDOW) })}>다음 구간</Link> : null}
      </nav>
      <div aria-hidden="true" className="ml-[12rem] grid text-xs text-muted" style={{ gridTemplateColumns: `repeat(${WINDOW}, minmax(0, 1fr))` }}>{ticks.map((y) => <span key={y} className="overflow-hidden border-l border-border pl-1">{y}</span>)}</div>
      <ul className="m-0 list-none p-0">
        {placed.filter(({ bar }) => bar).map(({ e, bar }) => (
          <li key={e.id} className="grid grid-cols-[12rem_1fr] items-center gap-0 border-t border-border">
            <Item e={e} href={itemHref(e)} selected={e === selected} />
            <div aria-hidden="true" className="relative h-10">
              <span className={`absolute top-1 h-4 rounded border-2 border-primary ${bar!.open ? "border-dashed" : "bg-selected"}`} style={{ left: `${bar!.left}%`, width: `${bar!.width}%` }} />
              {bar!.before ? <span className="absolute bottom-0 left-0 text-xs">◀ 이전부터 계속</span> : null}
              {bar!.after ? <span className="absolute bottom-0 right-0 text-xs">이후로 계속 ▶</span> : null}
            </div>
          </li>
        ))}
      </ul>
      <p className="text-sm text-muted">이 구간 밖 {placed.filter(({ bar }) => !bar).length}개 · 막대 위치는 시간만 나타냅니다.</p>
    </div>
  );

  const others = selected ? all.filter((e) => e !== selected && e.tech.some((t) => selected!.tech.includes(t))).slice(0, 3) : [];
  const detail = evidence && selected ? (
    <>
      <h2 id="detail-title">근거: {evidence.text}</h2>
      <p>원문 위치(합성): sample-profile.md · 1쪽 · 문자 120–164</p>
      <p role={evidence.hashOk ? undefined : "status"}>{evidence.hashOk ? "원문 hash 일치" : "원문이 바뀜, 재검토 필요 — 이전 판정을 현재 판정으로 쓰지 않습니다."}</p>
      <Axes claim={evidence} />
      <p><a className={link} href={`${to({ ev: "" })}#focus-${selected.id}`}>시간축으로 돌아가기</a></p>
    </>
  ) : selected ? (
    <>
      <h2 id="detail-title">{selected.title}</h2>
      <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-3 text-sm">
        <dt className="text-muted">표시 기간</dt><dd className="m-0">{periodLabel(displayPeriod(selected))}</dd>
        {selected.original ? <><dt className="text-muted">원문</dt><dd className="m-0">{periodLabel(selected.original)}</dd></> : null}
        {selected.correction ? <><dt className="text-muted">사용자 정정</dt><dd className="m-0">{periodLabel(selected.correction)} · 정정됨</dd></> : null}
        {selected.aiCandidate ? <><dt className="text-muted">AI 후보</dt><dd className="m-0">{periodLabel(selected.aiCandidate)} · 후보, 검토 전이라 배치하지 않음</dd></> : null}
        {selected.codeObserved ? <><dt className="text-muted">코드 관찰 시점</dt><dd className="m-0"><code>{selected.codeObserved.sha.slice(0, 7)}</code> · {selected.codeObserved.at} (기간에 쓰지 않음)</dd></> : null}
        {selected.conflict === "open" ? <><dt className="text-muted">상충</dt><dd className="m-0">문서 기간과 코드 관찰 시점이 다릅니다. 어느 쪽이 맞는지 판정하지 않습니다.</dd></> : null}
        <dt className="text-muted">겹침</dt><dd className="m-0">{all.filter((e) => e !== selected && overlap(selected!, e) === "yes").map((e) => e.title).join(", ") || (all.some((e) => e !== selected && overlap(selected!, e) === "unknown") ? "일부 경험과는 판단 불가" : "없음")} · 병행 작업을 뜻하지 않음</dd>
      </dl>
      <h3 className="text-base">프로젝트 사례</h3>
      <Cases cases={selected.cases} />
      <h3 className="text-base">Claim</h3>
      {selected.claims.length ? <ul className="space-y-3">{selected.claims.map((c) => <li key={c.id}>{c.text}<Axes claim={c} /><Link className={`${chip} ${link}`} href={to({ ev: c.id })}>근거 열기</Link></li>)}</ul> : <p className="text-muted">근거 미확인</p>}
      <h3 className="text-base">이 기술이 쓰인 경험</h3>
      <ul>{selected.tech.map((t) => <li key={t}><Link className={`${chip} ${link}`} href={to({ tech: t })}>{t}</Link></li>)}</ul>
      {others.length ? <><h3 className="text-base">나란히 비교</h3><ul>{others.map((e) => <li key={e.id}><Link className={`${chip} ${link}`} href={`${to({ cmp: `${selected!.id},${e.id}` })}#compare`}>{e.title}와 비교</Link></li>)}</ul></> : null}
    </>
  ) : <p>경험을 고르면 기간 출처·근거·프로젝트 사례가 여기에 보입니다.</p>;

  const cols = q.cmp ? compare(all, q.cmp.split(",")) : [];
  const nav = (label: string, items: [string, string, Record<string, string>][]) => (
    <div className="flex flex-wrap items-center gap-x-1 text-sm"><span>{label}:</span>{items.map(([key, text, patch]) => <Link key={key} className={`${chip} ${link}`} aria-current={Object.entries(patch).slice(0, 1).every(([k, v]) => q[k as (typeof KEYS)[number]] === v) ? "true" : undefined} href={to(patch)}>{text}</Link>)}</div>
  );

  return (
    <>
      <ReturnFocus />
      <ContextBar><strong>Experience Timeline</strong><span>가상 사용자 · 가상 프로젝트 sample-shop/notes/cli</span></ContextBar>
      <main className="max-w-6xl px-4 py-6">
        <h1>경험 시간축</h1>
        <p>날짜 순서는 시간만 나타내며 실력을 비교하지 않습니다.</p>
        <nav aria-label="보기 설정" className="space-y-1">
          {nav("세트", [["s", "TL-S(10)", { set: "" }], ["l", "TL-L(60)", { set: "l", win: "" }]])}
          {nav("보기", [["t", "시간축", { view: "" }], ["list", "목록", { view: "list" }]])}
          {nav("정렬", [["time", "시간순", { sort: "" }], ["recent", "최근순", { sort: "recent" }], ["project", "프로젝트별", { sort: "project" }]])}
          {q.tech ? <p className="text-sm">기술 필터: {q.tech} · <Link className={link} href={to({ tech: "" })}>필터 해제</Link></p> : null}
        </nav>
        {notice ? <p role="status" className="rounded border border-muted p-3">{notice}</p> : null}
        <div className="mt-4 grid gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
          <section aria-labelledby="entries-title"><h2 id="entries-title" className="sr-only">{view === "list" ? "경험 목록" : "경험 시간축"}</h2>{axis}{list}{unknownGroup}</section>
          <aside id="detail" aria-labelledby={selected ? "detail-title" : undefined} aria-label={selected ? undefined : "상세"} className="rounded border border-border bg-surface p-3">{detail}</aside>
        </div>
        {cols.length === 2 ? (
          <section id="compare" aria-labelledby="compare-title" className="mt-6">
            <h2 id="compare-title">사례 비교 — 나란히 보기, 합산하지 않음</h2>
            <div className="grid gap-4 md:grid-cols-2">{cols.map((c) => <div key={c.id} className="rounded border border-border p-3"><h3 className="mt-0 text-base">{c.title}</h3><p>{c.period}</p><Cases cases={c.cases} />{c.claims.map((cl) => <div key={cl.id}><p className="mb-0">{cl.text}</p><Axes claim={cl} /></div>)}</div>)}</div>
            <Link className={`${chip} ${link}`} href={to({ cmp: "" })}>비교 닫기</Link>
          </section>
        ) : null}
        <StateSwitcher base={to({ state: "" })} states={STATES} current={state} />
      </main>
    </>
  );
}
