import Link from "next/link";
import { EVIDENCE_TEXT, type Evidence, type FeatureFlow, flowHref, flowSelection, type FlowStep, isStep, neighbor, type Relation, ROLE_TEXT, stepEvidence, type TraceDir, usableRefs } from "../model/flow";
import { FocusRescue } from "./FocusRescue";
import { TraceNav } from "./TraceNav";

// Line style carries evidence and the text repeats it; relation kind is written out. Never color alone.
const LINE: Record<Evidence, string> = { confirmed: "border-solid", inferred: "border-dashed", unresolved: "border-dotted" };
const ARROW: Record<Relation, string> = { call: "▼ 호출", return: "▲ 반환", data: "▼ 데이터 전달" };
const DIR_TEXT: Record<TraceDir, string> = { forward: "앞으로", backward: "거꾸로" };
const lines = (start: number, end: number) => (start === end ? `${start}줄` : `${start}–${end}줄`);

function Boundary({ dir }: { dir: TraceDir }) {
  return (
    <p role="note" className="my-2 rounded border-4 border-double border-text px-4 py-2 text-sm font-semibold">
      추적 중단 — {dir === "forward" ? "이후" : "이전"} 흐름 미확인. 정적 근거가 없어 경로를 추측해 잇지 않습니다.
    </p>
  );
}

function Values({ label, items }: { label: string; items: readonly string[] }) {
  return <p className="m-0 text-sm"><strong>{label}:</strong> {items.length ? items.join(", ") : "코드에서 확인된 값 없음"}</p>;
}

