import { NextResponse, type NextRequest } from "next/server";
import { contentSecurityPolicy, newNonce } from "./src/_app/security-headers.ts";

/** Enforced CSP with a fresh script nonce per request (#583). */
export function proxy(request: NextRequest) {
  const csp = contentSecurityPolicy(newNonce(), process.env.NODE_ENV === "development");
  // Next.js reads the nonce from the request's CSP header and adds it to its scripts.
  const headers = new Headers(request.headers);
  headers.set("Content-Security-Policy", csp);
  const response = NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", csp);
  return response;
}

// Static assets and prefetches carry no HTML, so they skip the nonce (Next.js CSP guide).
export const config = {
  matcher: [
    {
      source: "/((?!_next/static/|_next/image$|(?:favicon\\.ico|icon\\.png|apple-icon\\.png)$).*)",
      missing: [
        { type: "header", key: "next-router-prefetch" },
        { type: "header", key: "purpose", value: "prefetch" },
      ],
    },
  ],
};
