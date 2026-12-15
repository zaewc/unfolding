/** Response headers for every web route (#510). Read by `next.config.ts`. */

/**
 * Report-only for now: SSR emits `style` attributes and Next.js inline scripts,
 * so enforcing needs nonces or `'unsafe-inline'` first (owner decision, #510).
 * ponytail: no report endpoint; violations show in the browser console only.
 */
export const CSP_REPORT_ONLY = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self'",
  "img-src 'self' data:",
  "font-src 'self'",
  "connect-src 'self'",
  "object-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
].join("; ");

interface Header {
  key: string;
  value: string;
}

export const SECURITY_HEADERS: Header[] = [
  // frame-ancestors is ignored in report-only, so it is enforced on its own.
  { key: "Content-Security-Policy", value: "frame-ancestors 'none'" },
  { key: "Content-Security-Policy-Report-Only", value: CSP_REPORT_ONLY },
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
