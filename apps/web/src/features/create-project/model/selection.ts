import type { ProjectCreation } from "@/shared/api";
import { TRANSFER_NOTICE_VERSION } from "./transfer-notice.ts";

// Same shape as shared/api isUuid; repeated because node --test cannot resolve "@/".
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export interface Selection {
  integrationId: string;
  repositoryId: number;
  branch: string;
  /** Set only when the user checked the code transfer consent. */
  noticeVersion: number | null;
}

// Git ref names never contain ":" or whitespace; the API still validates the branch.
const BRANCH = /^[^\s:~^?*[\\\u0000-\u001f\u007f]{1,255}$/;

/**
 * The repository radio carries "<id>:<default branch>". An empty branch field means
 * the default branch. The consent field is absent unless the user checked the box, and
 * carries the notice version that was shown; any other version means the user read a
 * different text. Anything malformed is rejected before calling the API.
 */
export function parseSelection(input: {
  integration: unknown;
  repository: unknown;
  branch: unknown;
  consent: unknown;
}): Selection | null {
  if (typeof input.integration !== "string" || !UUID.test(input.integration) || typeof input.repository !== "string") {
    return null;
  }
  if (input.consent !== null && input.consent !== String(TRANSFER_NOTICE_VERSION)) {
    return null;
  }
  const noticeVersion = input.consent === null ? null : TRANSFER_NOTICE_VERSION;
  const split = input.repository.indexOf(":");
  if (split <= 0) {
    return null;
  }
  const idText = input.repository.slice(0, split);
  const repositoryId = Number(idText);
  if (!/^[1-9][0-9]{0,15}$/.test(idText) || !Number.isSafeInteger(repositoryId)) {
    return null;
  }
  const typed = typeof input.branch === "string" ? input.branch.trim() : "";
  const branch = typed === "" ? input.repository.slice(split + 1) : typed;
  return BRANCH.test(branch) ? { integrationId: input.integration, repositoryId, branch, noticeVersion } : null;
}

export type SelectionError =
  | "consent-required"
  | "invalid"
  | "forbidden"
  | "not-found"
  | "deleting"
  | "rate-limited"
  | "unavailable";

export function selectionPath(integrationId: string, error: SelectionError | null = null): string {
  const base = `/connect/github/${integrationId}`;
  return error === null ? base : `${base}?error=${error}`;
}

/** The confirmation step: it reads the project back from the API before saying anything. */
export function createdPath(integrationId: string, projectId: string, result: string): string {
  const query = new URLSearchParams({ project: projectId, result });
  return `/connect/github/${integrationId}/created?${query.toString()}`;
}

/** Where the browser goes after a creation attempt. */
export function afterCreation(integrationId: string, outcome: ProjectCreation): string {
  switch (outcome.kind) {
    case "created":
    case "existing":
    case "reactivated":
      // Nothing here claims the project is analysed; #45 owns the analysis entry.
      return createdPath(integrationId, outcome.projectId, outcome.kind);
    case "signed-out":
      return "/connect/github";
    default:
      return selectionPath(integrationId, outcome.kind);
  }
}
