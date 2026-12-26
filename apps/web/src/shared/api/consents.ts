// Server-side calls for the user's own code transfer consent (crates/app/src/consent.rs).
import { apiOrigin, cookieHeader, webOrigin } from "./api.ts";

const TIMEOUT_MS = 5000;

/**
 * What the `ai_code` consent covers, stored with the record: provider and kind of data.
 * A different provider or kind needs a new value and a new consent.
 */
const CODE_SCOPE = "jeb:repository-code";

export interface CodeConsent {
  granted: boolean;
  /** The server accepts a new consent now (the transfer switch is on). */
  available: boolean;
  /** Granted and available: a project consent is accepted and code may be sent. */
  usable: boolean;
  /** The notice of the latest decision, kept after a withdrawal; null when never decided. */
  noticeVersion: number | null;
}

export type CodeConsentRead =
  | { kind: "ok"; consent: CodeConsent }
  | { kind: "signed-out" }
  | { kind: "unavailable" };

function readCode(body: unknown): CodeConsent | null {
  const items: unknown = (body as { items?: unknown } | null)?.items;
  if (!Array.isArray(items)) {
    return null;
  }
  const code = items.find((i: { item?: unknown } | null) => i?.item === "ai_code") as
    | Record<string, unknown>
    | undefined;
  if (
    code === undefined ||
    typeof code.granted !== "boolean" ||
    typeof code.available !== "boolean" ||
    typeof code.usable !== "boolean"
  ) {
    return null;
  }
  return {
    granted: code.granted,
    available: code.available,
    usable: code.usable,
    noticeVersion: typeof code.notice_version === "number" ? code.notice_version : null,
  };
}

export async function readCodeConsent(token: string): Promise<CodeConsentRead> {
  try {
    const response = await fetch(`${apiOrigin()}/consents`, {
      headers: { cookie: cookieHeader(token) },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 401) {
      return { kind: "signed-out" };
    }
    const consent = response.ok ? readCode(await response.json()) : null;
    return consent === null ? { kind: "unavailable" } : { kind: "ok", consent };
  } catch {
    return { kind: "unavailable" };
  }
}

/**
 * Whether the user's `ai_code` consent is usable now, which a project's consent needs.
 * Only a hint for the screen: the API decides again when the consent is sent. A failed read
 * is `false`, never an error, so nothing else on the page depends on it.
 */
export async function readAiCodeUsable(token: string): Promise<boolean> {
  const read = await readCodeConsent(token);
  return read.kind === "ok" && read.consent.usable;
}

/**
 * saved: the API answered with the new state. refused: 400 or 403, nothing was written.
 * unknown: no usable answer, so the write may or may not have happened.
 */
export type ConsentWrite = "saved" | "refused" | "signed-out" | "unknown";

async function write(token: string, action: string, body: object | null, granted: boolean): Promise<ConsentWrite> {
  try {
    const response = await fetch(`${apiOrigin()}/consents/ai_code/${action}`, {
      method: "POST",
      headers: {
        cookie: cookieHeader(token),
        origin: webOrigin(),
        ...(body === null ? {} : { "content-type": "application/json" }),
      },
      ...(body === null ? {} : { body: JSON.stringify(body) }),
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 401) {
      return "signed-out";
    }
    if (response.status === 400 || response.status === 403) {
      return "refused";
    }
    const state = response.ok ? readCode(await response.json()) : null;
    return state?.granted === granted ? "saved" : "unknown";
  } catch {
    return "unknown";
  }
}

/** Call only after the user checked both the consent and the age confirmation. */
export function grantCodeConsent(token: string, noticeVersion: number): Promise<ConsentWrite> {
  return write(
    token,
    "grant",
    { scope: CODE_SCOPE, notice_version: noticeVersion, age_14_plus_confirmed: true },
    true,
  );
}

export function withdrawCodeConsent(token: string): Promise<ConsentWrite> {
  return write(token, "withdraw", null, false);
}
