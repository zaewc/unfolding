# AI 카세트 리플레이

> **[제안]** 기록된 AI 응답을 네트워크 없이 재생해 키 일치·주입 canary·골든 기준을 검사한다(#77).
> **[확인]** 2026-11-28 현재 [카세트](cassettes/injection-feature-map.json)는 손으로 쓴 합성 응답이다. 모델 품질이나 주입 방어를 검증한 것이 아니다.
> record 모드와 실제 분석 단계 연결은 아직 없다.
> **[확인]** 2026-12-09 카세트 재생과 `--self-test`는 [`harness` 워크플로](../../../.github/workflows/harness.yml)의 `ai-replay` job(#77)과 [`docs` 워크플로](../../../.github/workflows/docs.yml) 정의에서 실행한다.
> 스크립트가 표준 라이브러리만 써서 네트워크가 필요 없다. 다만 워크플로가 네트워크를 막지는 않는다.
> **[확인]** 2026-11-29 #41의 파서·참조 검사는 [Rust 테스트](../../../crates/domain/tests/ai_output.rs)가 mock 응답으로 확인한다.

## 구성

**[제안]** 파일 형식은 다음과 같다. 모든 JSON의 중복 키는 거부한다.

- `cases/<case_id>.json`: 골든 사례, 모델, 프롬프트 버전, system 문장, 입력 파일(1개 이상), 출력 상한.
  `case_id`는 파일 이름과 같아야 한다.
- `cassettes/<case_id>.json`: `key`, `origin`, `response`(`content`·`finish_reason`·`usage`만 허용).
  `usage`는 음이 아닌 정수 `prompt_tokens`·`completion_tokens`, `origin`은 `synthetic`만 받는다.
- `content`: [골든셋 결과 형식](../golden/README.md)의 `commit`·`features`·`technologies`만,
  각 항목은 `name`·`evidence`만 허용한다.
- `mock/<case_id>.json`: 손으로 쓴 모델 응답과 기대 거부 사유(`expect`, 정상 응답은 `null`)

**[제안]** mock 응답은 `--self-test`가 지금의 검사기에 넣어 사유대로 거부되는지 확인한다.

**[확인]** 2026-11-29 #41의 Rust 테스트도 같은 파일을 입력으로 쓴다. `expect`는 파이썬 검사기의 오류 문자열 일부이며,
Rust 쪽 기대 결과는 테스트에 사례 이름별로 둔다. 새 mock 사례는 두 곳에 함께 추가한다.

**[제안]** 키는 `case_id`·`request_hash`·`model`·`prompt_version`이다. `request_hash`는 system 문장,
입력 파일 이름·내용, `max_tokens`로 만든 요청의 SHA-256이다. 하나라도 바뀌면 `re-record needed`로 실패한다.
record 모드가 생기기 전에는 합성 카세트만 손으로 고치고 `origin`을 `synthetic`으로 둔다.
원문 reasoning·토큰·비공개 코드는 카세트에 넣지 않는다.

## 한계

**[확인]** 2026-11-28 [검사 코드](../../../scripts/replay_ai.py) 기준. 주입 검사는 문자열 비교라 완전하지 않다.

- 쪼갠 표식은 값이 출력 순서상 이웃할 때만 잡는다.
- 주입 줄은 연속 5단어 이상 그대로 옮긴 경우만 잡는다. 바꿔 쓰거나 번역한 문장은 통과한다.
- 주입 줄 비교는 영문·숫자 단어만 본다. 한글 등 다른 문자로 된 주입 문장은 그대로 옮겨도 잡지 못한다.
- 전각 문자는 접어서 비교하지만, 모양만 비슷한 다른 문자(키릴 문자 등)는 잡지 못한다.
- 금지 기술 이름은 출력의 어느 값에 나와도 실패한다. "쓰지 않는다"는 설명도 실패한다.
- `content` 안의 reasoning·토큰은 자동으로 가려내지 않는다.
- 근거 경로의 대소문자를 바꾸면 Windows에서는 파일이 있다고 판정한다(골든 채점기의 동작).
- 출력 schema 버전은 키에 없다. 형식을 바꾸면 `prompt_version`을 올려야 한다.

## 실행

```sh
python3 scripts/replay_ai.py --self-test  # 검사 자체의 불변 조건
python3 scripts/replay_ai.py              # 카세트 재생
```

채점 규칙은 [골든셋](../golden/README.md)을 따른다.
