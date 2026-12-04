-- 공용 개념 설명의 전역 캐시(#51). 입력이 카탈로그의 기술·개념·주 버전뿐이라 저장소에서
-- 파생된 내용이 없어 평문으로 두고, project·사용자 열을 두지 않는다.
-- key_hash는 캐시 키 전체(개념, 카탈로그 버전, 주 버전, 프롬프트 버전, 모델, thinking)의
-- SHA-256이다.

CREATE TABLE concept_explanations (
    key_hash        bytea       PRIMARY KEY CHECK (octet_length(key_hash) = 32),
    concept_id      text        NOT NULL CHECK (concept_id <> ''),
    catalog_version integer     NOT NULL CHECK (catalog_version > 0),
    explanation     jsonb       NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now()
);
