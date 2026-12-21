/** Response headers for every web route (#510, #583). */

/** A fresh base64 nonce from 16 crypto-random bytes. Never cache or log it. */
export function newNonce(): string {
  return Buffer.from(crypto.getRandomValues(new Uint8Array(16))).toString("base64");
}

/**
 * Enforced CSP, built per request by `proxy.ts` (#583). Next.js reads the nonce
 * from this header on the request and puts it on its own scripts. Styles keep
 * `'unsafe-inline'`: SSR `style="..."` attributes cannot carry a nonce, and a
 * nonce in style-src would make browsers ignore `'unsafe-inline'`. Dev adds
 * `'unsafe-eval'`, which React needs only in development.
 */
export function contentSecurityPolicy(nonce: string, dev = false): string {
  return [
    "default-src 'self'",
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic'${dev ? " 'unsafe-eval'" : ""}`,
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data:",
    "font-src 'self'",
    "connect-src 'self'",
    "object-src 'none'",
    "base-uri 'self'",
    "form-action 'self'",
    "frame-ancestors 'none'",
  ].join("; ");
}

interface Header {
  key: string;
  value: string;
}

/** Static headers from `next.config.ts`. The CSP comes from `proxy.ts`. */
export const SECURITY_HEADERS: Header[] = [
  { key: "X-Frame-Options", value: "DENY" },
  { key: "X-Content-Type-Options", value: "nosniff" },
  { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
  { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=(), payment=(), usb=()" },
];

/** Sent only when the request reached the proxy over https (`x-forwarded-proto`). */
export const HSTS: Header = { key: "Strict-Transport-Security", value: "max-age=31536000" };

export function securityHeaderRules() {
  return [
    { source: "/:path*", headers: SECURITY_HEADERS },
    {
      source: "/:path*",
      has: [{ type: "header" as const, key: "x-forwarded-proto", value: "https" }],
      headers: [HSTS],
    },
  ];
}
