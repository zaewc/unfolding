-- #69: 호출한 서비스 사용자와 프로젝트. 호출자가 모르면 NULL이다.
-- 사용자나 프로젝트를 지우면 NULL로 익명화하고 행은 남긴다: 계정 예산의 사용액은
-- 지워지면 안 된다(계정 삭제 #256은 사용자 행 삭제로 이 열을 비운다).
ALTER TABLE ai_usage
    ADD COLUMN user_id    uuid REFERENCES users (id) ON DELETE SET NULL,
    ADD COLUMN project_id uuid REFERENCES projects (id) ON DELETE SET NULL;

-- 사용자별 일일 사용량 조회와 사용자 삭제 시 FK 갱신용.
-- shortcut: project_id 인덱스는 없다. 프로젝트 삭제가 느려지면 추가한다.
CREATE INDEX ai_usage_user_started_idx ON ai_usage (user_id, started_at)
    WHERE user_id IS NOT NULL;
