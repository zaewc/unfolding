-- AI usage ledger (#39): one row per provider call, numbers and identifiers only.
-- There is deliberately no column that can hold prompt, response or error text.
-- A row is `reserved` before the call. `unconfirmed` means the call may have been
-- billed and its cost is unknown; a row left `reserved` was never settled.
-- Reserved amounts and cancellation belong to #40. Retention is open (#101).
-- job_id is the caller's identifier, without a foreign key: usage must outlive
-- a purged job. KST accounting days are derived from started_at.

CREATE TABLE ai_usage (
    account           text        NOT NULL CHECK (account <> ''),
    service           text        NOT NULL CHECK (service <> ''),
    call_id           text        NOT NULL CHECK (call_id <> ''),
    job_id            text        NOT NULL CHECK (job_id <> ''),
    model             text        NOT NULL CHECK (model <> ''),
    state             text        NOT NULL CHECK (state IN ('reserved', 'confirmed', 'unconfirmed')),
    prompt_tokens     bigint      CHECK (prompt_tokens >= 0),
    cached_tokens     bigint      CHECK (cached_tokens >= 0),
    completion_tokens bigint      CHECK (completion_tokens >= 0),
    micro_credits     bigint      CHECK (micro_credits >= 0),
    error_kind        text        CHECK (error_kind IN (
                          'invalid_request', 'auth', 'permission', 'quota_exhausted',
                          'rate_limited', 'upstream', 'unavailable', 'timeout',
                          'transport', 'truncated', 'unexpected')),
    latency_ms        bigint      CHECK (latency_ms >= 0),
    started_at        timestamptz NOT NULL DEFAULT now(),
    settled_at        timestamptz,
    PRIMARY KEY (account, service, call_id),
    CHECK ((state = 'confirmed') = (micro_credits IS NOT NULL)),
    CHECK (cached_tokens <= prompt_tokens),
    CHECK ((state = 'reserved') = (settled_at IS NULL))
);

CREATE INDEX ai_usage_account_started_idx ON ai_usage (account, service, started_at);

-- A job with an unsettled call cannot start another: its outcome is unknown.
CREATE UNIQUE INDEX ai_usage_one_reserved_idx ON ai_usage (account, service, job_id)
    WHERE state = 'reserved';
