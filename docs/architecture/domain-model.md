# 도메인 모델

> **[제안]** 특정 커밋의 근거·학습 버전·평가 이력을 분리하는 논리 모델이다.
> 범위: 엔티티 관계·생명주기·불변 조건. 실제 스키마·마이그레이션은 아니다.
> **[확인]** 2026-11-28 #16 혼합 자격 증명·#18 참조 발췌 암호화 보관 채택. 보관 기한은 #101에서 정한다.

## 관계 개요

```mermaid
erDiagram
    User ||--o{ ProjectMember : belongs
    Project ||--o{ ProjectMember : authorizes
    User ||--o{ Integration : connects
    Integration ||--o{ Project : grants
    Project ||--o{ AnalysisSnapshot : versions
    AnalysisSnapshot ||--o{ CodeReference : anchors
    Project ||--o{ Feature : identifies
    Feature ||--o{ FeatureRevision : versions
    AnalysisSnapshot ||--o{ FeatureRevision : records
    Feature ||--o{ FeatureTechnology : uses
    ProjectTechnology ||--o{ FeatureTechnology : supports
    Project ||--o{ LearningModule : owns
    LearningPath ||--o{ PathModule : contains
    LearningModule ||--o{ PathModule : reused
    LearningModule ||--o{ LessonVersion : teaches
    AnalysisSnapshot ||--o{ LessonVersion : grounds
    LessonVersion ||--o{ Assessment : checks
    Assessment ||--o{ AssessmentAttempt : records
    User ||--o{ AssessmentAttempt : answers
    User ||--o{ LearningProgress : tracks
    LearningModule ||--o{ LearningProgress : measures
```

**[제안]** 관계도는 주요 연결만 표현한다. 모든 프로젝트 종속 행에는 project ID를 두고
복합 외래 키/서비스 검증으로 타 프로젝트 ID 혼합을 거부한다. 설치 접근은 서비스 멤버십과
GitHub의 현재 사용자 접근 권한을 모두 만족해야 한다.

## 엔티티와 책임

