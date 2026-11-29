-- #40: 호출 전에 잡는 예상 금액(micro-credit). usage를 모르는 호출은 이 금액이
-- 그대로 사용액이 된다. 이 컬럼 이전의 행은 NULL이다.
ALTER TABLE ai_usage
    ADD COLUMN reserved_micro_credits bigint CHECK (reserved_micro_credits >= 0);
