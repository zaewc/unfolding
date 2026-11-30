// FSD boundary rules for apps/web, built on ESLint's core `no-restricted-imports`
// (no extra dependency). Layout and rules: docs/design/frontend-structure.md.
//
// Layers, top to bottom. `app/` (Next.js routes) is an entry point, not a layer.
// `_app/` and `_pages/` carry underscores so Next.js does not treat them as routers.
import { existsSync, readdirSync } from "node:fs";
import path from "node:path";

const LAYERS = ["_app", "_pages", "widgets", "features", "entities", "shared"];
// Layers whose children are slices (one folder per slice). `_app` and `shared`
// are organised by segment, so cross-folder imports inside them are allowed.
const SLICED = new Set(["_pages", "widgets", "features", "entities"]);

const msg = {
  upward: "FSD: a layer may only import from layers below it.",
  cross: "FSD: slices on the same layer must not import each other.",
  deep: "FSD: import a slice only through its public API (index.ts), e.g. '@/features/x'.",
  relative:
    "FSD: relative imports must stay inside the slice (slice/segment/file). Use the '@/' alias with the public API for anything else.",
};

// `@/<layer>/<slice>/<anything>` bypasses the slice's index.ts.
const deep = { group: ["@/*/*/**"], message: msg.deep };

const aliasOf = (layers) => ({
  group: layers.flatMap((l) => [`@/${l}`, `@/${l}/**`]),
  message: msg.upward,
});

// A relative path that names another layer folder is a cross-layer import.
const relativeLayer = (layers) => ({
  regex: `^\\.{1,2}(/\\.\\.)*/(${layers.join("|")})(/|$)`,
  message: msg.upward,
});

export function fsdBoundaryConfigs(srcDir) {
  const configs = [];
  const rule = (patterns) => ["error", { patterns }];

  LAYERS.forEach((layer, i) => {
    const above = LAYERS.slice(0, i);
    const base = [deep, ...(above.length ? [aliasOf(above), relativeLayer(above)] : [])];
    const files = `apps/web/src/${layer}`;

    if (!SLICED.has(layer)) {
      configs.push({
        files: [`${files}/**/*.{ts,tsx,mjs}`],
        rules: { "no-restricted-imports": rule(base) },
      });
      return;
    }

    const dir = path.join(srcDir, layer);
    const slices = existsSync(dir)
      ? readdirSync(dir, { withFileTypes: true })
          .filter((d) => d.isDirectory())
          .map((d) => d.name)
      : [];
    for (const slice of slices) {
      const others = slices.filter((s) => s !== slice);
      const cross = others.length
        ? [
            {
              group: others.flatMap((s) => [`@/${layer}/${s}`, `@/${layer}/${s}/**`]),
              message: msg.cross,
            },
          ]
        : [];
      // Slice root files (index.ts) may not use `..`; segment files (ui/, model/)
      // may use one `..` to reach a sibling segment of their own slice.
      configs.push(
        {
          files: [`${files}/${slice}/*.{ts,tsx}`],
          rules: {
            "no-restricted-imports": rule([
              ...base,
              ...cross,
              { regex: "^\\.\\.(/|$)", message: msg.relative },
            ]),
          },
        },
        {
          files: [`${files}/${slice}/*/**/*.{ts,tsx}`],
          rules: {
            "no-restricted-imports": rule([
              ...base,
              ...cross,
              { regex: "^\\.\\./\\.\\.(/|$)", message: msg.relative },
            ]),
          },
        },
      );
    }
  });

  // Route entry points may use any layer, but only through public APIs.
  configs.push({
    files: ["apps/web/app/**/*.{ts,tsx}"],
    rules: { "no-restricted-imports": rule([deep]) },
  });
  return configs;
}
