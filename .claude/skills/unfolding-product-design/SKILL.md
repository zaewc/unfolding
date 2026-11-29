---
name: unfolding-product-design
description: Designs or reviews unfolding learning screens, flows and UI copy using the approved product direction, code evidence and real data states. Use for product UX work, not backend-only changes.
---

# Unfolding product design

1. Read `docs/README.md`, then only the PRD requirements, user flow and design
   sections relevant to the issue. Follow the Spatial / Explorative lock (#170),
   which supersedes #19's overall direction; proposals are not approval.
2. State the user job, surface, main action, real content and failure states.
   Use the existing design system once one exists. Do not install UI dependencies
   or external skills as part of design work unless the issue authorizes them.
3. Write a compact visual contract: source, density, reading/code/evidence layout,
   creation mode, required states, forbidden patterns and verification method.
   Repository connection belongs in a dedicated permission/consent flow.
4. Map concept, code reference and next exercise. Keep feature and technology
   navigation on the same module/progress identity. Label stale or inferred content.
5. For planning, produce architecture and review gates; stop before UI code.
   Full UI requires owner review of architecture and a scoped fixture prototype.
   Build only the authorized prototype or implementation issue after its gates clear.
6. Load [review-checklist.md](review-checklist.md) when reviewing a proposal or UI.
   For rendered UI, inspect desktop and narrow views, keyboard/focus and real
   loading/empty/error/stale states. Fix observed defects before reporting completion.
7. Report changed behavior, verification evidence and remaining decisions. Separate
   document review, rendered inspection and user testing. Never claim unrun checks.

Design truth: `docs/design/spatial-design-system.md` and its linked specifications.
Use `docs/design/design-principles.md` for token history and
`docs/design/information-architecture.md` for screen responsibilities;
requirements: `docs/product/prd.md`.
Do not copy these documents into a new prompt or reference file.
