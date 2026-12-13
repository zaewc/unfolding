-- 게시 snapshot의 기능·기술 후보(#301, #114 #428 제안에서 zaewc 승인 2026-12-10). snapshot과
-- 함께 만들고 바꾸지 않으며 snapshot이 지워지면 cascade로 지운다. candidate_id는 프로젝트 안
-- 안정 ID(#113)라 `review_overrides.target`이 가리킨다. detail에는 근거 참조만 두고 코드 원문은
-- 두지 않는다. 이름 길이 제한(512자)은 승인 스키마에 없는 방어적 추가다.

CREATE TABLE analysis_candidates (
    snapshot_id  uuid   NOT NULL REFERENCES analysis_snapshots(id) ON DELETE CASCADE,
    candidate_id text   NOT NULL CHECK (length(candidate_id) BETWEEN 1 AND 256),
    kind         text   NOT NULL CHECK (kind IN ('feature', 'technology')),
    name         text   NOT NULL CHECK (length(name) BETWEEN 1 AND 512),
    evidence     text   NOT NULL CHECK (evidence IN ('direct', 'partial', 'insufficient')),
    "references" integer NOT NULL CHECK ("references" >= 0),
    detail       jsonb  NOT NULL DEFAULT '{}' CHECK (octet_length(detail::text) <= 65536),
    PRIMARY KEY (snapshot_id, candidate_id)
);
