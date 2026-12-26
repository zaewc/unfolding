-- Requests to the AI provider to delete what we sent it (#587, design in the issue).
-- One item per user and provider account/service: the provider request carries no user,
-- project or call id of ours, so the only handle is the account, the service and the call
-- period. The period and count cover all of the user's calls for that account/service,
-- copied from ai_usage (it loses the user link on account deletion and is purged after 180
-- days). There is no project column, so project deletion never touches these rows; account
-- deletion only clears user_id. `completed` means the provider said it deleted, not that we
-- verified it. Retention is open (#101).

CREATE TABLE ai_provider_deletion_requests (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       uuid        REFERENCES users (id) ON DELETE SET NULL,
    account       text        NOT NULL CHECK (account <> ''),
    service       text        NOT NULL CHECK (service <> ''),
    first_call_at timestamptz NOT NULL,
    last_call_at  timestamptz NOT NULL,
    call_count    bigint      NOT NULL CHECK (call_count > 0),
    triggers      text[]      NOT NULL CHECK (
                      cardinality(triggers) > 0
                      AND triggers <@ ARRAY['ai_code_withdrawn', 'code_transfer_withdrawn',
                                            'project_deleted', 'account_deleted']),
    status        text        NOT NULL DEFAULT 'pending'
                      CHECK (status IN ('pending', 'requested', 'completed', 'refused')),
    -- Stable codes only, never free text.
    outcome       text,
    created_at    timestamptz NOT NULL DEFAULT now(),
    requested_at  timestamptz,
    resolved_at   timestamptz,
    CHECK (first_call_at <= last_call_at),
    CHECK ((status = 'pending') = (requested_at IS NULL)),
    CHECK ((status IN ('pending', 'requested')) = (resolved_at IS NULL)),
    CHECK (CASE status
               WHEN 'completed' THEN outcome = 'provider_confirmed'
               WHEN 'refused' THEN outcome IN ('provider_unidentifiable', 'provider_refused')
               ELSE outcome IS NULL
           END)
);

-- One open item per user and account/service; withdrawals racing each other merge into it.
CREATE UNIQUE INDEX ai_provider_deletion_requests_pending_idx
    ON ai_provider_deletion_requests (user_id, account, service) WHERE status = 'pending';
CREATE INDEX ai_provider_deletion_requests_user_idx
    ON ai_provider_deletion_requests (user_id, account, service);

-- Status only moves forward (pending -> requested -> completed or refused). Once requested,
-- the period, count and triggers are what was asked and stay fixed; user_id may only be
-- cleared (account deletion).
CREATE FUNCTION ai_provider_deletion_requests_forward() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.user_id IS DISTINCT FROM OLD.user_id AND NEW.user_id IS NOT NULL THEN
        RAISE EXCEPTION 'ai_provider_deletion_requests.user_id can only be cleared';
    END IF;
    IF (NEW.id, NEW.account, NEW.service, NEW.created_at)
        IS DISTINCT FROM (OLD.id, OLD.account, OLD.service, OLD.created_at) THEN
        RAISE EXCEPTION 'ai_provider_deletion_requests identity is fixed';
    END IF;
    IF OLD.status <> 'pending'
       AND (NEW.first_call_at, NEW.last_call_at, NEW.call_count, NEW.triggers, NEW.requested_at)
           IS DISTINCT FROM
           (OLD.first_call_at, OLD.last_call_at, OLD.call_count, OLD.triggers, OLD.requested_at) THEN
        RAISE EXCEPTION 'ai_provider_deletion_requests scope is fixed once requested';
    END IF;
    IF NOT (NEW.status = OLD.status
            OR (OLD.status = 'pending' AND NEW.status = 'requested')
            OR (OLD.status = 'requested' AND NEW.status IN ('completed', 'refused'))) THEN
        RAISE EXCEPTION 'ai_provider_deletion_requests status only moves forward';
    END IF;
    IF OLD.status IN ('completed', 'refused')
       AND (NEW.outcome, NEW.resolved_at) IS DISTINCT FROM (OLD.outcome, OLD.resolved_at) THEN
        RAISE EXCEPTION 'ai_provider_deletion_requests result is final';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ai_provider_deletion_requests_forward
    BEFORE UPDATE ON ai_provider_deletion_requests
    FOR EACH ROW EXECUTE FUNCTION ai_provider_deletion_requests_forward();
