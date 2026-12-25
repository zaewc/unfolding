// Server-side read of the user's own consent state (crates/app/src/consent.rs).
import { apiOrigin, cookieHeader } from "./api.ts";

const TIMEOUT_MS = 5000;

/**
 * Whether the user's `ai_code` consent is usable now, which a code transfer consent needs.
 * Only a hint for the screen: the API decides again when the consent is sent. A failed read
 * or an unexpected shape is `false`, never an error, so nothing else on the page depends on it.
 */
export async function readAiCodeUsable(token: string): Promise<boolean> {
  try {
    const response = await fetch(`${apiOrigin()}/consents`, {
      headers: { cookie: cookieHeader(token) },
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!response.ok) {
      return false;
    }
    const body = (await response.json()) as { items?: unknown } | null;
    const items: unknown = body?.items;
    return (
      Array.isArray(items) &&
      items.some((i: { item?: unknown; usable?: unknown } | null) => i?.item === "ai_code" && i.usable === true)
    );
  } catch {
    return false;
  }
}
