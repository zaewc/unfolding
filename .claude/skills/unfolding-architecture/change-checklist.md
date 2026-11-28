# Architecture change checklist

- Which module owns the write? Are cross-module changes explicit contracts?
- Can another user's project ID, cached response or background job cross tenancy?
- Does access revocation block reads, new calls and publication of in-flight jobs?
- Are evidence references tied to one immutable commit/blob and valid ranges?
- Does a lesson update preserve assessment attempts and prior verified history?
- Are rename, delete, split/merge and branch changes explicit where affected?
- Does the transaction make state and work registration atomic?
- Can an expired worker publish after another worker claims the job?
- Are ambiguous external-call outcomes and unknown usage accounted for?
- Are secrets, source, answers and raw prompts excluded from logs/trace payloads?
- Does deletion cover derived content/cache and survive retry/backup restore?
- Is a new dependency required by the issue, with alternatives, maintenance,
  license and size addressed in the PR?

Choose the smallest applicable checks. For docs, run the documentation checker.
For code, test the changed behavior plus affected invariants; leave broad suites
to CI. Return concrete findings, not a technology inventory.
