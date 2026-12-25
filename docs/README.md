# Documents

One line per document. Read this index first, then open only what the task needs.
Roadmap, priorities and open decisions live in GitHub milestones and issues, not here.

Claim markers used in every document: **[확인]** verified (source, date) ·
**[제안]** proposal · **[추론]** inference · **[미결정]** open decision.

| Document | What it answers |
| --- | --- |
| [제품 요구사항](product/prd.md) | 대상 사용자, 핵심 루프, MVP 수락 기준, 지표와 승인 대기 항목 |
| [Developer Knowledge Profile](product/developer-knowledge-profile.md) | 현재 구현/계획/신규 제안, 경험 기반 개인화 요구·비목표·후속 순서와 착수 게이트 |
| [사용자 플로우](product/user-flows.md) | 가입·분석·학습·평가·변경 반영의 정상 경로와 실패·복구 상태 |
| [시스템 개요](architecture/system-overview.md) | 모듈·프로세스 경계, 기술 선택, 작업 계약과 오류·관측성 |
| [도메인 모델](architecture/domain-model.md) | 엔티티 관계, 스냅샷·레슨 버전, 기능 정체성과 진척도 불변 조건 |
| [GitHub App 등록과 최소 권한](architecture/github-app.md) | App 권한·이벤트 목록, 개발/운영 분리, 개인 키 보관, 설정 이름, 소유자 수동 등록 절차 |
| [Developer Knowledge Graph](architecture/developer-knowledge-graph.md) | 기존 엔티티 재사용, 경험·문서·근거 확장, PostgreSQL 투영·성취/권한 경계 |
| [ADR-0001: 사용자 지식 overlay](architecture/decisions/0001-developer-knowledge-overlay.md) | 확장 경계·대안·trade-off와 2026-11-30 소유자 판정(핵심 결정 Accepted, 일부 보류) |
| [저장소·증분 분석](architecture/repository-analysis.md) | 추출·AI 해석·근거 검증, 캐시와 변경 영향·예외 처리 |
| [Document Ingestion](architecture/document-ingestion.md) | 텍스트 PDF 우선 파싱·경험 추출, 단계 계약·출처·비용·실패/취소·증분 처리 |
| [Repository Matching](architecture/repository-matching.md) | 후보 발견·신뢰 근거·사용자 확인, 다중 repo/monorepo·권한·revision 계약 |
| [Evidence Mapping](architecture/evidence-mapping.md) | 자기보고·구현·기여·성과·이해도의 독립 검증 축과 변경/철회 전파 |
| [AI 아키텍처·비용](architecture/ai-architecture.md) | JEB 확인 범위, 역할 계약, 출력 검증·계정별 큐·예산과 용량 가정 |
| [보안·개인정보](architecture/security-and-privacy.md) | GitHub 권한, 코드 전송·격리, 비신뢰 입력과 보관·삭제 통제 |
| [Developer Data Privacy](security/developer-data-privacy.md) | 문서 개인정보·동의·파일 격리·외부 전송·파생물 삭제와 추가 정책 승인 |
| [위협 모델 점검 2026-12](security/threat-model-review-2026-12.md) | #66 구현 대조: 통제별 상태와 근거 file:line, 확인된 갭(#509·#510·#511)과 점검하지 못한 범위 |
| [Frontend Structure](design/frontend-structure.md) | Next.js 앱의 FSD 레이어 규칙, 의존 방향, app/pages 이름 충돌 배치(루트 app/ + src/_app·_pages), 기존 코드 이전 절차 |
| [디자인 원칙](design/design-principles.md) | 공간 탐색 방향으로의 결정 변경, 폰트·팔레트 이력과 Anti-slop 검수 |
| [정보 구조·화면 명세](design/information-architecture.md) | 화면별 정보·행동·상태, 두 학습 경로와 반응형·접근성 수락 기준 |
| [공간 디자인 시스템](design/spatial-design-system.md) | Spatial / Explorative 고정 방향, 표면·깊이·화면 역할(구조/프로토타입 검토 게이트는 2026-12-16 폐지) |
| [UI/UX 리워크 조사](design/ui-ux-rework-research.md) | 제공·추가 웹 자료 19개, 현재 코드 대조, 도메인별 벤치마크·화면/시각 계약·리워크 순서와 검증 한계 |
| [Knowledge Atlas](design/knowledge-atlas.md) | 관계 의미·점진 공개, 결정적 배치·증분 안정성, React Flow 평가와 AI 경계 |
| [Code Anatomy](design/code-anatomy.md) | 기능의 정적 실행·데이터 흐름, 단계별 코드 근거·추적 한계와 복구 |
| [공간 상호작용](design/spatial-interactions.md) | pan·zoom·선택·확장·초점·Trace·검색·복귀·키보드 계약과 Motion 평가 |
| [반응형 탐색](design/responsive-exploration.md) | 국소 지도·관계 목록·검사 표면 전환과 모바일·무모션·접근성 검수 과제 |
| [공간 사용자 과제 계획](design/spatial-user-task-plan.md) | 지도 vs 목록 과제의 가설·참가자·동의·교차 설계·과제 카드·측정·진행·결과 기록과 막힌 점(NOT RUN, 2026-12-13 실행하지 않기로 결정) |
| [Timeline 사용자 과제 계획](design/timeline-user-task-plan.md) | Experience Timeline G5: 시간축 vs 목록 과제의 가설·동의·교차 설계·과제 카드·순서→실력 오해 측정·판정 규칙(NOT RUN, 2026-12-13 실행하지 않기로 결정) |
| [Developer Knowledge Atlas](design/developer-knowledge-atlas.md) | 개인 Atlas·Evidence Explorer·Timeline·매칭 확인의 공간 탐색과 상태/접근성 계약 |
| [Personalized Learning](design/personalized-learning.md) | 경험·코드·진단/평가의 구분, Knowledge Gap 추천·맥락 심화 학습·캐시/버전 조건 |
| [제품 디자인 Skill](../.claude/skills/unfolding-product-design/SKILL.md) | 제품 UI·플로우·카피의 작업 절차와 조건별 검수표 |
| [아키텍처 Skill](../.claude/skills/unfolding-architecture/SKILL.md) | 모듈·데이터·API·작업 변경의 경계·격리·불변 조건 검토 |
| [AI 분석 Skill](../.claude/skills/unfolding-ai-analysis/SKILL.md) | 프롬프트 계약·근거·공급자 호출·비용·주입 방어의 작업 절차 |
| [M0 교차 검토](planning-review.md) | 요구사항 추적, 설계 불일치 수정, 남은 결정과 검증 범위 |
| [분석 골든셋](../tests/fixtures/golden/README.md) | 고정 SHA 저장소의 기대 기능·기술, 결과 형식과 채점 기준 |
| [AI 카세트 리플레이](../tests/fixtures/ai-cassettes/README.md) | 카세트 키·재녹화 조건·주입 canary와 현재 미구현 범위 |
| [채점 답안 세트](../tests/fixtures/grading/README.md) | AI 채점의 일관성·편향을 재는 답안과 기대 판정, 재생 테스트, 실측 절차 |
| [AI·ML 신규 팀원 온보딩](onboarding-ai-ml.md) | AI·MLOps 담당자의 문서 읽는 순서, 코드 위치, 평가 도구, 지켜야 할 경계와 첫 과제 후보 |
| [개발 환경](development.md) | 고정 툴체인·빈 앱 구조와 로컬 실행·검증 범위 |
| [API 계약 위치](../contracts/README.md) | 이후 API 계약·타입 생성 경계와 현재 미구현 범위 |