export function FlowTrace({ flow, base, query, back, lessonBase }: {
  flow: FeatureFlow; base: string; query: Record<string, string | string[] | undefined>; back: string; lessonBase: string;
}) {
  const { targetSha } = flow;
  const steps = flow.steps.filter(isStep);
  const { dir, trace, selected, pos, index } = flowSelection(flow, query);
  const path = trace?.path ?? [];
  const traced = trace ? { start: path[0].id, dir } : undefined;
  const link = (step: FlowStep) => flowHref(base, query, step.id, path.includes(step) ? traced : undefined);
  const here = flowHref(base, query, selected.id, traced);
  const refs = usableRefs(flow, selected);
  const [before, after] = [neighbor(flow, selected, -1), neighbor(flow, selected, 1)];
  const shared = steps.filter((step) => step !== selected && step.targetId === selected.targetId);
  return (
    <main className="max-w-7xl [overflow-wrap:anywhere]">
      <nav aria-label="현재 위치" className="text-sm">
        <Link className="text-primary underline" href={back}>{flow.projectName}</Link> › <span aria-current="page">{flow.featureName}</span>
      </nav>
      <p className="text-sm">branch {flow.branch} · snapshot SHA <code title={targetSha}>{targetSha.slice(0, 7)}</code> · 분석 범위: {flow.scope}</p>
      <h1>{flow.featureName} — 코드 흐름</h1>
      <p>정적 코드 근거로 복원한 흐름이며 실제 실행 기록이 아닙니다. 선 모양과 글자가 근거 수준(실선 정적 확인 · 파선 추론 · 점선 미해결)을, 화살표 글자가 관계(호출 · 반환 · 데이터 전달)를 나타냅니다.</p>
      <div className="lg:grid lg:grid-cols-[minmax(0,1fr)_minmax(18rem,26rem)] lg:gap-8">
        <ol aria-label="흐름 단계" className="m-0 list-none p-0">
          {flow.steps.map((item, i) => {
            if (!isStep(item)) {
              return (
                <li key={item.id} className="my-2 rounded border-2 border-dotted border-muted px-4 py-3 text-sm">
                  ⋯ 근거 없는 단계 생략 — 근거가 없어 분석에서 지운 단계입니다. 앞뒤 단계를 이어진 흐름으로 보지 않습니다.
                </li>
              );
            }
            const step = item;
            const n = steps.indexOf(step) + 1;
            const at = path.indexOf(step);
            const prev = neighbor(flow, step, -1);
            const isSelected = step === selected;
            const stopsHere = trace?.boundary && at === path.length - 1;
            const evidence = stepEvidence(flow, step);
            const first = usableRefs(flow, step).ok.at(0);
            // Selected background is tinted; muted small text falls below 4.5:1 on it.
            const small = `text-sm ${isSelected ? "text-text" : ""}`;
            return (
              <li key={step.id} id={`step-${step.id}`} className="scroll-mt-4">
                {stopsHere && dir === "backward" ? <Boundary dir={dir} /> : null}
                {step.edgeIn && (i === 0 || prev) ? (
                  <p className={`my-0 ml-6 border-0 py-3 pl-4 text-sm ${at >= 0 && prev && path.includes(prev) ? "border-l-[6px] font-semibold" : "border-l-2 border-muted"} ${LINE[step.edgeIn.evidence]}`}>
                    {ARROW[step.edgeIn.kind]} — {step.edgeIn.label} · {EVIDENCE_TEXT[step.edgeIn.evidence]}
                  </p>
                ) : null}
                {step.asyncBefore ? <p className="my-2 border-0 border-y-4 border-double border-muted py-2 text-sm">‖ 비동기 경계 — {step.asyncBefore}</p> : null}
                <div className={`rounded p-4 ${LINE[evidence]} ${at >= 0 ? "border-4 border-text" : isSelected ? "border-2 border-primary" : "border border-border"} ${isSelected ? "bg-selected" : "bg-elevated"}`}>
                  <p className={`m-0 ${small}`}>
                    {n}. {step.role ? `${ROLE_TEXT[step.role]} · ` : ""}{EVIDENCE_TEXT[evidence]}{at >= 0 ? ` · 추적 ${at + 1}/${path.length}` : ""}{isSelected ? " · 선택됨" : ""}
                  </p>
                  <Link className="inline-flex min-h-11 items-center font-semibold underline" href={link(step)} replace scroll={false} aria-current={isSelected ? "step" : undefined}>{step.title}</Link>
                  <p className={`m-0 ${small}`}>{first ? <><code>{first.path}</code> · {lines(first.startLine, first.endLine)}</> : "연결된 코드 근거 없음 — 미해결 단계"}</p>
                  {step.loop ? <p className={`m-0 mt-2 ${small}`}>↻ 반복 경계(접힘): {step.loop} — 한 번의 구조만 표시</p> : null}
                  {step.branches.length ? (
                    <ul aria-label="분기" className={`mt-2 mb-0 list-none pl-0 ${small}`}>
                      {step.branches.map((b) => <li key={b.condition}>◇ 분기 조건: {b.condition} → {b.outcome}</li>)}
                    </ul>
                  ) : null}
                </div>
                {step.stopAfter ? <p className="my-2 ml-6 border-0 border-l-2 border-dotted border-muted py-2 pl-4 text-sm">⋯ 이후 흐름 미확인 — {step.stopAfter}</p> : null}
                {stopsHere && dir === "forward" ? <Boundary dir={dir} /> : null}
              </li>
            );
          })}
        </ol>
        <aside aria-labelledby="panel-title" className="mt-8 self-start border-t border-border pt-4 lg:sticky lg:top-4 lg:mt-0 lg:border-t-0 lg:border-l lg:pt-0 lg:pl-6">
          <FocusRescue target="panel-title" />
          <h2 id="panel-title" tabIndex={-1}>{index + 1}. {selected.title}</h2>
          <a className="inline-flex min-h-11 items-center text-sm text-primary underline" href={`#step-${selected.id}`}>선택 단계로 이동</a>
          <p>{selected.does ?? "이 단계가 하는 일은 아직 분석되지 않았습니다."}</p>
          <Values label="입력" items={selected.inputs} />
          <Values label="출력" items={selected.outputs} />
          <h3 className="mt-6 text-base font-semibold">추적</h3>
          {trace ? (
            <>
              <TraceNav
                announce={`추적 ${pos + 1}/${path.length} · ${DIR_TEXT[dir]} · ${selected.title}`}
                prev={pos > 0 ? flowHref(base, query, path[pos - 1].id, traced) : undefined}
                next={pos < path.length - 1 ? flowHref(base, query, path[pos + 1].id, traced) : undefined}
                end={pos === path.length - 1 ? (trace.boundary ? "마지막 추적 단계입니다. 미확인 경계에서 멈췄습니다." : "마지막 추적 단계입니다. 흐름의 끝입니다.") : undefined}
              />
              <Link className="mt-2 inline-flex min-h-11 items-center text-primary underline" replace scroll={false} href={flowHref(base, query, selected.id)}>추적 끝내기</Link>
            </>
          ) : (
            <div className="flex flex-wrap gap-2">
              <Link className="button" replace scroll={false} href={flowHref(base, query, selected.id, { start: selected.id, dir: "forward" })}>여기서 앞으로 추적</Link>
              <Link className="button" replace scroll={false} href={flowHref(base, query, selected.id, { start: selected.id, dir: "backward" })}>여기서 거꾸로 추적</Link>
            </div>
          )}
          <h3 className="mt-6 text-base font-semibold">소스 근거 · {EVIDENCE_TEXT[stepEvidence(flow, selected)]}</h3>
          {refs.ok.length ? refs.ok.map((ref) => (
            <div key={`${ref.path}:${ref.startLine}`}>
              <p className="m-0 text-sm"><code>{ref.path}</code> · {ref.symbol ? `${ref.symbol} · ` : ""}{lines(ref.startLine, ref.endLine)} · blob <code>{ref.blobSha.slice(0, 7)}</code></p>
              {ref.excerpt ? (
                <pre tabIndex={0} role="region" aria-label={`${ref.path} 발췌`} className="my-2 overflow-x-auto rounded border border-border bg-surface p-3 text-sm"><code>{ref.excerpt}</code></pre>
              ) : null}
            </div>
          )) : <p className="text-sm">이 단계는 확인된 코드 근거가 없어 미해결입니다. 발췌를 만들어 보여주지 않습니다.</p>}
          {refs.excluded ? <p className="text-sm">참조 {refs.excluded}개 제외 — 다른 snapshot이거나 범위가 올바르지 않습니다.</p> : null}
          {selected.edgeIn ? <p className="text-sm">들어오는 관계: {ARROW[selected.edgeIn.kind]} · {selected.edgeIn.label} · {EVIDENCE_TEXT[selected.edgeIn.evidence]}</p> : null}
          {shared.length ? <p className="text-sm">같은 함수: {shared.map((step) => `${steps.indexOf(step) + 1}단계`).join(", ")}와 같은 대상입니다.</p> : null}
          <h3 className="mt-6 text-base font-semibold">관련 모듈</h3>
          {selected.module ? (
            <>
              <p>{selected.module.name}</p>
              {selected.module.lessonId
                ? <Link className="button primary" href={`${lessonBase}${encodeURIComponent(selected.module.lessonId)}?from=${encodeURIComponent(here)}`}>이 모듈 배우기</Link>
                : <p>이 모듈의 레슨은 아직 없습니다.</p>}
            </>
          ) : <p>연결된 학습 모듈이 없습니다.</p>}
          <nav aria-label="단계 이동" className="mt-6 flex flex-wrap gap-2">
            {!trace && before ? <Link className="button" replace scroll={false} href={link(before)}>이전 단계</Link> : null}
            {!trace && after ? <Link className="button" replace scroll={false} href={link(after)}>다음 단계</Link> : null}
            <Link className="button" href={back}>이전 학습 문맥으로 돌아가기</Link>
          </nav>
        </aside>
      </div>
    </main>
  );
}
