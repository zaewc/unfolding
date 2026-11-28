# Prompt stage contract template

Fill only fields that materially define the changed stage.

- Issue / owning role:
- Input: project, snapshot SHA, analyzer/config version, permitted reference IDs.
- Input scope: included files/ranges, redactions, missing/unsupported regions.
- Trust boundary: system policy vs untrusted repository/annotation/answer data.
- Task: one bounded analysis or generation result; no repository execution.
- Output schema/version: allowed fields, enums, sizes, fact/inference/evidence level.
- Evidence: required references per claim; no invented paths or reasons.
- Validation: syntax, types, reference/commit/range integrity and semantic checks.
- Publication gate: permissions, generation, evidence and content freshness.
- Budget: account/service, maximum input/output, deadline, repair/retry allowance.
- Cache identity: project boundary, input hashes, prompt/schema/model version.
- Failure: truncated/refused/invalid/low-evidence output, unknown usage, cancellation.
- Evaluation fixture and expected behavior:

Use stable policy/schema before immutable evidence and variable task data when
cache-friendly. Never include a credential or reasoning trace in this template.
