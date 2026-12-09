// #442 synthetic fixture for the Experience Timeline prototype (#187 G2 contract). Invented user and
// projects (sample-shop / sample-notes / sample-cli); no real resume, repository or person data.
export interface PartialDate { year: number; month?: number }
export interface PeriodValue { start?: PartialDate; end?: PartialDate | "ongoing" }
export type Axis = "self_report" | "repository_observation" | "attribution" | "claim_support" | "conflict";
export interface Claim { id: string; text: string; hashOk: boolean; axes: Partial<Record<Axis, string>> }
export type ProjectCase = { access: "ok"; project: string; sha: string; subpath?: string } | { access: "unavailable" };
export interface Entry {
  id: string;
  title: string;
  original?: PeriodValue;
  aiCandidate?: PeriodValue; // never placed on the axis until reviewed
  correction?: PeriodValue; // display value wins over the original
  codeObserved?: { sha: string; at: string }; // separate mark, never fills the period
  conflict: "none" | "open" | "resolved_by_user";
  tech: string[];
  cases: ProjectCase[];
  claims: Claim[];
}

const ok = (project: string, sha: string, subpath?: string): ProjectCase => ({ access: "ok", project, sha, subpath });
const claim = (id: string, text: string, axes: Claim["axes"], hashOk = true): Claim => ({ id, text, hashOk, axes });
const ym = (year: number, month?: number): PartialDate => (month ? { year, month } : { year });

export const SMALL: Entry[] = [
  { id: "e1", title: "주문 결제 API 작성", original: { start: ym(2021, 3), end: ym(2022, 6) }, codeObserved: { sha: "a1b2c3d4e5", at: "2021-05" }, conflict: "none", tech: ["typescript", "postgres"], cases: [ok("sample-shop", "a1b2c3d4e5", "api/")],
    claims: [claim("c1", "결제 트랜잭션 재시도를 설계했다", { self_report: "자기보고", repository_observation: "코드에서 관찰(a1b2c3d)", attribution: "기여 근거 있음", claim_support: "명제 근거 충족" }),
      claim("c2", "[이름 가림]과 함께 주문 스키마를 정리했다", { self_report: "자기보고", attribution: "공동/일부 기여", claim_support: "근거 부족" })] },
  { id: "e2", title: "노트 동기화 기능", original: { start: ym(2022, 1), end: ym(2022, 9) }, conflict: "none", tech: ["typescript"], cases: [ok("sample-notes", "f6e5d4c3b2")],
    claims: [claim("c3", "오프라인 동기화 충돌 해결을 구현했다", { self_report: "자기보고", repository_observation: "관찰되지 않음", claim_support: "측정 자료 없음" }, false)] },
  { id: "e3", title: "CLI 인자 파서", original: { start: ym(2020), end: ym(2020) }, conflict: "none", tech: ["rust"], cases: [ok("sample-cli", "0a9b8c7d6e")], claims: [] },
  { id: "e4", title: "사내 스터디 발표 자료", conflict: "none", tech: ["postgres"], cases: [], claims: [] },
  { id: "e5", title: "검색 색인 개선", original: { start: ym(2023, 5) }, conflict: "none", tech: ["rust"], cases: [ok("sample-cli", "1b2c3d4e5f")], claims: [] },
  { id: "e6", title: "알림 배치 작업", aiCandidate: { start: ym(2019, 7), end: ym(2019, 12) }, conflict: "none", tech: ["typescript"], cases: [], claims: [] },
  { id: "e7", title: "첫 상품 목록 화면", original: { start: ym(2019), end: ym(2019) }, codeObserved: { sha: "9f8e7d6c5b", at: "2021-02" }, conflict: "open", tech: ["typescript"], cases: [ok("sample-shop", "9f8e7d6c5b", "web/")], claims: [] },
  { id: "e8", title: "메모 내보내기", original: { start: ym(2018, 2), end: ym(2018, 11) }, correction: { start: ym(2018, 4), end: ym(2019, 1) }, conflict: "none", tech: ["typescript"], cases: [ok("sample-notes", "2c3d4e5f6a")], claims: [] },
  { id: "e9", title: "결제 대시보드 유지보수", original: { start: ym(2024, 2), end: "ongoing" }, conflict: "none", tech: ["typescript", "postgres"], cases: [{ access: "unavailable" }], claims: [] },
  { id: "e10", title: "레거시 배포 스크립트", original: { end: ym(2017) }, conflict: "none", tech: ["rust"], cases: [], claims: [] },
];

// TL-L: 60 entries over 2010-2024, deterministic.
export const LARGE: Entry[] = Array.from({ length: 60 }, (_, i) => ({
  id: `l${i + 1}`,
  title: `규모 검사 경험 ${i + 1}`,
  original: i % 20 === 19 ? undefined : { start: ym(2010 + (i % 15), (i % 6) + 1), end: ym(2010 + Math.min(14, (i % 15) + (i % 4)), (i % 6) + 7) },
  conflict: "none" as const,
  tech: [["typescript", "rust", "postgres"][i % 3]],
  cases: [ok(["sample-shop", "sample-notes", "sample-cli"][i % 3], `${(1000000 + i).toString(16)}abc`)],
  claims: [],
}));

