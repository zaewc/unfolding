// Server-side access to the API session. Imported only by server components and
// server actions; the session cookie is HttpOnly and never reaches browser code.
// Nothing but this comment stops a client component from importing it (the
// `server-only` package would, but adding it needs its own review).

export const SESSION_COOKIE = "unfolding_session";

const TOKEN_SHAPE = /^[A-Za-z0-9_-]{1,128}$/;
const TIMEOUT_MS = 5000;

export function apiOrigin(): string {
  return process.env.UNFOLDING_API_ORIGIN ?? "http://127.0.0.1:3001";
}

/** Must equal the API's UNFOLDING_WEB_ORIGIN: the API compares logout's Origin with it. */
export function webOrigin(): string {
  return process.env.UNFOLDING_WEB_ORIGIN ?? "http://127.0.0.1:3000";
}

export function isSessionToken(value: string | undefined): value is string {
  return value !== undefined && TOKEN_SHAPE.test(value);
}

export function cookieHeader(token: string): string {
  return `${SESSION_COOKIE}=${token}`;
}

export type SessionState =
  | { kind: "signed-in"; userId: string; login: string | null }
  | { kind: "signed-out" }
  /** The API did not answer usefully; not the same as being signed out. */
  | { kind: "unavailable" };

export async function readSession(token: string | undefined): Promise<SessionState> {
  if (!isSessionToken(token)) {
    return { kind: "signed-out" };
  }
  try {
    const response = await fetch(`${apiOrigin()}/auth/session`, {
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
    const body: unknown = await response.json();
    if (typeof body !== "object" || body === null || !("user_id" in body)) {
      return { kind: "unavailable" };
    }
    const { user_id: userId } = body;
    if (typeof userId !== "string") {
      return { kind: "unavailable" };
    }
    const login = "login" in body && typeof body.login === "string" ? body.login : null;
    return { kind: "signed-in", userId, login };
  } catch {
    return { kind: "unavailable" };
  }
}

/**
 * ended: the API confirmed (204). refused: the API rejected the request (403, a
 * configuration mismatch that retrying cannot fix). unavailable: anything else.
 */
export type LogoutOutcome = "ended" | "refused" | "unavailable";

export async function endSession(token: string): Promise<LogoutOutcome> {
  try {
    const response = await fetch(`${apiOrigin()}/auth/logout`, {
      method: "POST",
      headers: { cookie: cookieHeader(token), origin: webOrigin() },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 204) {
      return "ended";
    }
    return response.status === 403 ? "refused" : "unavailable";
  } catch {
    return "unavailable";
  }
}

/**
 * Where the API sends the browser to install the GitHub App. Only a GitHub https
 * URL is followed; anything else counts as unavailable.
 * signed-out: 401. refused: 403 (Origin mismatch, retrying cannot fix it).
 * unavailable: the route is missing (#282 not merged), the provider is down, or the
 * answer is not a usable redirect.
 */
export type InstallStart =
  | { kind: "redirect"; location: string }
  | { kind: "signed-out" }
  | { kind: "refused" }
  | { kind: "unavailable" };

const INSTALL_HOSTS = new Set(["github.com"]);

export function isInstallLocation(value: string | null): value is string {
  if (value === null) {
    return false;
  }
  try {
    const url = new URL(value);
    return url.protocol === "https:" && INSTALL_HOSTS.has(url.hostname);
  } catch {
    return false;
  }
}

export async function startInstall(token: string): Promise<InstallStart> {
  try {
    const response = await fetch(`${apiOrigin()}/integrations/github/install`, {
      method: "POST",
      headers: { cookie: cookieHeader(token), origin: webOrigin() },
      cache: "no-store",
      redirect: "manual",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (response.status === 401) {
      return { kind: "signed-out" };
    }
    if (response.status === 403) {
      return { kind: "refused" };
    }
    const location = response.headers.get("location");
    if (response.status >= 300 && response.status < 400 && isInstallLocation(location)) {
      return { kind: "redirect", location };
    }
    return { kind: "unavailable" };
  } catch {
    return { kind: "unavailable" };
  }
}
