-- Access records of operators who read users' data (#589): who, when, from where, whose
-- data and what for (docs/security/developer-data-privacy.md, "기록 종류별 보관 기간").
-- They are kept for at least one year, apart from ai_usage and its 180-day purge. No
-- foreign key: deleting an account must not remove the record of who read its data.
-- The trigger stops mistakes and application bugs. It does not stop the table owner, who
-- can drop it; the deployment must give the application a role that is not the owner.

CREATE TABLE operator_access_records (
    id                      bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    operator_github_user_id bigint      NOT NULL,
    accessed_at             timestamptz NOT NULL DEFAULT now(),
    -- The TCP peer. IPv6 is kept as its /64.
    source_address          inet        NOT NULL,
    action                  text        NOT NULL CHECK (action ~ '^[a-z_.]{1,64}$'),
    -- Users whose data was in the answer. Empty when it held none.
    subject_user_ids        uuid[]      NOT NULL
);

CREATE INDEX operator_access_records_accessed_at_idx ON operator_access_records (accessed_at);

CREATE FUNCTION operator_access_records_protect() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.accessed_at <= now() - interval '1 year' THEN
            RETURN OLD;
        END IF;
    END IF;
    RAISE EXCEPTION 'operator_access_records is append-only for one year';
END;
$$;

CREATE TRIGGER operator_access_records_keep_rows
    BEFORE UPDATE OR DELETE ON operator_access_records
    FOR EACH ROW EXECUTE FUNCTION operator_access_records_protect();
CREATE TRIGGER operator_access_records_keep_table
    BEFORE TRUNCATE ON operator_access_records
    FOR EACH STATEMENT EXECUTE FUNCTION operator_access_records_protect();
