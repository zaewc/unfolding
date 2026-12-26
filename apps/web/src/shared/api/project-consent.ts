// Server-side calls for one project's code transfer consent (contracts/github-projects.md
// #558, #630). Reading and withdrawing need only the owner; granting also needs the
// repository to be reachable and the user's own consent.
import { apiOrigin, cookieHeader, webOrigin } from "./api.ts";
import { errorCode } from "./error-code.ts";

const TIMEOUT_MS = 5000;

export interface ProjectConsent {
  granted: boolean;
  /** The notice of the current consent; null without one. */
  noticeVersion: number | null;
  /** The user's own consent is given and the switch is on. Otherwise nothing is sent. */
  userConsentUsable: boolean;
}

type Missing = "signed-out" | "not-found" | "deleting";

export type ProjectConsentRead = { kind: "ok"; consent: ProjectConsent } | { kind: Missing | "unavailable" };

/**
 * Only "saved" means the API confirmed the write. user-consent: the user's own consent is
 * missing or the switch is off. no-access: the repository cannot be reached with the
 * current GitHub connection. unknown: no usable answer.
 */
export type ProjectConsentWrite = "saved" | "user-consent" | "no-access" | "unknown" | Missing;

const url = (projectId: string) => `${apiOrigin()}/projects/${projectId}/code-transfer-consent`;

async function missing(response: Response): Promise<Missing | null> {
  switch (response.status) {
    case 401:
      return "signed-out";
    case 404:
      return "not-found";
    case 503:
      return (await errorCode(response)) === "deletion_pending" ? "deleting" : null;
    default:
      return null;
  }
}

/** `projectId` is already a UUID. Never rejects. */
export async function readProjectConsent(token: string, projectId: string): Promise<ProjectConsentRead> {
  try {
    const response = await fetch(url(projectId), {
      headers: { cookie: cookieHeader(token) },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!response.ok) {
      return { kind: (await missing(response)) ?? "unavailable" };
    }
    const body = (await response.json()) as Record<string, unknown> | null;
    const version = body?.notice_version;
    if (
      typeof body?.granted !== "boolean" ||
      typeof body.user_consent_usable !== "boolean" ||
      (typeof version !== "number" && version !== null)
    ) {
      return { kind: "unavailable" };
    }
    return {
      kind: "ok",
      consent: { granted: body.granted, noticeVersion: version, userConsentUsable: body.user_consent_usable },
    };
  } catch {
    return { kind: "unavailable" };
  }
}

export async function writeProjectConsent(
  token: string,
  projectId: string,
  granted: boolean,
  noticeVersion: number,
): Promise<ProjectConsentWrite> {
  try {
    const response = await fetch(url(projectId), {
      method: "POST",
      headers: { cookie: cookieHeader(token), origin: webOrigin(), "content-type": "application/json" },
      body: JSON.stringify({ granted, notice_version: noticeVersion }),
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 204) {
      return "saved";
    }
    if (response.status === 403) {
      return (await errorCode(response)) === "code_transfer_consent_required" ? "user-consent" : "no-access";
    }
    return (await missing(response)) ?? "unknown";
  } catch {
    return "unknown";
  }
}
