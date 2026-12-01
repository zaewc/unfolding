import { CHECKOUT_FLOW, type FlowStep, type ProtoState, tracePath, type TraceDir } from "@/entities/lesson";
import { one } from "@/shared/prototype";

type Query = Record<string, string | string[] | undefined>;

export const traceQuery = (start: string, d: TraceDir) => `&trace=${start}&dir=${d}`;

// URL → Code Anatomy view: visible steps, the trace (trace=<start>&dir=&sel=<current>) and the links
// that keep it. `base` is the flow URL without sel/trace/state.
export function flowView(base: string, query: Query, state: ProtoState) {
  // partial: only the steps up to the first unresolved boundary were recovered.
  const cut = CHECKOUT_FLOW.findIndex((step) => step.unconfirmedAfter);
  const steps = state === "partial" ? CHECKOUT_FLOW.slice(0, cut + 1) : CHECKOUT_FLOW;
  const dir: TraceDir = one(query.dir) === "backward" ? "backward" : "forward";
  const traceStart = steps.find((step) => step.id === one(query.trace))?.id;
  const trace = traceStart ? tracePath(traceStart, dir) : null;
  const path = trace?.path ?? [];
  const pos = Math.max(0, path.findIndex((step) => step.id === one(query.sel)));
  const index = trace ? steps.indexOf(path[pos]) : Math.max(0, steps.findIndex((step) => step.id === one(query.sel)));
  const selected = steps[index];
  const stateQuery = state ? `&state=${state}` : "";
  const current = trace && traceStart ? traceQuery(traceStart, dir) : "";
  const here = `${base}&sel=${selected.id}${current}`;
  // Selecting a step on the traced path keeps the trace; selecting outside it ends the trace.
  const stepLink = (step: FlowStep) => `${base}&sel=${step.id}${path.includes(step) ? current : ""}${stateQuery}`;
  return { base, steps, dir, traceStart, trace, path, pos, index, selected, stateQuery, current, here, stepLink };
}

export type FlowView = ReturnType<typeof flowView>;
