-- Account deletion (#256). `users.deletion_started_at` is the "blocked" state:
-- session validation rejects the user from then on. `deleted_accounts` is the
-- PII-free tombstone (opaque id and time only) written in the same transaction
-- that deletes the user row; it keeps the id from being revived.
ALTER TABLE users ADD COLUMN deletion_started_at timestamptz;

-- Jobs started on behalf of a user. No foreign key on purpose: deletion cancels
-- and removes these rows itself, and a stale worker must fail on the fence.
ALTER TABLE jobs ADD COLUMN owner_id uuid;
CREATE INDEX jobs_owner_idx ON jobs (owner_id) WHERE owner_id IS NOT NULL;

CREATE TABLE deleted_accounts (
    id         uuid        PRIMARY KEY,
    deleted_at timestamptz NOT NULL DEFAULT now()
);

CREATE FUNCTION reject_deleted_account() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    subject uuid;
BEGIN
    IF TG_TABLE_NAME = 'users' THEN
        subject := NEW.id;
    ELSE
        subject := NEW.owner_id;
    END IF;
    IF subject IS NOT NULL AND (
        EXISTS (SELECT 1 FROM deleted_accounts WHERE id = subject)
        OR (TG_TABLE_NAME = 'jobs' AND EXISTS (
            SELECT 1 FROM users WHERE id = subject AND deletion_started_at IS NOT NULL))
    ) THEN
        RAISE EXCEPTION 'account is deleted or being deleted';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER users_reject_deleted BEFORE INSERT ON users
    FOR EACH ROW EXECUTE FUNCTION reject_deleted_account();
CREATE TRIGGER jobs_reject_deleted BEFORE INSERT ON jobs
    FOR EACH ROW EXECUTE FUNCTION reject_deleted_account();
