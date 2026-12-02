import Link from "next/link";
import { evidenceLine, evidenceText, lessonHref, nodeById, project } from "@/entities/knowledge-graph";
import { type EdgeKind, type FlowStep, lessonByModule, type ProtoState, StatePanel, type TraceDir } from "@/entities/lesson";
import { Sha } from "@/shared/prototype";
import { type FlowView, traceQuery } from "../model/flow-view";
import { TraceNav } from "./TraceNav";

// Line style carries the evidence level; edge kind is carried by the label and arrow text. Never color alone.
const ARROW: Record<EdgeKind, string> = { call: "▼ 호출", return: "▼ 반환", data: "▼ 데이터 전달" };
const DIR_TEXT: Record<TraceDir, string> = { forward: "앞으로", backward: "거꾸로" };

function Evidence({ step, state, retry }: { step: FlowStep; state: ProtoState; retry: string }) {
  if (state === "error")
    {return (
      <>
        <StatePanel state="error" />
        <Link className="button" replace scroll={false} href={retry}>
          근거 다시 요청
        </Link>
      </>
    );}
  if (state === "no-code" || !step.ref)
    {return <p>이 단계는 연결된 코드 근거가 없어 미확인입니다. 발췌를 만들어 보여주지 않습니다.</p>;}
  return (
    <>
      <div className="text-sm [overflow-wrap:anywhere]">
        <code>{step.ref.path}</code> · {step.ref.symbol} · {step.ref.lines}줄 · <Sha sha={project.targetSha} />
      </div>
      <pre tabIndex={0} aria-label={`${step.ref.path} 발췌`} className="my-2 overflow-x-auto rounded border border-border bg-surface p-3 text-sm">
        <code>{step.ref.excerpt}</code>
      </pre>
    </>
  );
}

function Boundary({ dir }: { dir: TraceDir }) {
  return (
    <div role="note" className="my-2 rounded border-4 border-double border-text px-4 py-2 text-sm font-semibold text-text">
      <span aria-hidden="true">⛔ </span>추적 중단 — {dir === "forward" ? "이후 흐름 미확인" : "이전 흐름 미확인"}. 정적 근거가 없어 경로를 추측해 잇지 않습니다.
    </div>
  );
}

