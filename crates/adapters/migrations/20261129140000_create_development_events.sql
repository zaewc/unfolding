-- Verified provider deliveries (#32). Keyed by the provider's delivery id so a
-- redelivery is recognised. Metadata only: the payload body, which can contain
-- code, is never stored here.

CREATE TABLE development_events (
    provider        text        NOT NULL CHECK (provider = 'github'),
    delivery_id     text        NOT NULL CHECK (delivery_id <> '' AND length(delivery_id) <= 128),
    event_type      text        NOT NULL CHECK (event_type <> '' AND length(event_type) <= 64),
    installation_id bigint,
    repository_id   bigint,
    git_ref         text        CHECK (git_ref IS NULL OR length(git_ref) <= 512),
    received_at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, delivery_id)
);
