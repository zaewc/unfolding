import { notFound } from "next/navigation";

// D3: prototype routes exist only when UNFOLDING_PROTOTYPE=1.
export function requirePrototype() {
  if (process.env.UNFOLDING_PROTOTYPE !== "1") {
    notFound();
  }
}

export const one = (value: string | string[] | undefined) => (Array.isArray(value) ? value[0] : value);

// Review states (?state=<slug>). One vocabulary across screens: loading, empty, error, partial,
// stale, limit (한도 대기), revoked (권한 회수), deleting (삭제 진행), plus screen-specific slugs.
export function pickState<T extends string>(raw: string | string[] | undefined, allowed: readonly T[]): T | null {
  const value = one(raw);
  return allowed.find((slug) => slug === value) ?? null;
}

// Only same-app prototype paths are accepted as a return target (no open redirect). The check runs on the
// normalized URL, so "//host", "/\\host" and "/prototype/../x" (also percent-encoded) fall back.
const ORIGIN = "http://prototype.invalid";
export function safeReturn(from: string | undefined, fallback: string) {
  if (!from?.startsWith("/")) {
    return fallback;
  }
  const url = new URL(from, ORIGIN);
  return url.origin === ORIGIN && url.pathname.startsWith("/prototype/") ? `${url.pathname}${url.search}${url.hash}` : fallback;
}
