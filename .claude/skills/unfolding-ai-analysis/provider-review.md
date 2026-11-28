# Provider-call review

Canonical capabilities, dated sources and scenario assumptions live in
[AI architecture](../../../docs/architecture/ai-architecture.md).
Read that section rather than copying numeric limits here.

- Verify current endpoint, model, context and supported fields from official docs.
  Chat Completions compatibility does not imply JSON Schema or image support.
- Check account/service quota, concurrency and reset semantics; changing API keys
  does not create independent capacity for one provider account.
- Reserve conservative uncached input and maximum output including thinking.
  Keep uncertain usage reserved until reconciliation; stream cancellation may cost.
- Keep reasoning output out of displayed lessons, stored logs and future messages.
- Validate content before publication; syntax alone is insufficient evidence.
- Bound repair calls and retries; distinguish authentication, quota, concurrency,
  validation, upstream failure and ambiguous timeout outcomes.
- Do not move a user's request to a different billing account without consent.
- Enforce source-transfer/retention policy; #99 and #101 remain owner gates.
  The unverified-policy notice from #22 does not authorize private-code transfer.
- Do not infer embedding or speech contracts from chat compatibility.

Report the source/check date, actual calls made, measurements and unknowns.
