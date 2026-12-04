-- #284: numeric repository IDs the user could access at the #281 connect-time check.
-- IDs only (no names); deleted with the Integration. NULL = verified before #284.
ALTER TABLE github_integrations ADD COLUMN accessible_repository_ids bigint[];
