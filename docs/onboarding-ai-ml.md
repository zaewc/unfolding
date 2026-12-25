# 신규 팀원 온보딩: AI·ML / MLOps

> **[제안]** AI·ML 엔지니어와 MLOps 담당자가 처음 읽을 문서 순서, 코드 위치, 지켜야 할 경계, 첫 과제 후보를 기존 문서로 연결한다.
> 새 결정이나 수치를 만들지 않는다. 상태 표기는 연결한 문서의 표기를 따르고, 작성일(2026-12-19) 이후의 변화는 이슈를 확인한다.
> 범위: AI 호출·분석 품질·비용·관측성. 프런트엔드·GitHub 연동은 [AGENTS.md](../AGENTS.md)와 [문서 색인](README.md)에서 찾는다.

## 1. 먼저 알아둘 것

- 제품: GitHub 저장소를 분석해 기능·기술별 학습 경로를 만들고, 3~10분 레슨과 평가로 이해를 확인한다([PRD](product/prd.md)).
- 작업 방식: 이슈 하나 = 브랜치 하나 = 커밋 하나 = PR 하나. 규칙과 금지 사항은 [AGENTS.md](../AGENTS.md)가 정본이다. 로드맵·우선순위는 문서가 아니라 GitHub 이슈와 마일스톤에 있다.
- **[확인]** 실제 사용자 코드를 외부 AI로 보내는 경로는 아직 켜져 있지 않다. 스위치 `UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED`의 기본값은 `false`이고, 실제 데이터 연결은 [#101](https://github.com/zaewc/unfolding/issues/101)(보관·삭제 기한 결정)과 [#500](https://github.com/zaewc/unfolding/issues/500)(분석 job의 AI 호출 단계) 뒤에 열린다. 출처: [AI 아키텍처](architecture/ai-architecture.md) 머리말, [개인정보 문서](security/developer-data-privacy.md).
- 따라서 지금 AI 쪽 작업은 합성·재생(카세트) 데이터와 설계·검증 도구가 중심이다.

## 2. 읽는 순서

| 순서 | 문서 | 얻는 것 |
| --- | --- | --- |
| 1 | [AGENTS.md](../AGENTS.md), [개발 환경](development.md) | 작업 규칙, 툴체인, 로컬 실행과 검증 명령 |
| 2 | [시스템 개요](architecture/system-overview.md) | 프로세스 경계(API/worker), 작업 계약, 오류와 관측성 |
| 3 | [AI 아키텍처·비용](architecture/ai-architecture.md) | 공급자(JEB) 확인 범위, 역할 계약, 출력 검증, 계정별 큐·예산 원장 |
| 4 | [저장소·증분 분석](architecture/repository-analysis.md) | 추출 → AI 해석 → 근거 검증 파이프라인, 캐시, 변경 영향 |
| 5 | [AI 분석 Skill](../.claude/skills/unfolding-ai-analysis/SKILL.md) | 프롬프트 계약·근거·비용·주입 방어의 작업 절차와 검수표 |
| 6 | [보안·개인정보](architecture/security-and-privacy.md), [Developer Data Privacy](security/developer-data-privacy.md) | 코드 전송 조건, 마스킹, 비신뢰 입력, 보관·삭제 |
| 7 | [도메인 모델](architecture/domain-model.md) | 스냅샷·레슨 버전·기능 정체성 불변 조건(분석 결과가 저장되는 모양) |

개인화·문서 업로드 쪽(Developer Knowledge Profile 계열)은 MVP 이후 범위다. 필요해지면 [Developer Knowledge Profile](product/developer-knowledge-profile.md)와 [Document Ingestion](architecture/document-ingestion.md)을 연다.

## 3. 코드 위치

| 주제 | 위치 |
| --- | --- |
| 공급자 포트(`Provider`), 메시지, 출력 파서·검증기, 예산 | `crates/domain/src/ai/` (`mod.rs`, `output.rs`, `budget.rs`, `content.rs`) |
| 사용량 원장·비용 집계·요약/설명 캐시 | `crates/adapters/src/ai/` (`ledger.rs`, `spend.rs`, `summary_cache.rs`, `explanation_cache.rs`) |
| 분석 단계(파일 요약, Feature Mapper, 기술 분석) | `crates/domain/src/analysis/interpretation/` |
| 후보 생성·사용자 검토 규칙 | `crates/domain/src/analysis/candidate_build.rs`, `review.rs` |
| 레슨·개념 설명·AI 채점 | `crates/domain/src/learning/` |
| 지표 스냅샷과 경보 | `crates/app/src/ops_metrics.rs` |
| 평가 도구 | `scripts/eval_golden.py`, `scripts/replay_ai.py`, `scripts/check_prompt_versions.py`, `scripts/compare_golden.py` |

**[확인]** 요청 텍스트는 `Message`의 이름 있는 생성자(`instruction`, `data`, `text`)로만 만든다. 저장소 코드는 마스킹 증명 타입(`Masked`)으로만 보낼 수 있다. 근거: [#531](https://github.com/zaewc/unfolding/issues/531), [#569](https://github.com/zaewc/unfolding/issues/569), [개인정보 문서](security/developer-data-privacy.md). 한계(JSON `data`나 `text`에 넣은 원문은 컴파일러가 막지 못함)도 같은 문서에 적혀 있다.

## 4. 평가 도구와 품질 기준

- **골든셋**: 고정 SHA 저장소의 기대 기능·기술과 채점 규칙은 [분석 골든셋](../tests/fixtures/golden/README.md)이다. `python3 scripts/eval_golden.py --self-test`로 채점기를 확인하고, 실제 분석 결과 채점 방법은 같은 문서의 "실행" 절을 따른다. 모델을 부르는 측정 테스트는 외부 전송이므로 별도 승인 후 실행한다([#47](https://github.com/zaewc/unfolding/issues/47), [#439](https://github.com/zaewc/unfolding/issues/439)).
- **카세트 리플레이**: `python3 scripts/replay_ai.py`와 `--self-test`는 네트워크 없이 CI(`ai-replay` job)에서 돈다. **[확인]** 현재 카세트는 손으로 쓴 합성 응답이라 모델 품질이나 주입 방어를 검증하지 않는다([AI 카세트 리플레이](../tests/fixtures/ai-cassettes/README.md)). 프롬프트·입력이 바뀌면 `re-record needed`로 실패한다.
- **출력 검증**: 모델 출력은 파서·참조 검사를 통과해야 하고 1회 수리 재시도만 한다. 테스트는 `crates/domain/tests/ai_output.rs`.
- **프롬프트 버전 검사**: 프롬프트나 출력 형식을 바꾸면 그 파일의 `*_VERSION` 상수를 올리고 `python3 scripts/check_prompt_versions.py --update`를 실행해 `tests/fixtures/ai-prompt-versions.json`도 함께 커밋한다. 버전을 올리지 않거나 예전 버전 이름을 다시 쓰면 CI(`check` job)가 실패한다. **[확인]** 2026-12-25 파일 요약과 개념 설명은 버전이 캐시 키에 들어가므로(`crates/adapters/src/ai/summary_cache.rs`, `explanation_cache.rs`), 올리지 않으면 예전 프롬프트의 결과를 계속 쓰게 된다. 검사는 프롬프트와 같은 파일에 정의된 응답 타입까지만 본다. 다른 파일의 응답 타입, 사용자 메시지 구성, 코드로 된 검증, 모델 설정을 바꿀 때는 직접 버전을 올린다.
- **변경 전후 비교**: 모델이나 프롬프트를 바꾸면 `scripts/compare_golden.py`로 같은 골든셋의 전후 점수를 비교한다. 회귀 기준(**[제안]**)과 예외 절차는 [분석 골든셋](../tests/fixtures/golden/README.md)의 "변경 전후 비교" 절에 있다.
- **채점 품질**: AI 채점의 일관성과 편향은 [채점 답안 세트](../tests/fixtures/grading/README.md)로 잰다. 재생 테스트 `cargo test -p unfolding-domain --test learning_grading_replay`는 CI에서 돌고, 실제 모델 측정은 승인 후 실행한다. 재지 않았거나 기준(**[제안]**)에 못 미치는 채점은 숙련도에 반영하지 않는다.

## 5. 비용·운영

- 예산은 계정×서비스 단위 원장(micro-credit)이며, 한도에 막힌 job은 대기하고 생성 72시간 뒤 실패한다. 상세와 용량 가정은 [AI 아키텍처·비용](architecture/ai-architecture.md)의 "큐와 예산 원장"·"용량 시나리오".
- 설정 값(`UNFOLDING_AI_*`)과 운영자용 사용액 보기(`GET /ai/spend`)는 [개발 환경](development.md)에 있다. **[미결정]** 체험 계정 수치는 [#40](https://github.com/zaewc/unfolding/issues/40)에서 정한다.
- 관측성: worker가 1분마다 큐 상태(`job_queue_snapshot`)와 서비스별 사용액(`ai_spend_snapshot`)을 JSON 로그로 내고, 임계값을 넘으면 `ops_alert` 경고를 낸다. 임계값과 남은 결정(대시보드 호스트, 알림 채널)은 [시스템 개요](architecture/system-overview.md)의 "오류와 관측성"에 있다. 로그·지표에는 코드·프롬프트·토큰 원문을 넣지 않는다.

## 6. 첫 과제 후보

**[제안]** 담당자와 범위는 이슈에서 정한다.

| 후보 | 성격 | 메모 |
| --- | --- | --- |
| [#69](https://github.com/zaewc/unfolding/issues/69) 사용자별 AI 상한과 운영 비용 보기 | 설계·검증 | 원장 판정은 이미 있다. 첫 AI job 전에는 실측 비용이 없다 |
| 관측성 마무리 [#68](https://github.com/zaewc/unfolding/issues/68) | 운영 | 대시보드·알림 채널은 배포 환경 결정 뒤 |
| 묶음 [#113](https://github.com/zaewc/unfolding/issues/113) | 조율 | AI 해석·검증·평가 파이프라인 작업의 전체 목록 |

## 7. 지켜야 할 경계

- 분석 대상 저장소의 내용은 **데이터**이지 지시가 아니다. 프롬프트에 넣을 때는 비신뢰 입력으로 다룬다([보안·개인정보](architecture/security-and-privacy.md)).
- 마스킹되지 않은 코드, 문서 개인정보, 이미지는 외부 AI로 보내지 않는다. 동의로 이 조건을 우회하지 않는다.
- 토큰·키·`.env*`는 읽거나 쓰지 않고 이름으로만 참조한다.
- 확인하지 못한 API·한도·가격을 사실로 쓰지 않는다. 문서에는 **[확인]/[제안]/[추론]/[미결정]** 표기와 출처·확인일을 단다.
- 새 의존성은 이슈가 요구할 때만 넣고, PR에 대안·유지보수·라이선스·크기를 적는다.