// Flow steps with relation lines, the trace, and the Context Panel for the selected step.
export function CodeAnatomy({ view, state, snapshot, atlas }: { view: FlowView; state: ProtoState; snapshot: string; atlas: string }) {
  const { base, steps, dir, traceStart, trace, path, pos, index, selected, stateQuery, current, here, stepLink } = view;
  const related = selected.moduleId ? nodeById.get(selected.moduleId) : undefined;
  const lessonId = selected.moduleId ? lessonByModule[selected.moduleId] : undefined;
  return (
    <div className="[overflow-wrap:anywhere] lg:grid lg:grid-cols-[minmax(0,1fr)_minmax(18rem,26rem)] lg:gap-8">
      <ol aria-label="흐름 단계" className="m-0 list-none p-0">
        {steps.map((step, i) => {
          const isSelected = step.id === selected.id;
          const at = path.indexOf(step);
          const edgeOnPath = at >= 0 && i > 0 && path.includes(steps[i - 1]);
          const stopsHere = trace?.boundary && at === path.length - 1;
          return (
            <li key={step.id}>
              {stopsHere && dir === "backward" ? <Boundary dir={dir} /> : null}
              {step.edgeIn ? (
                <div className={`my-0 ml-6 border-0 py-3 pl-4 text-sm ${edgeOnPath ? "border-l-[6px] font-semibold text-text" : "border-l-2 border-muted"} ${evidenceLine[step.edgeIn.evidence]}`}>
                  {ARROW[step.edgeIn.kind]} — {step.edgeIn.label} · {evidenceText[step.edgeIn.evidence]}
                  {edgeOnPath ? " · 추적 경로" : ""}
                </div>
              ) : null}
              {step.asyncBefore ? (
                <div className="my-2 border-0 border-y-4 border-double border-muted py-2 text-sm text-text">‖ {step.asyncBefore}</div>
              ) : null}
              <div
                className={`rounded p-4 ${at >= 0 ? "border-4 border-text" : isSelected ? "border-2 border-primary" : "border border-border"} ${isSelected ? "bg-selected" : "bg-elevated"}`}
              >
                <div className="text-sm">
                  {i + 1}. {step.role}
                  {at >= 0 ? ` · 추적 ${at + 1}/${path.length}` : ""}
                  {isSelected ? " · 선택됨" : ""}
                </div>
                <Link
                  className="font-semibold text-text underline [overflow-wrap:anywhere]"
                  href={stepLink(step)}
                  replace
                  scroll={false}
                  aria-current={isSelected ? "true" : undefined}
                >
                  {step.title}
                </Link>
                {step.branch ? (
                  <ul aria-label="분기" className="mt-2 mb-0 pl-0 list-none text-sm">
                    {step.branch.map((b) => (
                      <li key={b.condition}>
                        ◇ 분기 조건: {b.condition} → {b.outcome}
                      </li>
                    ))}
                  </ul>
                ) : null}
              </div>
              {step.unconfirmedAfter ? (
                <div className="my-2 ml-6 border-0 border-l-2 border-dotted border-muted py-2 pl-4 text-sm">
                  ⋯ 이후 흐름 미확인 — {step.unconfirmedAfter}
                </div>
              ) : null}
              {stopsHere && dir === "forward" ? <Boundary dir={dir} /> : null}
            </li>
          );
        })}
      </ol>
      <aside aria-labelledby="panel-title" className="mt-8 self-start border-t border-border pt-4 lg:sticky lg:top-4 lg:mt-0 lg:border-t-0 lg:border-l lg:pt-0 lg:pl-6">
        <h2 id="panel-title">Context Panel · {selected.title}</h2>
        <p>{selected.does}</p>
        <h3 className="text-base font-semibold">추적</h3>
        {trace && traceStart ? (
          <>
            <TraceNav
              announce={`추적 ${pos + 1}/${path.length} · ${DIR_TEXT[dir]} · ${selected.title}`}
              prev={pos > 0 ? `${base}&sel=${path[pos - 1].id}${current}${stateQuery}` : undefined}
              next={pos < path.length - 1 ? `${base}&sel=${path[pos + 1].id}${current}${stateQuery}` : undefined}
              end={pos === path.length - 1 ? (trace.boundary ? `마지막 추적 단계입니다. ${dir === "forward" ? "이후" : "이전"} 흐름 미확인에서 멈췄습니다.` : "마지막 추적 단계입니다. 흐름의 끝입니다.") : undefined}
            />
            <div className="mt-2">
              <Link className="text-primary underline" replace scroll={false} href={`${base}&sel=${selected.id}${stateQuery}`}>
                추적 끝내기
              </Link>
            </div>
          </>
        ) : (
          <div className="flex flex-wrap gap-2">
            <Link className="button" replace scroll={false} href={`${base}&sel=${selected.id}${traceQuery(selected.id, "forward")}${stateQuery}`}>
              여기서 앞으로 추적
            </Link>
            <Link className="button" replace scroll={false} href={`${base}&sel=${selected.id}${traceQuery(selected.id, "backward")}${stateQuery}`}>
              여기서 거꾸로 추적
            </Link>
          </div>
        )}
        <h3 className="mt-6 text-base font-semibold">소스 근거</h3>
        <Evidence step={selected} state={state} retry={`${here}${stateQuery}`} />
        {selected.edgeIn ? <p className="text-sm">들어오는 관계: {selected.edgeIn.label} · {evidenceText[selected.edgeIn.evidence]}</p> : null}
        <h3 className="text-base font-semibold">관련 모듈</h3>
        {related ? (
          <>
            <p>
              {related.name} — {related.summary}
            </p>
            {lessonId ? (
              <Link className="button primary" href={lessonHref(lessonId, snapshot, here)}>
                이 모듈 배우기
              </Link>
            ) : (
              <p>이 모듈의 레슨은 아직 없습니다.</p>
            )}
          </>
        ) : (
          <p>연결된 학습 모듈이 없습니다.</p>
        )}
        <nav aria-label="단계 이동" className="mt-6 flex flex-wrap gap-2">
          {!trace && index > 0 ? (
            <Link className="button" replace scroll={false} href={stepLink(steps[index - 1])}>
              이전 단계
            </Link>
          ) : null}
          {!trace && index < steps.length - 1 ? (
            <Link className="button" replace scroll={false} href={stepLink(steps[index + 1])}>
              다음 단계
            </Link>
          ) : null}
          <Link className="button" href={atlas}>
            Atlas로 돌아가기
          </Link>
        </nav>
      </aside>
    </div>
  );
}
