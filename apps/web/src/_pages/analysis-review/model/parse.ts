// Server action arguments come from the browser. This only checks the shape; the API
// (and validateOverride in the widget) decide whether the decision itself is allowed.
import type { Override } from "@/entities/analysis-review";

export function parseOverride(input: unknown): Override | null {
  if (typeof input !== "object" || input === null) {
    return null;
  }
  const o = input as Record<string, unknown>;
  if (typeof o.targetId !== "string" || typeof o.seenName !== "string") {
    return null;
  }
  const base = { targetId: o.targetId, seenName: o.seenName };
  switch (o.kind) {
    case "accept":
    case "hide":
    case "restore": return { ...base, kind: o.kind };
    case "rename": return typeof o.name === "string" ? { ...base, kind: "rename", name: o.name } : null;
    case "merge": return typeof o.intoId === "string" ? { ...base, kind: "merge", intoId: o.intoId } : null;
    case "wrong": return typeof o.note === "string" ? { ...base, kind: "wrong", note: o.note } : null;
    default: return null;
  }
}
