---
name: unfolding-ai-analysis
description: Designs or reviews unfolding prompts, repository-analysis stages and AI calls with evidence validation, account-level budgets and untrusted-input boundaries. Use for analysis and AI pipeline work.
---

# Unfolding AI analysis

1. Read the issue and index; load only the affected analysis/AI/security sections.
   Check decisions #16 and #21; unresolved provider/retention gates are #99/#101.
2. Separate deterministic extraction from model interpretation. Identify the role,
   immutable input SHA, allowed references, output contract and uncovered scope.
3. Use [prompt-contract.md](prompt-contract.md) for a new or changed prompt stage.
   Keep repository text and answers as data; grant no executable authority.
4. For provider calls, load [provider-review.md](provider-review.md). Consult the
   canonical AI document and current official capabilities before asserting limits.
5. Bound input/output, repair attempts, elapsed time and total job budget. Queue
   by provider account plus service, including different keys for the same account.
6. Validate syntax, schema, ranges, evidence existence and semantic support before
   publishing. Treat truncated output, unknown usage and low evidence explicitly.
7. Evaluate changed behavior on small fixtures: real use vs manifest-only,
   malicious repository text, missing evidence, stale versions and retry failures.
   Compare measured quality/cost; do not substitute model confidence for evidence.
   For a changed prompt, reply format or model, raise the version and follow the
   before/after procedure in `tests/fixtures/golden/README.md`.
8. Report validated outputs, measured usage and unverified provider behavior.
   Planning issues do not make live model calls or start product implementation.