export const displayPeriod = (e: Entry) => e.correction ?? e.original ?? null;

export function periodState(p: PeriodValue | null) {
  if (!p || (!p.start && !p.end)) {return "unknown";}
  if (p.end === "ongoing") {return "ongoing";}
  if (!p.end) {return "start_only";}
  if (!p.start) {return "end_only";}
  return "explicit";
}

// Precision stays as written: a year-only date never gains a month.
export const dateLabel = (d: PartialDate) => (d.month ? `${d.year}년 ${d.month}월` : `${d.year}년`);
export function periodLabel(p: PeriodValue | null) {
  const start = p?.start;
  const end = p?.end;
  if (start && end) {
    return `${dateLabel(start)} – ${end === "ongoing" ? "진행 중" : dateLabel(end)}`;
  }
  if (start) {
    return `${dateLabel(start)}부터 · 시작만 알려짐`;
  }
  if (end && end !== "ongoing") {
    return `${dateLabel(end)}까지 · 끝만 알려짐`;
  }
  return "기간 알 수 없음";
}

// Month index range covered by a fully bounded period; null when either side is unknown or ongoing.
function span(p: PeriodValue | null): [number, number] | null {
  const start = p?.start;
  const end = p?.end;
  if (!start || !end || end === "ongoing") {
    return null;
  }
  return [start.year * 12 + (start.month ?? 1) - 1, end.year * 12 + (end.month ?? 12) - 1];
}

// Overlap is computed only when both bounds of both entries are known; otherwise "unknown", never "yes".
export function overlap(a: Entry, b: Entry): "yes" | "no" | "unknown" {
  const x = span(displayPeriod(a));
  const y = span(displayPeriod(b));
  if (!x || !y) {
    return "unknown";
  }
  return x[0] <= y[1] && y[0] <= x[1] ? "yes" : "no";
}

export type Sort = "time" | "recent" | "project";
// Year groups by start year, then a partial group (start/end only) and an unknown group. Order is a view
// choice, never a rank. AI candidates are not placed (no reviewed period means unknown).
export function group(entries: Entry[], sort: Sort) {
  const years = new Map<number, Entry[]>();
  const partial: Entry[] = [];
  const unknown: Entry[] = [];
  for (const e of entries) {
    const p = displayPeriod(e);
    const s = periodState(p);
    const year = p?.start?.year;
    if (s === "unknown") {
      unknown.push(e);
    } else if (s === "start_only" || s === "end_only" || year === undefined) {
      partial.push(e);
    } else {
      years.set(year, [...(years.get(year) ?? []), e]);
    }
  }
  const project = (e: Entry) => (e.cases[0]?.access === "ok" ? e.cases[0].project : "~");
  const order = (list: Entry[]) => (sort === "project" ? [...list].sort((a, b) => project(a).localeCompare(project(b))) : list);
  const keys = [...years.keys()].sort((a, b) => (sort === "recent" ? b - a : a - b));
  return { years: keys.map((year) => ({ year, entries: order(years.get(year) ?? []) })), partial, unknown };
}

// Bar placement in a folded year window. Ongoing ends at the window edge with "after"; start/end-only get
// a one-month open mark and are never stretched.
export function placeBar(p: PeriodValue | null, from: number, to: number) {
  const s = periodState(p);
  if (!p || s === "unknown") {return null;}
  const lo = from * 12;
  const hi = (to + 1) * 12;
  const idx = (d: PartialDate, edge: "start" | "end") => d.year * 12 + (d.month ?? (edge === "start" ? 1 : 12)) - (edge === "start" ? 1 : 0);
  const a = p.start ? idx(p.start, "start") : idx(p.end as PartialDate, "end") - 1;
  const b = p.end === "ongoing" ? hi : p.end ? idx(p.end, "end") : a + 1;
  if (b <= lo || a >= hi) {return null;}
  const left = Math.max(a, lo);
  const right = Math.min(b, hi);
  return { left: ((left - lo) / (hi - lo)) * 100, width: Math.max(((right - left) / (hi - lo)) * 100, 1), before: a < lo, after: b > hi || p.end === "ongoing", open: s === "start_only" || s === "end_only" };
}

// Two experiences side by side, in the order the user picked. No totals, no ranking; an inaccessible case
// shows no name or SHA.
export function compare(entries: Entry[], ids: string[]) {
  return ids.slice(0, 2).flatMap((id) => entries.filter((e) => e.id === id)).map((e) => ({ id: e.id, title: e.title, period: periodLabel(displayPeriod(e)), cases: e.cases, claims: e.claims }));
}
