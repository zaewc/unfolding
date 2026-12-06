import type { ChangesStateKind } from "@/widgets/project-changes-state";

export interface ChangesResult { readonly kind: Exclude<ChangesStateKind, "loading"> }

// No snapshot comparison or impact API exists yet (#61–#64); never report "no changes".
export function readChanges(): Promise<ChangesResult> {
  return Promise.resolve({ kind: "not-connected" });
}
