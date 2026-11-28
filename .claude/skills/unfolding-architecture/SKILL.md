---
name: unfolding-architecture
description: Plans or reviews unfolding module, data, API and job changes against project ownership, immutable evidence and versioned learning contracts. Use when changing domain or infrastructure boundaries.
---

# Unfolding architecture

1. Read the issue and document index. Load only the affected system-overview,
   domain-model, analysis or security sections. Check decisions #16–#18/#20 and
   unresolved provider/retention gates #99/#101 before handling real data.
2. Identify the owning module, input/output contract and caller. Prefer a small
   change within the modular monolith; justify new processes or dependencies.
3. Trace authorization from service user through ProjectMember and current GitHub
   access to job execution, cache lookup and publication. Never trust an ID alone.
4. Preserve immutable snapshot/evidence and lesson/assessment versions. Explain
   migration, feature identity and historical progress effects before changing them.
5. For jobs, specify deduplication, lease/fencing, cancellation/generation,
   transaction boundaries and external-call ambiguity. Avoid exactly-once claims.
6. Load [change-checklist.md](change-checklist.md) for affected failure paths.
7. Planning issues produce proposals only. Implementation issues require the
   relevant owner decisions first, then targeted behavior/invariant verification.
8. Report contract changes, evidence, unresolved risks and follow-up issues.
   Keep local tests, CI, deployment and operational proof separate.

Entity names come from `docs/architecture/domain-model.md`; do not invent aliases
or duplicate that document into a second schema source.
