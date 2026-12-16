// Analysis Review: user overrides on feature/technology candidates.
// Overrides are annotations keyed by the candidate's stable project ID, never by
// name or snapshot, so they are re-applied to every later analysis snapshot.
// They never rewrite code facts: analysis name and evidence level stay visible.
import { LIMIT, length, trimLikeServer } from "./input.ts";

export type CandidateKind = "feature" | "technology";
export type EvidenceLevel = "direct" | "partial" | "insufficient";

export interface Candidate {
  readonly id: string;
  readonly kind: CandidateKind;
  readonly name: string;
  readonly evidence: EvidenceLevel;
  readonly references: number;
}

export interface ReviewSnapshot {
  readonly snapshotId: string;
  readonly targetSha: string;
  readonly candidates: readonly Candidate[];
}

interface OverrideBase {
  readonly targetId: string;
  /** Analysis name when the user decided; lets a later snapshot flag a rename. */
  readonly seenName: string;
}

/** `rename` is its own track; the other kinds replace each other (latest wins). */
export type Override = OverrideBase & (
  | { readonly kind: "rename"; readonly name: string }
  | { readonly kind: "accept" }
  | { readonly kind: "merge"; readonly intoId: string }
  | { readonly kind: "hide" }
  | { readonly kind: "wrong"; readonly note: string }
  | { readonly kind: "restore" }
);

export type ReviewStatus = "candidate" | "accepted" | "hidden" | "wrong";

export interface ReviewItem {
  readonly id: string;
  readonly kind: CandidateKind;
  readonly displayName: string;
  readonly analysisName: string;
  readonly evidence: EvidenceLevel;
  readonly references: number;
  readonly status: ReviewStatus;
  readonly renamed: boolean;
  /** Merged sources, labelled with the name the user saw when merging. */
  readonly mergedFrom: readonly string[];
  readonly notes: readonly string[];
  /** Reasons the user must look again after re-analysis. */
  readonly recheck: readonly string[];
  /**
   * Only user-accepted items with code evidence feed learning paths. "partial"
   * evidence must still be taught with its missing scope (repository-analysis.md).
   */
  readonly usableForPath: boolean;
}

export interface ReviewResult {
  readonly items: readonly ReviewItem[];
  /** Overrides that no longer fit this snapshot; kept, never silently dropped. */
  readonly orphaned: readonly Override[];
}

export const EVIDENCE_LABEL: Record<EvidenceLevel, string> = {
  direct: "직접 근거",
  partial: "부분 근거",
  insufficient: "근거 부족 · 후보",
};

/** Follow merge overrides to the surviving candidate; undefined on a cycle. */
function resolveMerge(id: string, merges: ReadonlyMap<string, string>): string | undefined {
  const seen = new Set<string>();
  let current = id;
  while (merges.has(current)) {
    if (seen.has(current)) {
      return undefined;
    }
    seen.add(current);
    current = merges.get(current) ?? current;
  }
  return current;
}

const track = (o: Override) => `${o.targetId}:${o.kind === "rename" ? "name" : "state"}`;
const renamedNote = (seen: string, now: string) => `재분석에서 이름이 바뀜: ${seen} → ${now}. 내 수정은 유지했습니다.`;

function latestDecisions(byId: ReadonlyMap<string, Candidate>, overrides: readonly Override[]) {
  const orphaned: Override[] = [];
  const latest = new Map<string, Override>();
  const unresolved = new Set<string>();
  for (const o of overrides) {
    const target = byId.get(o.targetId);
    const into = o.kind === "merge" ? byId.get(o.intoId) : target;
    // A missing candidate, or a merge whose kinds diverged after re-analysis, waits for the user.
    if (!target || into?.kind !== target.kind) {
      orphaned.push(o);
      // The orphaned merge still replaced the earlier decision; do not revive it.
      if (target) {
        latest.delete(track(o));
        unresolved.add(o.targetId);
      }
      continue;
    }
    latest.set(track(o), o);
    // Only a newer state decision settles an orphaned merge; a rename does not.
    if (o.kind !== "rename") {
      unresolved.delete(o.targetId);
    }
  }
  const merges = new Map<string, string>();
  for (const o of latest.values()) {
    if (o.kind === "merge") {
      merges.set(o.targetId, o.intoId);
    }
  }
  return { latest, merges, orphaned, unresolved };
}

