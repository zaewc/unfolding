export { metadata, RootLayout as default } from "@/_app";

// Nonce CSP (#583): every page renders per request so its scripts get the nonce.
export const dynamic = "force-dynamic";