**[제안]** 사용자 단위 경험·근거의 후속 확장은 [Developer Knowledge Graph](developer-knowledge-graph.md)에서 검토한다.
아래 Project·모듈·평가 정체성을 유지하는 Proposed overlay이며 기존 모델의 변경 승인이 아니다(#177/#184).

| 엔티티 | 정체성·소유 범위 | 내용과 생명주기 |
| --- | --- | --- |
| User | 서비스 사용자 | 서비스 로그인 식별자; 외부 계정·자격 증명 참조는 Integration이 소유 |
| Project·ProjectMember | 프로젝트·사용자 관계 | 안정 repo ID·선택 branch·owner·generation; MVP는 소유자만, 팀 초대 제외 |
| Integration | 사용자/설치 연결 | provider·외부 ID·권한·상태·비밀 저장 참조; 토큰 평문 속성 없음 |
| DevelopmentEvent | 공급자 delivery ID | 검증된 이벤트·수신 시각·대상 ref; 중복 키로 수신 처리; 코드 본문 영구 저장 제외 |
| AnalysisSnapshot | project+target SHA+analyzer version+config hash | 생성 후 불변; 상태·실패 이력은 별도 작업 기록; 게시 포인터만 교체 |
| CodeReference | snapshot+path+blob SHA+범위 | 심볼·줄/바이트 범위·근거 종류·제외/마스킹 정보; #18에 따라 참조 발췌만 암호화 저장 |
| Feature·FeatureRevision | 프로젝트 내 안정 ID·스냅샷별 revision | 이름 변경과 정체성 분리; 후보 match와 사용자 판정 기록 |
| ProjectTechnology | 프로젝트 내 정규화된 기술 ID | manifest 발견·실사용 근거를 구분; 버전은 스냅샷별 관찰값 |
| FeatureTechnology | 기능·기술 연결 | snapshot/revision과 근거를 포함; 관계 변경은 과거 기록을 덮지 않음 |
| LearningPath·PathModule | 프로젝트 내 feature/technology 경로 | 공통 모듈을 참조; 순서·선수 모듈은 순환 없이 관리 |
| LearningModule | 프로젝트 내 개념의 안정 ID | 기능·기술 경로에서 재사용; 선수 지식·학습 목적. 보상 키는 이 ID가 아니라 전역 개념 키(불변 조건 6) |
| LessonVersion | module+content version | snapshot·reference·prompt/model 버전·내용 hash; draft/validated/published/stale/retired |
| Assessment·AssessmentAttempt | 레슨 버전·사용자 시도 | 문항·rubric·필수 개념·통과 기준을 Assessment 버전에 고정; 답안·점수·피드백과 attempt 중복 키·서버 판정. **[제안]** #55 객관식·빈칸·코드 순서는 AI 없이 문항별 정오답만 채점(부분 점수 없음, 미완성·형식 오류 답안은 오답으로 기록하지 않음). 다른 레슨·Assessment 버전의 답안과 정답을 이미 본 시도는 채점 거부. **[미결정]** 레슨 통과 기준은 후속 |
| LearningProgress | user+module | 진행 상태·현재 버전·마지막 검증 버전; 단순 퍼센트와 구분. **[제안]** #57 구현명 `LessonProgress` |
| ConceptMastery | user+concept | **[제안]** #57에서 진행 상태와 분리한 이해도 근거. 평가 관찰(시도·문항 중복 제거)만 쓰고 레슨 버전을 넘어 누적; NoEvidence/Struggling(최근 오답)/Demonstrated/Retained(다른 문항을 간격 뒤 정답) |
| LearningReview | user+module+대상 버전. **[제안]** module은 개념 키 | 복습 예정·시도·결과; 변경 영향과 시간 경과 사유 구분. **[제안]** #58은 예정 계산만 구현(구현명 `learning::review::Review`); 모듈은 개념 키라 숙련도와 같은 키로 계산하고 대상 버전은 현재 게시 버전. 오늘의 학습 순서는 내용 변경→최근 오답→시간 경과, 같은 사유면 오래 밀린 순; 간격 값은 [미결정], 저장 없음 |
| AIUsage | 공급자 계정/서비스+call ID | 예약·미확정·확정·취소, 토큰·크레딧·job; 비밀·프롬프트 저장 없음 |
| Job | 프로젝트/사용자 작업 | generation·lease/fencing·중복 키·시도·취소·다음 실행 시각 |

**[제안]** Commit 후보는 별도 커밋 미러 테이블 대신 snapshot의 SHA와 이벤트의
before/after 메타데이터로 시작한다. 정정은 사용자·대상 revision·원문 근거를 갖는
annotation으로 기록한다. 사용자 주장을 검증된 CodeReference로 바꾸지 않는다.

## 불변 조건

**[제안]** 다음 조건은 구현에서 DB 제약과 도메인 검증으로 나눠 집행한다.

1. snapshot의 코드 근거는 한 target SHA에 속한다. 다른 SHA의 범위를 조합해 한 사실로 게시하지 않는다.
2. 게시된 LessonVersion과 Assessment는 변경하지 않는다. 수정은 새 버전이며 과거 시도는 원 버전에 남긴다.
3. Feature 이름·경로가 변해도 자동으로 새 정체성을 만들지 않는다. 이동/심볼/근거 match가
   모호하면 사용자 판정을 요청한다. 삭제는 retired 표시; split/merge는 계보를 남기고 진척도를 자동 복제하지 않는다.
4. 같은 개념의 LearningModule을 두 경로에서 열어도 LearningProgress는 하나다.
   선수 관계는 순환을 거부하고 끊긴 모듈을 필수 학습으로 추천하지 않는다.
5. Verified는 특정 LessonVersion의 평가 증거를 가리킨다. 콘텐츠가 stale이면 과거 Verified
   이력은 유지하고 최신 버전의 검증 필요를 별도 표시한다. 자동 통과·성취 초기화는 하지 않는다.
   서버는 해당 Assessment 버전에 고정된 필수 개념·통과 기준으로 판정하며 기준 변경은 새 버전이다.
6. 문항 답·서버 rubric은 제출 전 클라이언트에 보내지 않는다. 점수·완료 기록은 중복 제출에 한 번만 반영한다.
   보상 도입 시 기본 XP는 user+concept+reward kind, 복습 XP는 여기에 서버 승인 복습 회차를
   더한 유일성 규칙으로 관리한다. 새 attempt·레슨 버전 생성으로 보상 자격을 초기화하지 않는다.
   **[확인]** 2026-12-04 소유자 동의(#341): concept은 프로젝트와 무관한 전역 개념 키다. 프로젝트 내
   ID인 LearningModule을 키로 쓰면 프로젝트를 다시 만들어 다시 지급받을 수 있기 때문이며, 다른
   프로젝트의 같은 개념에는 다시 지급하지 않는다.
   **[제안]** 주간 목표는 그 주에 처음 Verified한 개념 수이고, Streak이 끊겨도 XP·최고 기록은 남는다.
   **[미결정]** XP 값·목표 수·주 경계(구현은 서버 호출자에게서 받는다)·배지·복습 XP.
7. 분석 결과와 콘텐츠 갱신 상태를 분리한다. 스냅샷 성공만으로 레슨 게시를 완료 처리하지 않는다.
8. 결과 publish는 현재 generation·lease·권한을 만족해야 한다. 삭제/해제 전 시작된 작업도 예외가 아니다.
9. 캐시는 같은 project/권한 경계 안에서만 재사용한다. 같은 blob SHA만으로 사용자 간 콘텐츠를 공유하지 않는다.

## 삭제와 보관

**[제안]** Project는 active→suspended/disconnected→deleting→deleted로 관리한다.
접근 차단·작업 취소가 먼저이며 코드·발췌·파생 콘텐츠·캐시·답안의 삭제 상태를 추적한다.
보안 감사·사용량의 최소 메타데이터만 원문 없이 분리할 수 있다. 보관 기간은 정책 승인 후 정한다.
삭제 tombstone을 복구·재시도 경로에도 적용해 과거 작업이 프로젝트를 부활시키지 못하게 한다.
**[확인]** 2026-12-10 #378 소유자 결정으로 suspended·disconnected→active 재활성화(같은 소유자의 같은 저장소·branch 재요청, 현재 접근 확인 필요, 재분석 필요)를 더한다.
deleting은 되살리지 않고, deleted 뒤에는 새 Project로 만든다. 세부는 `contracts/github-projects.md` #378 절이 이 문단보다 우선한다.

**[확인]** 2026-11-28 소유자가 #16 혼합 방식을 채택해 AIUsage는 사용자 위임 계정 또는
플랫폼 체험 계정의 호출·예약·정산 귀속을 구분한다. 계정 간 원장을 합치거나 조용히 전환하지 않는다.
**[확인]** 2026-11-28 #18 채택으로 CodeReference의 참조 발췌만 암호화 저장한다.
**[확인]** 2026-11-30 #101 보관·삭제 기한은 [결정 기록](../security/developer-data-privacy.md)에 있다(감사·사용량·지역은 미결정). **[미결정]** #99는 외부 공급자 삭제·보관 범위를 다룬다.
이 논리 모델을 운영 스키마가 존재한다는 증거로 쓰지 않는다.
