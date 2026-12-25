-- User consent to send repository code to the external AI (#614, #629), separate from the
-- document chain: `ai_code` has no prerequisite and carries only the 14-or-older
-- confirmation. Existing ai_text records stay as they are and never count as ai_code.

ALTER TABLE consent_records
    DROP CONSTRAINT consent_records_item_check,
    ADD CONSTRAINT consent_records_item_check
        CHECK (item IN ('storage', 'analysis', 'ai_text', 'ai_image', 'ai_code')),
    DROP CONSTRAINT consent_records_attestations_check,
    ADD CONSTRAINT consent_records_attestations_check CHECK (
        CASE WHEN item = 'ai_code' AND action = 'granted'
             THEN age_14_plus_attested_at IS NOT NULL AND third_party_attested_at IS NULL
             ELSE (item = 'storage' AND action = 'granted')
                  OR (third_party_attested_at IS NULL AND age_14_plus_attested_at IS NULL)
        END
    );

-- A Project grant now names the ai_code revision it was given on. NOT VALID keeps the older
-- grants, given on ai_text, as history; they no longer allow a transfer,
-- so readers must also check user_ai_code_revision (project_code_consent::current_grant).
ALTER TABLE project_code_transfer_consents
    ADD COLUMN user_ai_code_revision integer CHECK (user_ai_code_revision > 0),
    DROP CONSTRAINT project_code_transfer_consents_check,
    ADD CONSTRAINT project_code_transfer_consents_grant_check
        CHECK (NOT granted OR user_ai_code_revision IS NOT NULL) NOT VALID;
