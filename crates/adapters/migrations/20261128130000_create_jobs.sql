-- Background job queue (#26). Workers claim with FOR UPDATE SKIP LOCKED in a
-- short transaction and hold no lock during the work. Every claim increments
-- `fence`; completion, failure and heartbeats must present the fence they got,
-- so a worker whose lease expired cannot publish after another claimed the job.
-- project_id gets its foreign key when the projects table exists.

CREATE TABLE jobs (
    id                uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind              text        NOT NULL CHECK (kind <> ''),
    project_id        uuid,
    dedupe_key        text        CHECK (dedupe_key <> ''),
    payload           jsonb       NOT NULL DEFAULT '{}'::jsonb,
    priority          smallint    NOT NULL DEFAULT 0,
    state             text        NOT NULL DEFAULT 'queued'
                      CHECK (state IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')),
    attempts          integer     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts      integer     NOT NULL DEFAULT 5 CHECK (max_attempts > 0),
    fence             bigint      NOT NULL DEFAULT 0,
    run_at            timestamptz NOT NULL DEFAULT now(),
    lease_until       timestamptz,
    cancel_requested  boolean     NOT NULL DEFAULT false,
    last_error        text,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    finished_at       timestamptz,
    CHECK ((state = 'running') = (lease_until IS NOT NULL))
);

-- Idempotent enqueue: one live or successful job per (kind, dedupe_key).
-- Failed and cancelled jobs do not block a new attempt with the same key.
CREATE UNIQUE INDEX jobs_dedupe_idx ON jobs (kind, dedupe_key)
    WHERE dedupe_key IS NOT NULL AND state IN ('queued', 'running', 'succeeded');

CREATE INDEX jobs_claim_idx ON jobs (priority DESC, run_at) WHERE state = 'queued';
CREATE INDEX jobs_lease_idx ON jobs (lease_until) WHERE state = 'running';