export function applyOverrides(snapshot: ReviewSnapshot, overrides: readonly Override[]): ReviewResult {
  const byId = new Map(snapshot.candidates.map((c) => [c.id, c]));
  const { latest, merges, orphaned, unresolved } = latestDecisions(byId, overrides);

  const folded = new Map<string, { labels: string[]; recheck: string[] }>();
  for (const [id, intoId] of merges) {
    const root = resolveMerge(id, merges);
    const merge = latest.get(`${id}:state`);
    const source = byId.get(id);
    if (root === undefined || !merge || !source || !byId.has(intoId)) {
      continue;
    }
    const entry = folded.get(root) ?? { labels: [], recheck: [] };
    entry.labels.push(merge.seenName);
    if (merge.seenName !== source.name) {
      entry.recheck.push(`병합한 항목의 ${renamedNote(merge.seenName, source.name)}`);
    }
    folded.set(root, entry);
  }

  const items: ReviewItem[] = [];
  for (const candidate of snapshot.candidates) {
    const root = merges.has(candidate.id) ? resolveMerge(candidate.id, merges) : candidate.id;
    if (root !== undefined && root !== candidate.id) {
      continue;
    }
    const rename = latest.get(`${candidate.id}:name`);
    const state = latest.get(`${candidate.id}:state`);
    const into = folded.get(candidate.id);
    const recheck: string[] = [];
    for (const o of [rename, state]) {
      if (o && o.seenName !== candidate.name) {
        recheck.push(renamedNote(o.seenName, candidate.name));
      }
    }
    recheck.push(...(into?.recheck ?? []));
    if (unresolved.has(candidate.id)) {
      recheck.push("재분석 후 병합 대상을 찾지 못했습니다. 병합을 다시 지정하거나 되돌려 주세요.");
    }
    if (root === undefined) {
      recheck.push("병합 관계가 순환합니다. 병합을 다시 지정해 주세요.");
    }
    let status: ReviewStatus = "candidate";
    const notes: string[] = [];
    if (state?.kind === "accept") {
      status = "accepted";
    } else if (state?.kind === "hide") {
      status = "hidden";
    } else if (state?.kind === "wrong") {
      status = "wrong";
      notes.push(state.note);
    }
    items.push({
      id: candidate.id,
      kind: candidate.kind,
      displayName: rename?.kind === "rename" ? rename.name : candidate.name,
      analysisName: candidate.name,
      evidence: candidate.evidence,
      references: candidate.references,
      status,
      renamed: rename?.kind === "rename" && rename.name !== candidate.name,
      mergedFrom: into?.labels ?? [],
      notes,
      recheck: [...new Set(recheck)],
      usableForPath: status === "accepted" && candidate.evidence !== "insufficient" && root !== undefined,
    });
  }
  return { items, orphaned };
}

export type OverrideError =
  | "empty-text" | "too-long" | "unknown-target" | "merge-self" | "merge-kind" | "merge-cycle" | "merge-into-excluded";

export function validateOverride(snapshot: ReviewSnapshot, existing: readonly Override[], next: Override): OverrideError | null {
  const byId = new Map(snapshot.candidates.map((c) => [c.id, c]));
  const target = byId.get(next.targetId);
  if (!target) {
    return "unknown-target";
  }
  // Text rules mirror the server (domain review.rs): Rust str::trim, then Unicode scalar values.
  const text = next.kind === "rename" ? next.name : next.kind === "wrong" ? next.note : undefined;
  if (text !== undefined && trimLikeServer(text) === "") {
    return "empty-text";
  }
  if (text !== undefined && length(text) > LIMIT[next.kind === "rename" ? "rename" : "wrong"]) {
    return "too-long";
  }
  if (next.kind !== "merge") {
    return null;
  }
  const into = byId.get(next.intoId);
  if (!into) {
    return "unknown-target";
  }
  if (into.id === target.id) {
    return "merge-self";
  }
  if (into.kind !== target.kind) {
    return "merge-kind";
  }
  const { latest, merges } = latestDecisions(byId, [...existing, next]);
  const survivor = resolveMerge(next.targetId, merges);
  if (survivor === undefined) {
    return "merge-cycle";
  }
  const survivorState = latest.get(`${survivor}:state`)?.kind;
  return survivorState === "hide" || survivorState === "wrong" ? "merge-into-excluded" : null;
}
