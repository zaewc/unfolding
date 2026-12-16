// Server-side read of the user's own GitHub connections (#553, contracts/github-projects.md).
// Stored state only: `active` is not proof of current access, the repository list re-checks it.
// Anything that does not match the contract is "unavailable", never an empty list.
import { apiOrigin, cookieHeader } from "./api.ts";
import { isUuid } from "./projects.ts";

const TIMEOUT_MS = 5000;

export interface Integration {
  id: string;
  status: "pending" | "active" | "suspended";
  accountType: "User" | "Organization";
  repositorySelection: "all" | "selected";
}

export type IntegrationList =
  | { kind: "ok"; integrations: Integration[] }
  | { kind: "signed-out" }
  | { kind: "unavailable" };

const STATUS = new Set(["pending", "active", "suspended"]);
const ACCOUNT = new Set(["User", "Organization"]);
const SELECTION = new Set(["all", "selected"]);

function read(value: unknown): Integration | null {
  const v = value as Record<string, unknown> | null;
  if (
    typeof v !== "object" ||
    v === null ||
    !isUuid(v.integration_id) ||
    typeof v.status !== "string" ||
    !STATUS.has(v.status) ||
    typeof v.account_type !== "string" ||
    !ACCOUNT.has(v.account_type) ||
    typeof v.repository_selection !== "string" ||
    !SELECTION.has(v.repository_selection)
  ) {
    return null;
  }
  return {
    id: v.integration_id,
    status: v.status as Integration["status"],
    accountType: v.account_type as Integration["accountType"],
    repositorySelection: v.repository_selection as Integration["repositorySelection"],
  };
}

export async function listIntegrations(token: string): Promise<IntegrationList> {
  try {
    const response = await fetch(`${apiOrigin()}/integrations/github`, {
      headers: { cookie: cookieHeader(token) },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 401) {
      return { kind: "signed-out" };
    }
    if (!response.ok) {
      return { kind: "unavailable" };
    }
    const body = (await response.json()) as Record<string, unknown> | null;
    const items = body?.integrations;
    if (!Array.isArray(items)) {
      return { kind: "unavailable" };
    }
    const integrations = items.map(read);
    if (integrations.some((i) => i === null)) {
      return { kind: "unavailable" };
    }
    return { kind: "ok", integrations: integrations as Integration[] };
  } catch {
    return { kind: "unavailable" };
  }
}
