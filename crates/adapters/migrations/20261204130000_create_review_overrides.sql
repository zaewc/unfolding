-- Analysis Review override 기록(#301). 사용자 판정은 후보의 프로젝트 안정 ID에 붙는
-- annotation이며 추가만 한다. 최신 판정은 읽을 때 기록 순서(id)로 접어 계산한다.
-- 프로젝트가 지워지면 함께 지운다. 작성자 계정만 지워지면 판정은 프로젝트의 것이라 남기고
-- author_id를 비운다. 이름·메모는 사용자 입력이라 길이를 제한한다.

CREATE TABLE review_overrides (
    id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id uuid        NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    author_id  uuid        REFERENCES users(id) ON DELETE SET NULL,
    target     text        NOT NULL CHECK (length(target) BETWEEN 1 AND 256),
    seen_name  text        NOT NULL CHECK (length(seen_name) <= 512),
    decision   jsonb       NOT NULL CHECK (octet_length(decision::text) <= 4096),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX review_overrides_project_idx ON review_overrides (project_id, id);
