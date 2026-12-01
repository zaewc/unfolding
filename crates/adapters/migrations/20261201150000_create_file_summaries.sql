-- 파일 역할 요약 캐시(#42). 요약은 소스에서 파생된 민감 데이터라 평문 열이 없다.
-- key_hash는 캐시 키 전체(project, 권한 generation, blob SHA, 경로, 입력 hash, 요약 버전,
-- 모델, thinking)의 SHA-256이다. 암호화 context가 `file-summary:` + key_hash라서
-- 다른 키로 옮긴 행은 열리지 않는다.
-- project에는 아직 FK가 없다. project 테이블(#285)이 생기면 FK와 cascade를 붙이고,
-- 그전까지 project 삭제는 이 열로 지운다.

CREATE TABLE file_summaries (
    key_hash    bytea       PRIMARY KEY CHECK (octet_length(key_hash) = 32),
    project     text        NOT NULL CHECK (project <> ''),
    key_id      text        NOT NULL CHECK (key_id <> ''),
    wrapped_key bytea       NOT NULL,
    ciphertext  bytea       NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX file_summaries_project_idx ON file_summaries (project);
