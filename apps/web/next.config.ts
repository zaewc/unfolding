import type { NextConfig } from "next";
import { securityHeaderRules } from "./src/_app/security-headers.ts";

const nextConfig: NextConfig = {
  headers: () => Promise.resolve(securityHeaderRules()),
};

export default nextConfig;
