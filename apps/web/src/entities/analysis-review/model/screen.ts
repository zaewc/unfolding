import type { Override, ReviewSnapshot } from "./review";

/** What the review screen can show; "not-connected" is never an empty analysis. */
export type ReviewScreen =
  | { readonly kind: "loading" }
  | { readonly kind: "not-connected" }
  | { readonly kind: "error" }
  | { readonly kind: "review"; readonly projectId: string; readonly snapshot: ReviewSnapshot; readonly overrides: readonly Override[] };
