// Web view of the approved v1 code-flow read contract (contracts/code-flow.md, #54 owner decision
// 2026-12-10). Fields the #43 mapper does not produce yet are null or empty and the UI says so.
export type Evidence = "confirmed" | "inferred" | "unresolved";
export type StepRole = "entry" | "processing" | "storage" | "external" | "response";
export type Relation = "call" | "return" | "data";
export type TraceDir = "forward" | "backward";

export interface SourceRef {
  readonly commitSha: string;
  readonly path: string;
  readonly blobSha: string;
  readonly symbol: string | null;
  readonly startLine: number;
  readonly endLine: number;
  readonly excerpt: string | null;
}

export interface FlowStep {
  readonly kind: "step";
  readonly id: string;
  readonly role: StepRole | null;
  readonly title: string;
  readonly does: string | null;
  readonly inputs: readonly string[];
  readonly outputs: readonly string[];
  readonly evidence: Exclude<Evidence, "unresolved">;
  readonly refs: readonly SourceRef[];
  /** Same id on two steps = one shared function reached on two paths, not two entities. */
  readonly targetId: string;
  readonly module: { readonly name: string; readonly lessonId?: string } | null;
  readonly edgeIn: { readonly kind: Relation; readonly label: string; readonly evidence: Evidence } | null;
  readonly branches: readonly { readonly condition: string; readonly outcome: string }[];
  readonly asyncBefore: string | null;
  readonly loop: string | null;
  readonly stopAfter: string | null;
}

/** A step the mapper removed for lack of evidence. The flow is never drawn as connected across it. */
export interface FlowGap { readonly kind: "gap"; readonly id: string }

export const isStep = (item: FlowStep | FlowGap): item is FlowStep => item.kind === "step";

export interface FeatureFlow {
  readonly featureName: string;
  readonly projectName: string;
  readonly branch: string;
  readonly snapshotId: string;
  readonly targetSha: string;
  readonly scope: string;
  readonly steps: readonly (FlowStep | FlowGap)[];
}

export const EVIDENCE_TEXT: Record<Evidence, string> = { confirmed: "정적 확인", inferred: "추론", unresolved: "미해결" };
export const ROLE_TEXT: Record<StepRole, string> = { entry: "진입", processing: "처리", storage: "저장", external: "외부 호출", response: "응답" };

/** The adjacent step, or null at either end or across a gap: steps around a gap are not sequential. */
export function neighbor(flow: FeatureFlow, step: FlowStep, delta: 1 | -1): FlowStep | null {
  const at = flow.steps.indexOf(step) + delta;
  const item = at >= 0 ? flow.steps.at(at) : undefined;
  return item && isStep(item) ? item : null;
}

/** A reference counts only if it is bound to the flow's snapshot SHA and has a valid line range. */
export function usableRefs(flow: FeatureFlow, step: FlowStep) {
  const ok = step.refs.filter((ref) => ref.commitSha === flow.targetSha && ref.startLine >= 1 && ref.endLine >= ref.startLine);
  return { ok, excluded: step.refs.length - ok.length };
}

/** A step with no usable reference is an unresolved boundary, whatever the analyzer claimed. */
export function stepEvidence(flow: FeatureFlow, step: FlowStep): Evidence {
  return usableRefs(flow, step).ok.length ? step.evidence : "unresolved";
}

// Follow the ordered relations from a start step. Stop instead of guessing a path at a gap, a
// stopAfter boundary, a missing or unresolved edge, or a step without verified references.
export function tracePath(flow: FeatureFlow, startId: string, dir: TraceDir) {
  const { steps } = flow;
  const start = steps.findIndex((step) => isStep(step) && step.id === startId);
  if (start < 0) {return null;}
  const path = [steps[start] as FlowStep];
  const delta = dir === "forward" ? 1 : -1;
  for (let i = start + delta; i >= 0 && i < steps.length; i += delta) {
    const step = steps[i];
    if (!isStep(step)) {return { path, boundary: true };}
    const [before, after] = dir === "forward" ? [path[path.length - 1], step] : [step, path[path.length - 1]];
    const edge = after.edgeIn?.evidence;
    if (before.stopAfter || !edge || edge === "unresolved" || stepEvidence(flow, step) === "unresolved") {return { path, boundary: true };}
    path.push(step);
  }
  return { path, boundary: false };
}

type Query = Record<string, string | string[] | undefined>;
const one = (value: string | string[] | undefined) => (Array.isArray(value) ? value[0] : value);
const KEEP = ["from", "snapshot", "focus", "trail", "exp", "kind", "ev", "scale"] as const;

/** URL state (sel, trace, dir) → selection and trace; unknown IDs fall back to the first step. */
export function flowSelection(flow: FeatureFlow, query: Query) {
  const steps = flow.steps.filter(isStep);
  const dir: TraceDir = one(query.dir) === "backward" ? "backward" : "forward";
  const trace = tracePath(flow, one(query.trace) ?? "", dir);
  const fromSel = steps.find((step) => step.id === one(query.sel));
  const selected = trace ? (trace.path.find((step) => step === fromSel) ?? trace.path[0]) : (fromSel ?? steps[0]);
  return { dir, trace, selected, pos: trace ? trace.path.indexOf(selected) : -1, index: steps.indexOf(selected) };
}

/** Same-page link that keeps D4 context and sets only sel/trace/dir. */
export function flowHref(base: string, query: Query, sel: string, trace?: { start: string; dir: TraceDir }) {
  const next = new URLSearchParams();
  for (const key of KEEP) {
    const value = one(query[key]);
    if (value !== undefined) {next.set(key, value);}
  }
  next.set("sel", sel);
  if (trace) {
    next.set("trace", trace.start);
    next.set("dir", trace.dir);
  }
  return `${base}?${next.toString()}`;
}
