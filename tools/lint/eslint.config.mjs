// Strict lint for apps/web. Lives in its own workspace package because
// typescript-eslint needs the TypeScript JS API (typescript 6.x), which
// typescript 7 (used by the web app for tsc) does not ship.
import path from "node:path";
import { defineConfig, globalIgnores } from "eslint/config";
import nextVitals from "eslint-config-next/core-web-vitals";
import tseslint from "typescript-eslint";
import { fsdBoundaryConfigs } from "./fsd-boundaries.mjs";

const web = path.resolve(import.meta.dirname, "../../apps/web");

export default defineConfig([
  globalIgnores(["**/.next/**", "**/node_modules/**", "**/next-env.d.ts"]),
  ...nextVitals,
  { settings: { next: { rootDir: web } } },
  {
    files: ["apps/web/**/*.{ts,tsx}"],
    extends: [tseslint.configs.strictTypeChecked, tseslint.configs.stylisticTypeChecked],
    languageOptions: {
      parserOptions: { projectService: true, tsconfigRootDir: web },
    },
    rules: {
      "@typescript-eslint/consistent-type-imports": "error",
      "@typescript-eslint/restrict-template-expressions": [
        "error",
        { allowNumber: true },
      ],
    },
  },
  {
    files: ["apps/web/**/*.{js,mjs,ts,tsx}"],
    rules: {
      eqeqeq: ["error", "always"],
      curly: ["error", "all"],
      "no-console": "error",
      "no-var": "error",
      "prefer-const": "error",
      "no-throw-literal": "error",
      "no-implicit-coercion": "error",
      "react/jsx-no-useless-fragment": "error",
      "react/self-closing-comp": "error",
      "jsx-a11y/alt-text": "error",
      "jsx-a11y/anchor-is-valid": "error",
    },
  },
  // FSD layer boundaries (docs/design/frontend-structure.md).
  ...fsdBoundaryConfigs(path.join(web, "src")),
  {
    // node:test registers tests synchronously and its runner awaits them; the
    // returned promises are not meant to be awaited by the caller. This turns the
    // rule off for every test file, so await real async work inside the tests.
    files: ["apps/web/**/*.test.ts"],
    rules: { "@typescript-eslint/no-floating-promises": "off" },
  },
  {
    files: ["apps/web/**/*.mjs"],
    extends: [tseslint.configs.disableTypeChecked],
  },
]);
