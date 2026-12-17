-- 프로젝트 단위 코드 전송 동의(#558, 설계: docs/security/developer-data-privacy.md "프로젝트 단위
-- 코드 전송 동의 설계"). append-only: 행은 고치거나 지우지 않고 최신 행이 현재 상태다. 자유 텍스트와
-- 저장소 내용은 두지 않는다. user_ai_text_revision은 이 동의가 어느 사용자 AiText 동의 위에 있었는지
-- 남긴다. 프로젝트가 지워지면 cascade로 함께 지운다.

CREATE TABLE project_code_transfer_consents (
    seq                   bigserial PRIMARY KEY,
    project_id            uuid        NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    user_id               uuid        NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    granted               boolean     NOT NULL,
    notice_version        integer     NOT NULL CHECK (notice_version > 0),
    user_ai_text_revision integer     CHECK (user_ai_text_revision > 0),
    created_at            timestamptz NOT NULL DEFAULT now(),
    CHECK (NOT granted OR user_ai_text_revision IS NOT NULL)
);

CREATE INDEX project_code_transfer_consents_latest
    ON project_code_transfer_consents (project_id, seq DESC);
